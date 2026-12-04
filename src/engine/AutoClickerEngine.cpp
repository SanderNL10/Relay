#include "engine/AutoClickerEngine.h"
#include "win32/DpiHelper.h"

#include "core/HighResTimer.h"
#include "core/NaturalPacing.h"
#include "win32/InputSender.h"
#include "win32/WindowManager.h"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <algorithm>
#include <deque>
#include <optional>
#include <utility>

namespace bp {
namespace {

constexpr double kMultiClickGapMs = 35.0;
constexpr double kFocusPollMs = 40.0;
constexpr double kHoldIdlePollMs = 5.0;
constexpr double kPressHoldPollMs = 20.0;
constexpr double kStatsEmitIntervalMs = 66.0; // ~15 Hz
constexpr double kCpsWindowMs = 1000.0;

void PerformSingleClick(
    MouseButton button,
    std::optional<std::pair<int32_t, int32_t>> pos,
    const NaturalPacingConfig& pacingCfg,
    NaturalPacing& pacing,
    HighResTimer& timer,
    const std::atomic<bool>& stopFlag) {
    const double holdMs = pacing.SampleHoldDurationMs(pacingCfg);
    InputSender::MouseDown(button, pos);
    if (holdMs > 0.0) {
        timer.WaitMilliseconds(holdMs, stopFlag);
    }
    // Always release so a cancellation mid-hold never leaves the button stuck down.
    InputSender::MouseUp(button, pos);
}

void RecordClickTimestamps(
    std::deque<double>& timestamps,
    double nowMs,
    uint32_t count) {
    for (uint32_t i = 0; i < count; ++i) {
        timestamps.push_back(nowMs);
    }
    const double cutoff = nowMs - kCpsWindowMs;
    while (!timestamps.empty() && timestamps.front() < cutoff) {
        timestamps.pop_front();
    }
}

double ComputeRollingCps(
    std::deque<double>& timestamps,
    double nowMs,
    double clickingStartMs) {
    const double cutoff = nowMs - kCpsWindowMs;
    while (!timestamps.empty() && timestamps.front() < cutoff) {
        timestamps.pop_front();
    }
    if (timestamps.empty()) {
        return 0.0;
    }
    const double elapsedSec = (std::max)(0.25, (std::min)(kCpsWindowMs, nowMs - clickingStartMs) / 1000.0);
    return static_cast<double>(timestamps.size()) / elapsedSec;
}

} // namespace

AutoClickerEngine::AutoClickerEngine() = default;

AutoClickerEngine::~AutoClickerEngine() {
    Stop();
}

void AutoClickerEngine::SetStatsCallback(std::function<void(LiveStats)> cb) {
    std::lock_guard<std::mutex> lock(m_callbackMutex);
    m_statsCallback = std::move(cb);
}

void AutoClickerEngine::UpdateConfig(const ClickerConfig& cfg, const SafetyConfig& safety) {
    {
        std::lock_guard<std::mutex> lock(m_configMutex);
        m_config = cfg;
        m_safety = safety;
    }
    m_configVersion.fetch_add(1, std::memory_order_release);
}

void AutoClickerEngine::Start() {
    std::lock_guard<std::mutex> lock(m_lifecycleMutex);
    StartLocked();
}

void AutoClickerEngine::Stop() {
    m_stopRequested.store(true, std::memory_order_release);
    m_holdActive.store(false, std::memory_order_release);
    std::lock_guard<std::mutex> lock(m_lifecycleMutex);
    StopLocked();
}

void AutoClickerEngine::RequestStopFast() noexcept {
    m_stopRequested.store(true, std::memory_order_release);
    m_holdActive.store(false, std::memory_order_release);
}

void AutoClickerEngine::SetStopHotkeyVk(uint32_t vkCode, bool isMouse) noexcept {
    m_stopVk.store(vkCode, std::memory_order_release);
    m_stopIsMouse.store(isMouse, std::memory_order_release);
}

void AutoClickerEngine::Toggle() {
    std::lock_guard<std::mutex> lock(m_lifecycleMutex);
    if (m_running.load(std::memory_order_acquire)) {
        StopLocked();
    } else {
        StartLocked();
    }
}

void AutoClickerEngine::SetHoldActive(bool down) {
    m_holdActive.store(down, std::memory_order_release);

    TriggerMode mode = TriggerMode::Toggle;
    {
        std::lock_guard<std::mutex> lock(m_configMutex);
        mode = m_config.triggerMode;
    }
    if (mode != TriggerMode::HoldToClick) {
        return;
    }

    if (down) {
        std::lock_guard<std::mutex> lock(m_lifecycleMutex);
        if (!m_running.load(std::memory_order_acquire)) {
            StartLocked();
        }
    } else {
        m_stopRequested.store(true, std::memory_order_release);
        std::lock_guard<std::mutex> lock(m_lifecycleMutex);
        if (m_running.load(std::memory_order_acquire) || m_worker.joinable()) {
            StopLocked();
        }
    }
}

bool AutoClickerEngine::IsRunning() const {
    return m_running.load(std::memory_order_acquire);
}

LiveStats AutoClickerEngine::GetStats() const {
    std::lock_guard<std::mutex> lock(m_statsMutex);
    return m_stats;
}

void AutoClickerEngine::JoinFinishedWorkerLocked() {
    if (m_worker.joinable() && m_worker.get_id() != std::this_thread::get_id()) {
        m_worker.join();
    }
}

void AutoClickerEngine::StartLocked() {
    if (m_running.load(std::memory_order_acquire)) {
        return;
    }
    JoinFinishedWorkerLocked();

    m_stopRequested.store(false, std::memory_order_release);
    m_running.store(true, std::memory_order_release);

    LiveStats initial{};
    initial.state = EngineState::Clicking;
    PublishStats(initial, true);

    m_worker = std::thread(&AutoClickerEngine::WorkerLoop, this);
}

void AutoClickerEngine::StopLocked() {
    m_stopRequested.store(true, std::memory_order_release);
    m_holdActive.store(false, std::memory_order_release);
    JoinFinishedWorkerLocked();
    m_running.store(false, std::memory_order_release);

    LiveStats idleStats = GetStats();
    if (idleStats.state != EngineState::Idle) {
        idleStats.state = EngineState::Idle;
        idleStats.actualCps = 0.0;
        idleStats.countdownRemaining = 0;
        idleStats.statusDetail.clear();
        PublishStats(idleStats, true);
    }
}

void AutoClickerEngine::PublishStats(const LiveStats& stats, bool force) {
    const double nowMs = HighResTimer::NowMs();
    {
        std::lock_guard<std::mutex> lock(m_statsMutex);
        const EngineState previousState = m_stats.state;
        m_stats = stats;
        if (!force && stats.state == previousState && (nowMs - m_lastStatsEmitMs) < m_frameIntervalMs) {
            return;
        }
        m_lastStatsEmitMs = nowMs;
    }

    std::function<void(LiveStats)> cb;
    {
        std::lock_guard<std::mutex> lock(m_callbackMutex);
        cb = m_statsCallback;
    }
    if (cb) {
        cb(stats);
    }
}

void AutoClickerEngine::WorkerLoop() {
    // Keep normal priority so Windows shell, cursor, and hotkeys stay 100% responsive.
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL);

    // Disable Windows EcoQoS / Efficiency-core throttling on Intel hybrid (P/E) and AMD Zen CPUs
    // so Windows never demotes the clicker to a slow E-core mid-run.
    THREAD_POWER_THROTTLING_STATE powerState{};
    powerState.Version = THREAD_POWER_THROTTLING_CURRENT_VERSION;
    powerState.ControlMask = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    powerState.StateMask = 0; // 0 = high performance / prefer P-cores
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &powerState, sizeof(powerState));

    // RAII 1 ms Windows multimedia timer resolution (guarantees timeEndPeriod(1) on exit).
    ScopedTimerResolution timerResolution(1);

    // Throttle UI stats to ~30 Hz (33ms) so the UI thread never lags during high-CPS clicking.
    m_frameIntervalMs = 33.0;

    HighResTimer timer;
    NaturalPacing pacing;
    double adaptiveBackoffMs = 0.0;
    const double startGuardUntilMs = HighResTimer::NowMs() + 250.0; // Avoid triggering on the initial F6 press

    auto checkHardwareEmergencyStop = [&]() -> bool {
        if (m_stopRequested.load(std::memory_order_acquire)) return true;
        if (HighResTimer::NowMs() < startGuardUntilMs) return false;
        // Direct hardware key state fallback: Shift+Esc ALWAYS stops even if LL hook is congested
        if (((GetAsyncKeyState(VK_ESCAPE) & 0x8000) != 0) && ((GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0)) {
            m_stopRequested.store(true, std::memory_order_release);
            return true;
        }
        return false;
    };

    ClickerConfig cfg{};
    SafetyConfig safety{};
    uint64_t seenConfigVersion = m_configVersion.load(std::memory_order_acquire);
    {
        std::lock_guard<std::mutex> lock(m_configMutex);
        cfg = m_config;
        safety = m_safety;
    }

    uint64_t totalClicks = 0;
    std::deque<double> clickTimestamps;
    double cpsWindowStartMs = HighResTimer::NowMs();
    uint64_t cpsWindowClicks = 0;
    double rollingCps = 0.0;

    auto updateRollingCps = [&](uint64_t added, double nowMs) -> double {
        cpsWindowClicks += added;
        const double dt = nowMs - cpsWindowStartMs;
        if (dt >= 200.0) {
            rollingCps = (static_cast<double>(cpsWindowClicks) * 1000.0) / dt;
            cpsWindowStartMs = nowMs;
            cpsWindowClicks = 0;
        } else if (rollingCps <= 0.0 && dt > 1.0) {
            rollingCps = (static_cast<double>(cpsWindowClicks) * 1000.0) / dt;
        }
        return rollingCps;
    };

    // Optional start countdown
    if (cfg.startCountdownSec > 0) {
        for (int32_t rem = cfg.startCountdownSec; rem > 0; --rem) {
            if (m_stopRequested.load(std::memory_order_acquire)) {
                break;
            }
            LiveStats stats{};
            stats.state = EngineState::Countdown;
            stats.countdownRemaining = rem;
            PublishStats(stats, true);

            if (!timer.WaitMilliseconds(1000.0, m_stopRequested)) {
                break;
            }
        }
    }

    const double clickingStartMs = HighResTimer::NowMs();
    auto nextClickDeadline = std::chrono::steady_clock::now();
    size_t multiIndex = 0;
    bool isHolding = false;
    MouseButton heldButton = MouseButton::Left;

    auto releaseHoldIfActive = [&]() {
        if (isHolding) {
            InputSender::MouseUp(heldButton);
            isHolding = false;
        }
    };

    while (!m_stopRequested.load(std::memory_order_acquire)) {
        const uint64_t curVer = m_configVersion.load(std::memory_order_acquire);
        if (curVer != seenConfigVersion) {
            std::lock_guard<std::mutex> lock(m_configMutex);
            cfg = m_config;
            safety = m_safety;
            seenConfigVersion = curVer;
        }

        // HoldToClick gating when started explicitly before hold goes active
        if (cfg.triggerMode == TriggerMode::HoldToClick && !m_holdActive.load(std::memory_order_acquire)) {
            releaseHoldIfActive();
            timer.WaitMilliseconds(kHoldIdlePollMs, m_stopRequested);
            continue;
        }

        // Window focus lock
        bool elevatedWarning = false;
        if (safety.windowLockEnabled) {
            const bool focused = WindowManager::IsTargetWindowFocusedAndActive(
                safety, nullptr, &elevatedWarning);
            if (!focused) {
                releaseHoldIfActive();

                LiveStats paused{};
                paused.state = EngineState::PausedFocus;
                paused.clickCount = totalClicks;
                paused.actualCps = 0.0;
                paused.targetElevatedWarning = elevatedWarning;
                paused.statusDetail = elevatedWarning
                    ? L"Target window is elevated"
                    : L"Paused: target window not focused";
                PublishStats(paused, false);

                timer.WaitMilliseconds(kFocusPollMs, m_stopRequested);
                continue;
            }
        }

        // Repeat / burst termination check
        if (cfg.triggerMode == TriggerMode::Burst) {
            if (cfg.burstCount <= 0 || totalClicks >= static_cast<uint64_t>(cfg.burstCount)) {
                break;
            }
        } else if (cfg.repeatMode == RepeatMode::Count) {
            if (cfg.repeatCount <= 0 || totalClicks >= static_cast<uint64_t>(cfg.repeatCount)) {
                break;
            }
        } else if (cfg.repeatMode == RepeatMode::Duration) {
            const double elapsedSec = (HighResTimer::NowMs() - clickingStartMs) / 1000.0;
            if (cfg.repeatDurationSec <= 0.0 || elapsedSec >= cfg.repeatDurationSec) {
                break;
            }
        }

        const double cycleStartMs = HighResTimer::NowMs();

        if (cfg.targetMode == TargetMode::MultiPoint) {
            if (cfg.multiPoints.empty()) {
                releaseHoldIfActive();
                break;
            }
            multiIndex %= cfg.multiPoints.size();
            const ClickPoint& pt = cfg.multiPoints[multiIndex];
            const auto pos = pacing.ApplyDrift(pt.x, pt.y, cfg.pacing);
            const int32_t clicksForPoint = (std::max)(int32_t{ 1 }, pt.clickCount);

            const auto limitReached = [&]() -> bool {
                if (cfg.triggerMode == TriggerMode::Burst) {
                    return totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.burstCount));
                }
                if (cfg.repeatMode == RepeatMode::Count) {
                    return totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.repeatCount));
                }
                if (cfg.repeatMode == RepeatMode::Duration) {
                    const double elapsedSec = (HighResTimer::NowMs() - clickingStartMs) / 1000.0;
                    return elapsedSec >= cfg.repeatDurationSec;
                }
                return false;
            };

            for (int32_t i = 0; i < clicksForPoint; ++i) {
                if (m_stopRequested.load(std::memory_order_acquire) || limitReached()) {
                    break;
                }
                PerformSingleClick(pt.button, pos, cfg.pacing, pacing, timer, m_stopRequested);
                ++totalClicks;
                const double nowMs = HighResTimer::NowMs();
                RecordClickTimestamps(clickTimestamps, nowMs, 1);

                LiveStats s{};
                s.state = EngineState::Clicking;
                s.clickCount = totalClicks;
                s.actualCps = ComputeRollingCps(clickTimestamps, nowMs, clickingStartMs);
                s.targetElevatedWarning = elevatedWarning;
                PublishStats(s, false);

                if (i + 1 < clicksForPoint &&
                    !m_stopRequested.load(std::memory_order_acquire) &&
                    !limitReached()) {
                    timer.WaitMilliseconds(kMultiClickGapMs, m_stopRequested);
                }
            }

            multiIndex = (multiIndex + 1) % cfg.multiPoints.size();

            if (!m_stopRequested.load(std::memory_order_acquire) && !limitReached() && pt.delayAfterMs > 0) {
                const double waitMs = pacing.ApplyIntervalJitter(
                    static_cast<double>(pt.delayAfterMs), cfg.pacing);
                timer.WaitMilliseconds(waitMs, m_stopRequested);
            }
            continue;
        }

        // FollowCursor or FixedPoint
        std::optional<std::pair<int32_t, int32_t>> targetPos;
        if (cfg.targetMode == TargetMode::FixedPoint) {
            targetPos = pacing.ApplyDrift(cfg.fixedX, cfg.fixedY, cfg.pacing);
        }

        if (cfg.action == ClickAction::PressAndHold) {
            if (!isHolding) {
                InputSender::MouseDown(cfg.button, targetPos);
                isHolding = true;
                heldButton = cfg.button;
                ++totalClicks;
            } else if (heldButton != cfg.button) {
                InputSender::MouseUp(heldButton);
                InputSender::MouseDown(cfg.button, targetPos);
                heldButton = cfg.button;
                ++totalClicks;
            }

            const double nowMs = HighResTimer::NowMs();
            LiveStats s{};
            s.state = EngineState::Clicking;
            s.clickCount = totalClicks;
            s.actualCps = ComputeRollingCps(clickTimestamps, nowMs, clickingStartMs);
            s.targetElevatedWarning = elevatedWarning;
            s.statusDetail = L"Holding button";
            PublishStats(s, false);

            timer.WaitMilliseconds(kPressHoldPollMs, m_stopRequested);
            continue;
        }

        // Single, Double, or Triple click action
        releaseHoldIfActive();

        // Unified drift-free steady_clock fast-path for Single, Double, AND Triple clicks (when Humanize is off)
        int32_t actionClicks = 1;
        if (cfg.action == ClickAction::Double) {
            actionClicks = 2;
        } else if (cfg.action == ClickAction::Triple) {
            actionClicks = 3;
        }

        if (!cfg.pacing.enabled) {
            // maxCpsCap <= 0 means uncapped (uses user's exact interval; 0 ms falls back to 1000 cycles/s).
            // Cap applies to base cycle rate so Triple (3x) > Double (2x) > Single (1x).
            double effectiveCycleMs = cfg.intervalMs > 0.0 ? cfg.intervalMs : 1.0;
            if (cfg.maxCpsCap > 0.0) {
                const double safeMaxCps = std::clamp(cfg.maxCpsCap, 1.0, 5000.0);
                const double minCycleMs = 1000.0 / safeMaxCps;
                effectiveCycleMs = (cfg.intervalMs <= 0.0)
                    ? minCycleMs
                    : (std::max)(minCycleMs, cfg.intervalMs);
            }

            // Keep wakeups >= 2.0 ms apart by batching multiple cycles into one SendInput call at high CPS.
            // This keeps CPU near 0% and prevents OS/UI lag even at 1000+ CPS for Single, Double, or Triple.
            int32_t cyclesPerTick = 1;
            double tickMs = effectiveCycleMs;
            if (effectiveCycleMs < 2.0) {
                cyclesPerTick = std::clamp(static_cast<int32_t>(std::ceil(2.0 / effectiveCycleMs)), 1, 16);
                tickMs = effectiveCycleMs * static_cast<double>(cyclesPerTick);
            }

            int32_t clicksToSend = std::clamp(actionClicks * cyclesPerTick, 1, 32);

            // Clamp to finite repeat/burst limits
            if (cfg.triggerMode == TriggerMode::Burst) {
                const int64_t rem = static_cast<int64_t>(cfg.burstCount) - static_cast<int64_t>(totalClicks);
                if (rem <= 0) break;
                clicksToSend = static_cast<int32_t>((std::min)(static_cast<int64_t>(clicksToSend), rem));
            } else if (cfg.repeatMode == RepeatMode::Count) {
                const int64_t rem = static_cast<int64_t>(cfg.repeatCount) - static_cast<int64_t>(totalClicks);
                if (rem <= 0) break;
                clicksToSend = static_cast<int32_t>((std::min)(static_cast<int64_t>(clicksToSend), rem));
            }

            // Single kernel transition (or zero-focus PostMouseClickBatch in background window mode)
            const double sendStartMs = HighResTimer::NowMs();
            int32_t actualSent = clicksToSend;
            bool queueSaturated = false;
            if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                void* bgHwnd = reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd));
                const bool usePos = targetPos.has_value();
                const int32_t px = usePos ? targetPos->first : 0;
                const int32_t py = usePos ? targetPos->second : 0;
                actualSent = InputSender::PostMouseClickBatch(bgHwnd, cfg.button, clicksToSend, px, py, usePos);
                queueSaturated = (actualSent < clicksToSend);
            } else {
                InputSender::MouseClickBatch(cfg.button, clicksToSend, targetPos);
            }
            const double sendCostMs = HighResTimer::NowMs() - sendStartMs;
            totalClicks += static_cast<uint64_t>(actualSent);

            // Adaptive backpressure: ease off on Win32 queue stalls or target message-queue saturation,
            // preventing dropped inputs or target hangs while running at maximum sustainable speed.
            if (queueSaturated || sendCostMs > 4.0) {
                adaptiveBackoffMs = (std::min)(8.0, adaptiveBackoffMs + (queueSaturated ? 1.5 : 1.0));
            } else if (adaptiveBackoffMs > 0.0) {
                adaptiveBackoffMs = (std::max)(0.0, adaptiveBackoffMs - 0.5);
            }

            const double afterClickMs = HighResTimer::NowMs();
            LiveStats s{};
            s.state = EngineState::Clicking;
            s.clickCount = totalClicks;
            s.actualCps = updateRollingCps(static_cast<uint64_t>(actualSent), afterClickMs);
            s.targetElevatedWarning = elevatedWarning;
            PublishStats(s, false);

            if (checkHardwareEmergencyStop()) break;
            if (cfg.triggerMode == TriggerMode::Burst && totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.burstCount))) break;
            if (cfg.triggerMode != TriggerMode::Burst && cfg.repeatMode == RepeatMode::Count && totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.repeatCount))) break;

            const double pacedTickMs = tickMs + adaptiveBackoffMs;
            const auto stepDuration = std::chrono::duration_cast<std::chrono::steady_clock::duration>(
                std::chrono::duration<double, std::milli>(pacedTickMs));
            nextClickDeadline += stepDuration;
            const auto now = std::chrono::steady_clock::now();
            if (nextClickDeadline < now - std::chrono::milliseconds(2)) {
                nextClickDeadline = now + stepDuration;
            }
            if (!timer.WaitUntil(nextClickDeadline, m_stopRequested)) {
                break;
            }
            continue;
        }

        // Humanized path (pacing.enabled == true): individual clicks with realistic hold + jitter
        for (int32_t i = 0; i < actionClicks; ++i) {
            if (m_stopRequested.load(std::memory_order_acquire)) {
                break;
            }
            PerformSingleClick(cfg.button, targetPos, cfg.pacing, pacing, timer, m_stopRequested);
            ++totalClicks;

            if (i + 1 < actionClicks && !m_stopRequested.load(std::memory_order_acquire)) {
                const double gap = (std::min)(kMultiClickGapMs, (std::max)(2.0, cfg.intervalMs * 0.25));
                timer.WaitMilliseconds(gap, m_stopRequested);
            }
        }

        const double afterClickMs = HighResTimer::NowMs();
        LiveStats s{};
        s.state = EngineState::Clicking;
        s.clickCount = totalClicks;
        s.actualCps = updateRollingCps(static_cast<uint64_t>(actionClicks), afterClickMs);
        s.targetElevatedWarning = elevatedWarning;
        PublishStats(s, false);

        if (m_stopRequested.load(std::memory_order_acquire)) {
            break;
        }

        // Re-check finite-run limits before sleeping an extra interval
        if (cfg.triggerMode == TriggerMode::Burst &&
            totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.burstCount))) {
            break;
        }
        if (cfg.triggerMode != TriggerMode::Burst &&
            cfg.repeatMode == RepeatMode::Count &&
            totalClicks >= static_cast<uint64_t>((std::max)(int32_t{ 0 }, cfg.repeatCount))) {
            break;
        }

        const double targetIntervalMs = pacing.ApplyIntervalJitter(
            (std::max)(0.1, cfg.intervalMs), cfg.pacing);
        const double elapsedCycleMs = HighResTimer::NowMs() - cycleStartMs;
        const double remainingWaitMs = targetIntervalMs - elapsedCycleMs;
        if (remainingWaitMs > 0.0) {
            timer.WaitMilliseconds(remainingWaitMs, m_stopRequested);
        }
    }

    releaseHoldIfActive();
    m_running.store(false, std::memory_order_release);

    LiveStats finalStats{};
    finalStats.state = EngineState::Idle;
    finalStats.clickCount = totalClicks;
    finalStats.actualCps = 0.0;
    finalStats.countdownRemaining = 0;
    PublishStats(finalStats, true);
}

} // namespace bp
