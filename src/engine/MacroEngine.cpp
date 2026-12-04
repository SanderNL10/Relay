#include "engine/MacroEngine.h"
#include "win32/DpiHelper.h"

#include "core/HighResTimer.h"
#include "core/NaturalPacing.h"
#include "win32/InputSender.h"
#include "win32/WindowManager.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <optional>
#include <utility>
#include <vector>

namespace bp {
namespace {

constexpr double kDelayThresholdMs = 5.0;
constexpr double kFocusPollMs = 40.0;
constexpr double kStatsEmitIntervalMs = 66.0; // ~15 Hz

uint32_t QueryActiveModifiers() {
    uint32_t mods = 0;
    if ((GetAsyncKeyState(VK_CONTROL) & 0x8000) != 0) {
        mods |= 1u;
    }
    if ((GetAsyncKeyState(VK_MENU) & 0x8000) != 0) {
        mods |= 2u;
    }
    if ((GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0) {
        mods |= 4u;
    }
    if (((GetAsyncKeyState(VK_LWIN) & 0x8000) != 0) ||
        ((GetAsyncKeyState(VK_RWIN) & 0x8000) != 0)) {
        mods |= 8u;
    }
    return mods;
}

std::vector<uint32_t> CollectModifierVks(uint32_t vkCode, uint32_t modifiers) {
    std::vector<uint32_t> mods;
    mods.reserve(4);
    if ((modifiers & 1u) != 0 && vkCode != VK_CONTROL && vkCode != VK_LCONTROL && vkCode != VK_RCONTROL) {
        mods.push_back(VK_CONTROL);
    }
    if ((modifiers & 2u) != 0 && vkCode != VK_MENU && vkCode != VK_LMENU && vkCode != VK_RMENU) {
        mods.push_back(VK_MENU);
    }
    if ((modifiers & 4u) != 0 && vkCode != VK_SHIFT && vkCode != VK_LSHIFT && vkCode != VK_RSHIFT) {
        mods.push_back(VK_SHIFT);
    }
    if ((modifiers & 8u) != 0 && vkCode != VK_LWIN && vkCode != VK_RWIN) {
        mods.push_back(VK_LWIN);
    }
    return mods;
}

void ExecuteKeyPressStep(
    uint32_t vkCode,
    uint32_t modifiers,
    double holdMs,
    HighResTimer& timer,
    const std::atomic<bool>& stopFlag) {
    if (holdMs <= 0.0) {
        InputSender::KeyComboPress(vkCode, modifiers, 0.0);
        return;
    }

    const std::vector<uint32_t> activeMods = CollectModifierVks(vkCode, modifiers);
    for (uint32_t modVk : activeMods) {
        InputSender::KeyDown(modVk);
    }
    if (vkCode != 0) {
        InputSender::KeyDown(vkCode);
    }

    timer.WaitMilliseconds(holdMs, stopFlag);

    // Always release held keys even if playback was cancelled mid-hold.
    if (vkCode != 0) {
        InputSender::KeyUp(vkCode);
    }
    for (auto it = activeMods.rbegin(); it != activeMods.rend(); ++it) {
        InputSender::KeyUp(*it);
    }
}

} // namespace

std::atomic<MacroEngine*> MacroEngine::s_activeRecorder{ nullptr };

MacroEngine::MacroEngine() = default;

MacroEngine::~MacroEngine() {
    StopRecording();
    StopPlayback();
}

void MacroEngine::SetSelfWindows(HWND mainHwnd, HWND hudHwnd) {
    m_mainHwnd.store(mainHwnd, std::memory_order_release);
    m_hudHwnd.store(hudHwnd, std::memory_order_release);
}

void MacroEngine::SetRecordHotkeyVk(uint32_t vkCode) noexcept {
    m_ignoreRecordVk.store(vkCode, std::memory_order_release);
}

void MacroEngine::RequestStopFast() noexcept {
    m_playbackStopRequested.store(true, std::memory_order_release);
}

void MacroEngine::SetStatsCallback(std::function<void(LiveStats)> cb) {
    std::lock_guard<std::mutex> lock(m_callbackMutex);
    m_statsCallback = std::move(cb);
}

void MacroEngine::SetStepRecordedCallback(std::function<void(const MacroStep&)> cb) {
    std::lock_guard<std::mutex> lock(m_callbackMutex);
    m_stepRecordedCallback = std::move(cb);
}

bool MacroEngine::StartRecording(const MacroRecordFilters& filters) {
    if (IsPlaying()) {
        StopPlayback();
    }

    std::lock_guard<std::mutex> lock(m_recordLifecycleMutex);
    if (m_recording.load(std::memory_order_acquire)) {
        return false;
    }
    JoinFinishedRecordLocked();

    {
        std::lock_guard<std::mutex> dataLock(m_recordDataMutex);
        m_recordFilters = filters;
        m_recordedSteps.clear();
        m_lastEventMs = 0.0;
        m_lastMoveMs = 0.0;
    }

    m_recordStopRequested.store(false, std::memory_order_release);
    m_hookReady.store(false, std::memory_order_release);
    m_hookInitSucceeded = false;

    s_activeRecorder.store(this, std::memory_order_release);
    m_recordThread = std::thread(&MacroEngine::RecordLoop, this);

    {
        std::unique_lock<std::mutex> readyLock(m_hookReadyMutex);
        m_hookReadyCv.wait_for(readyLock, std::chrono::seconds(2), [this]() {
            return m_hookReady.load(std::memory_order_acquire);
        });
    }

    if (!m_hookInitSucceeded) {
        StopRecordingLocked(nullptr);
        return false;
    }

    LiveStats recStats{};
    recStats.state = EngineState::Recording;
    recStats.currentMacroStep = -1;
    recStats.totalMacroSteps = 0;
    PublishStats(recStats, true);
    return true;
}

std::vector<MacroStep> MacroEngine::StopRecording() {
    m_recordStopRequested.store(true, std::memory_order_release);

    std::lock_guard<std::mutex> lock(m_recordLifecycleMutex);
    std::vector<MacroStep> steps;
    StopRecordingLocked(&steps);

    // Trim trailing Delay steps left over between the last real action and pressing Stop
    while (!steps.empty() && steps.back().type == MacroStepType::Delay) {
        steps.pop_back();
    }

    LiveStats idleStats = GetStats();
    if (idleStats.state == EngineState::Recording) {
        idleStats.state = EngineState::Idle;
        idleStats.totalMacroSteps = static_cast<int32_t>(steps.size());
        idleStats.currentMacroStep = -1;
        PublishStats(idleStats, true);
    }
    return steps;
}

bool MacroEngine::IsRecording() const {
    return m_recording.load(std::memory_order_acquire);
}

void MacroEngine::StartPlayback(const MacroDocument& doc, const SafetyConfig& safety) {
    if (IsRecording()) {
        StopRecording();
    }

    std::lock_guard<std::mutex> lock(m_playbackLifecycleMutex);
    if (m_playing.load(std::memory_order_acquire)) {
        StopPlaybackLocked();
    } else {
        JoinFinishedPlaybackLocked();
    }

    {
        std::lock_guard<std::mutex> dataLock(m_playbackDataMutex);
        m_playbackDoc = doc;
        m_playbackSafety = safety;
    }

    if (doc.steps.empty()) {
        LiveStats idleStats{};
        idleStats.state = EngineState::Idle;
        idleStats.totalMacroSteps = 0;
        idleStats.currentMacroStep = -1;
        PublishStats(idleStats, true);
        return;
    }

    m_playbackStopRequested.store(false, std::memory_order_release);
    m_playing.store(true, std::memory_order_release);

    LiveStats startStats{};
    startStats.state = EngineState::PlayingMacro;
    startStats.totalMacroSteps = static_cast<int32_t>(doc.steps.size());
    startStats.currentMacroStep = 0;
    startStats.currentLoop = 1;
    PublishStats(startStats, true);

    m_playbackThread = std::thread(&MacroEngine::PlaybackLoop, this);
}

void MacroEngine::StopPlayback() {
    m_playbackStopRequested.store(true, std::memory_order_release);
    std::lock_guard<std::mutex> lock(m_playbackLifecycleMutex);
    StopPlaybackLocked();
}

bool MacroEngine::IsPlaying() const {
    return m_playing.load(std::memory_order_acquire);
}

LiveStats MacroEngine::GetStats() const {
    std::lock_guard<std::mutex> lock(m_statsMutex);
    return m_stats;
}

void MacroEngine::JoinFinishedRecordLocked() {
    if (m_recordThread.joinable() && m_recordThread.get_id() != std::this_thread::get_id()) {
        m_recordThread.join();
    }
}

void MacroEngine::JoinFinishedPlaybackLocked() {
    if (m_playbackThread.joinable() && m_playbackThread.get_id() != std::this_thread::get_id()) {
        m_playbackThread.join();
    }
}

void MacroEngine::StopRecordingLocked(std::vector<MacroStep>* outSteps) {
    m_recordStopRequested.store(true, std::memory_order_release);

    const DWORD tid = m_recordThreadId.load(std::memory_order_acquire);
    if (tid != 0) {
        PostThreadMessageW(tid, WM_QUIT, 0, 0);
    }

    JoinFinishedRecordLocked();
    m_recording.store(false, std::memory_order_release);

    MacroEngine* expected = this;
    s_activeRecorder.compare_exchange_strong(expected, nullptr, std::memory_order_acq_rel);

    if (outSteps != nullptr) {
        std::lock_guard<std::mutex> dataLock(m_recordDataMutex);
        *outSteps = m_recordedSteps;
    }
}

void MacroEngine::StopPlaybackLocked() {
    m_playbackStopRequested.store(true, std::memory_order_release);
    JoinFinishedPlaybackLocked();
    m_playing.store(false, std::memory_order_release);

    LiveStats idleStats = GetStats();
    if (idleStats.state == EngineState::PlayingMacro || idleStats.state == EngineState::PausedFocus) {
        idleStats.state = EngineState::Idle;
        idleStats.currentMacroStep = -1;
        idleStats.statusDetail.clear();
        PublishStats(idleStats, true);
    }
}

void MacroEngine::PublishStats(const LiveStats& stats, bool force) {
    const double nowMs = HighResTimer::NowMs();
    {
        std::lock_guard<std::mutex> lock(m_statsMutex);
        const EngineState previousState = m_stats.state;
        m_stats = stats;
        // Cached once at ~monitor refresh rate to avoid EnumDisplaySettingsW syscalls in the hot loop
        static const double kCachedFrameMs = 1000.0 / std::clamp(DpiHelper::GetMonitorRefreshRateHz(), 30.0, 500.0);
        if (!force && stats.state == previousState && (nowMs - m_lastStatsEmitMs) < kCachedFrameMs) {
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

bool MacroEngine::IsSelfWindowPoint(POINT pt) const {
    const HWND mainHwnd = m_mainHwnd.load(std::memory_order_acquire);
    const HWND hudHwnd = m_hudHwnd.load(std::memory_order_acquire);
    if (mainHwnd == nullptr && hudHwnd == nullptr) {
        return false;
    }

    const HWND hit = WindowFromPoint(pt);
    if (hit == nullptr) {
        return false;
    }
    const HWND root = GetAncestor(hit, GA_ROOT);

    return (mainHwnd != nullptr && (hit == mainHwnd || root == mainHwnd)) ||
           (hudHwnd != nullptr && (hit == hudHwnd || root == hudHwnd));
}

void MacroEngine::AppendRecordedStep(MacroStep step) {
    std::optional<MacroStep> insertedDelay;
    int32_t totalSteps = 0;

    {
        std::lock_guard<std::mutex> lock(m_recordDataMutex);
        const double nowMs = HighResTimer::NowMs();
        if (m_recordFilters.recordDelays && m_lastEventMs > 0.0) {
            const double elapsedMs = nowMs - m_lastEventMs;
            if (elapsedMs > kDelayThresholdMs) {
                MacroStep delayStep{};
                delayStep.type = MacroStepType::Delay;
                delayStep.delayMs = static_cast<int32_t>(std::llround(elapsedMs));
                m_recordedSteps.push_back(delayStep);
                insertedDelay = delayStep;
            }
        }
        m_lastEventMs = nowMs;
        m_recordedSteps.push_back(step);
        totalSteps = static_cast<int32_t>(m_recordedSteps.size());
    }

    std::function<void(const MacroStep&)> stepCb;
    {
        std::lock_guard<std::mutex> lock(m_callbackMutex);
        stepCb = m_stepRecordedCallback;
    }
    if (stepCb) {
        if (insertedDelay.has_value()) {
            stepCb(*insertedDelay);
        }
        stepCb(step);
    }

    LiveStats recStats{};
    recStats.state = EngineState::Recording;
    recStats.totalMacroSteps = totalSteps;
    recStats.currentMacroStep = totalSteps - 1;
    PublishStats(recStats, false);
}

void MacroEngine::HandleMouseHook(WPARAM wParam, const MSLLHOOKSTRUCT* ms) {
    if (ms == nullptr || ms->dwExtraInfo == static_cast<ULONG_PTR>(kInjectedExtraInfo)) {
        return;
    }
    if (IsSelfWindowPoint(ms->pt)) {
        return;
    }

    MacroRecordFilters filters{};
    {
        std::lock_guard<std::mutex> lock(m_recordDataMutex);
        filters = m_recordFilters;
    }

    MacroStep step{};
    step.x = static_cast<int32_t>(ms->pt.x);
    step.y = static_cast<int32_t>(ms->pt.y);
    step.usePosition = true;

    bool handled = false;
    switch (wParam) {
        case WM_LBUTTONDOWN:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseDown;
                step.button = MouseButton::Left;
                handled = true;
            }
            break;
        case WM_LBUTTONUP:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseUp;
                step.button = MouseButton::Left;
                handled = true;
            }
            break;
        case WM_RBUTTONDOWN:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseDown;
                step.button = MouseButton::Right;
                handled = true;
            }
            break;
        case WM_RBUTTONUP:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseUp;
                step.button = MouseButton::Right;
                handled = true;
            }
            break;
        case WM_MBUTTONDOWN:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseDown;
                step.button = MouseButton::Middle;
                handled = true;
            }
            break;
        case WM_MBUTTONUP:
            if (filters.recordClicks) {
                step.type = MacroStepType::MouseUp;
                step.button = MouseButton::Middle;
                handled = true;
            }
            break;
        case WM_XBUTTONDOWN:
            if (filters.recordClicks) {
                const WORD xBtn = HIWORD(ms->mouseData);
                step.type = MacroStepType::MouseDown;
                step.button = (xBtn == XBUTTON2) ? MouseButton::X2 : MouseButton::X1;
                handled = true;
            }
            break;
        case WM_XBUTTONUP:
            if (filters.recordClicks) {
                const WORD xBtn = HIWORD(ms->mouseData);
                step.type = MacroStepType::MouseUp;
                step.button = (xBtn == XBUTTON2) ? MouseButton::X2 : MouseButton::X1;
                handled = true;
            }
            break;
        case WM_MOUSEWHEEL:
            if (filters.recordScroll) {
                step.type = MacroStepType::MouseScroll;
                step.scrollDelta = static_cast<int32_t>(static_cast<int16_t>(HIWORD(ms->mouseData)));
                handled = true;
            }
            break;
        case WM_MOUSEMOVE:
            if (filters.recordMoves) {
                const double nowMs = HighResTimer::NowMs();
                const double minInterval = static_cast<double>((std::max)(int32_t{ 1 }, filters.moveSampleMs));
                std::lock_guard<std::mutex> lock(m_recordDataMutex);
                if (m_lastMoveMs <= 0.0 || (nowMs - m_lastMoveMs) >= minInterval) {
                    m_lastMoveMs = nowMs;
                    step.type = MacroStepType::MouseMove;
                    handled = true;
                }
            }
            break;
        default:
            break;
    }

    if (handled) {
        AppendRecordedStep(std::move(step));
    }
}

void MacroEngine::HandleKeyboardHook(WPARAM wParam, const KBDLLHOOKSTRUCT* kb) {
    if (kb == nullptr || kb->dwExtraInfo == static_cast<ULONG_PTR>(kInjectedExtraInfo)) {
        return;
    }
    const uint32_t ignoreVk = m_ignoreRecordVk.load(std::memory_order_relaxed);
    if (ignoreVk != 0 && static_cast<uint32_t>(kb->vkCode) == ignoreVk) {
        return; // Don't pollute the recorded macro with the Record/Stop hotkey itself
    }

    bool recordKeys = false;
    {
        std::lock_guard<std::mutex> lock(m_recordDataMutex);
        recordKeys = m_recordFilters.recordKeys;
    }
    if (!recordKeys) {
        return;
    }

    MacroStep step{};
    step.vkCode = static_cast<uint32_t>(kb->vkCode);
    step.modifiers = QueryActiveModifiers();
    step.usePosition = false;

    if (wParam == WM_KEYDOWN || wParam == WM_SYSKEYDOWN) {
        step.type = MacroStepType::KeyDown;
    } else if (wParam == WM_KEYUP || wParam == WM_SYSKEYUP) {
        step.type = MacroStepType::KeyUp;
    } else {
        return;
    }

    AppendRecordedStep(std::move(step));
}

LRESULT CALLBACK MacroEngine::LowLevelMouseProc(int nCode, WPARAM wParam, LPARAM lParam) {
    if (nCode == HC_ACTION) {
        MacroEngine* recorder = s_activeRecorder.load(std::memory_order_acquire);
        if (recorder != nullptr && !recorder->m_recordStopRequested.load(std::memory_order_relaxed)) {
            recorder->HandleMouseHook(wParam, reinterpret_cast<const MSLLHOOKSTRUCT*>(lParam));
        }
    }
    return CallNextHookEx(nullptr, nCode, wParam, lParam);
}

LRESULT CALLBACK MacroEngine::LowLevelKeyboardProc(int nCode, WPARAM wParam, LPARAM lParam) {
    if (nCode == HC_ACTION) {
        MacroEngine* recorder = s_activeRecorder.load(std::memory_order_acquire);
        if (recorder != nullptr && !recorder->m_recordStopRequested.load(std::memory_order_relaxed)) {
            recorder->HandleKeyboardHook(wParam, reinterpret_cast<const KBDLLHOOKSTRUCT*>(lParam));
        }
    }
    return CallNextHookEx(nullptr, nCode, wParam, lParam);
}

void MacroEngine::RecordLoop() {
    // Ensure this thread has a Win32 message queue before posting WM_QUIT or hooking.
    MSG msg{};
    PeekMessageW(&msg, nullptr, WM_USER, WM_USER, PM_NOREMOVE);
    m_recordThreadId.store(GetCurrentThreadId(), std::memory_order_release);

    HMODULE hMod = GetModuleHandleW(nullptr);
    m_mouseHook = SetWindowsHookExW(WH_MOUSE_LL, LowLevelMouseProc, hMod, 0);
    m_keyboardHook = SetWindowsHookExW(WH_KEYBOARD_LL, LowLevelKeyboardProc, hMod, 0);

    const bool ok = (m_mouseHook != nullptr && m_keyboardHook != nullptr);
    if (!ok) {
        if (m_mouseHook != nullptr) {
            UnhookWindowsHookEx(m_mouseHook);
            m_mouseHook = nullptr;
        }
        if (m_keyboardHook != nullptr) {
            UnhookWindowsHookEx(m_keyboardHook);
            m_keyboardHook = nullptr;
        }
    }

    {
        std::lock_guard<std::mutex> readyLock(m_hookReadyMutex);
        m_hookInitSucceeded = ok;
        m_recording.store(ok, std::memory_order_release);
        m_hookReady.store(true, std::memory_order_release);
    }
    m_hookReadyCv.notify_all();

    if (!ok) {
        m_recordThreadId.store(0, std::memory_order_release);
        return;
    }

    while (!m_recordStopRequested.load(std::memory_order_acquire)) {
        const BOOL gm = GetMessageW(&msg, nullptr, 0, 0);
        if (gm <= 0) {
            break;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    if (m_mouseHook != nullptr) {
        UnhookWindowsHookEx(m_mouseHook);
        m_mouseHook = nullptr;
    }
    if (m_keyboardHook != nullptr) {
        UnhookWindowsHookEx(m_keyboardHook);
        m_keyboardHook = nullptr;
    }

    m_recordThreadId.store(0, std::memory_order_release);
    m_recording.store(false, std::memory_order_release);
}

void MacroEngine::PlaybackLoop() {
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL);
    THREAD_POWER_THROTTLING_STATE powerState{};
    powerState.Version = THREAD_POWER_THROTTLING_CURRENT_VERSION;
    powerState.ControlMask = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    powerState.StateMask = 0;
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &powerState, sizeof(powerState));

    ScopedTimerResolution timerResolution(1);

    MacroDocument doc{};
    SafetyConfig safety{};
    {
        std::lock_guard<std::mutex> lock(m_playbackDataMutex);
        doc = m_playbackDoc;
        safety = m_playbackSafety;
    }

    HighResTimer timer;
    NaturalPacing pacing;

    // Track held keys & mouse buttons so early stop / emergency stop never leaves stuck inputs
    std::vector<uint32_t> heldKeys;
    std::vector<MouseButton> heldButtons;
    auto releaseAllHeld = [&]() {
        for (auto it = heldKeys.rbegin(); it != heldKeys.rend(); ++it) {
            InputSender::KeyUp(*it);
        }
        heldKeys.clear();
        for (auto it = heldButtons.rbegin(); it != heldButtons.rend(); ++it) {
            InputSender::MouseUp(*it);
        }
        heldButtons.clear();
    };

    auto checkStop = [&]() -> bool {
        if (m_playbackStopRequested.load(std::memory_order_acquire)) return true;
        if (((GetAsyncKeyState(VK_ESCAPE) & 0x8000) != 0) && ((GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0)) {
            m_playbackStopRequested.store(true, std::memory_order_release);
            return true;
        }
        return false;
    };

    const double speed = std::clamp(doc.playback.speedMultiplier, 0.1, 20.0);
    const int32_t totalSteps = static_cast<int32_t>(doc.steps.size());
    const double playbackStartMs = HighResTimer::NowMs();

    uint64_t actionCount = 0;
    int32_t currentLoop = 0;

    auto resolvePos = [&](const MacroStep& step) -> std::optional<std::pair<int32_t, int32_t>> {
        if (!step.usePosition) {
            return std::nullopt;
        }
        return pacing.ApplyDrift(step.x, step.y, doc.playback.pacing);
    };

    auto durationExpired = [&]() -> bool {
        if (doc.playback.repeatMode != RepeatMode::Duration) {
            return false;
        }
        const double elapsedSec = (HighResTimer::NowMs() - playbackStartMs) / 1000.0;
        return doc.playback.repeatDurationSec <= 0.0 || elapsedSec >= doc.playback.repeatDurationSec;
    };

    while (!m_playbackStopRequested.load(std::memory_order_acquire)) {
        if (doc.playback.repeatMode == RepeatMode::Count) {
            if (currentLoop >= doc.playback.loopCount) {
                break;
            }
        } else if (durationExpired()) {
            break;
        }

        ++currentLoop;

        for (int32_t stepIdx = 0; stepIdx < totalSteps; ++stepIdx) {
            if (checkStop() || durationExpired()) {
                break;
            }

            // Window focus lock
            bool elevatedWarning = false;
            while (safety.windowLockEnabled && !m_playbackStopRequested.load(std::memory_order_acquire)) {
                const bool focused = WindowManager::IsTargetWindowFocusedAndActive(
                    safety, nullptr, &elevatedWarning);
                if (focused) {
                    break;
                }

                LiveStats paused{};
                paused.state = EngineState::PausedFocus;
                paused.clickCount = actionCount;
                paused.currentMacroStep = stepIdx;
                paused.totalMacroSteps = totalSteps;
                paused.currentLoop = currentLoop;
                paused.targetElevatedWarning = elevatedWarning;
                paused.statusDetail = elevatedWarning
                    ? L"Target window is elevated"
                    : L"Paused: target window not focused";
                PublishStats(paused, false);

                timer.WaitMilliseconds(kFocusPollMs, m_playbackStopRequested);
            }

            if (m_playbackStopRequested.load(std::memory_order_acquire) || durationExpired()) {
                break;
            }

            LiveStats playStats{};
            playStats.state = EngineState::PlayingMacro;
            playStats.clickCount = actionCount;
            playStats.currentMacroStep = stepIdx;
            playStats.totalMacroSteps = totalSteps;
            playStats.currentLoop = currentLoop;
            playStats.targetElevatedWarning = elevatedWarning;
            PublishStats(playStats, false);

            const MacroStep& step = doc.steps[static_cast<size_t>(stepIdx)];
            switch (step.type) {
                case MacroStepType::Delay: {
                    double ms = static_cast<double>((std::max)(int32_t{ 0 }, step.delayMs)) / speed;
                    ms = pacing.ApplyIntervalJitter(ms, doc.playback.pacing);
                    timer.WaitMilliseconds(ms, m_playbackStopRequested);
                    break;
                }
                case MacroStepType::MouseClick: {
                    const auto pos = resolvePos(step);
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        void* bg = reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd));
                        InputSender::PostMouseClick(bg, step.button, pos ? pos->first : 0, pos ? pos->second : 0, pos.has_value());
                    } else {
                        const double holdMs = pacing.SampleHoldDurationMs(doc.playback.pacing);
                        if (holdMs <= 0.0) {
                            InputSender::MouseClickBatch(step.button, 1, pos);
                        } else {
                            InputSender::MouseDown(step.button, pos);
                            timer.WaitMilliseconds(holdMs, m_playbackStopRequested);
                            InputSender::MouseUp(step.button, pos);
                        }
                    }
                    ++actionCount;
                    break;
                }
                case MacroStepType::MouseDown: {
                    const auto pos = resolvePos(step);
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        void* bg = reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd));
                        InputSender::PostMouseButton(bg, step.button, true, pos ? pos->first : 0, pos ? pos->second : 0, pos.has_value());
                    } else {
                        InputSender::MouseDown(step.button, pos);
                        if (std::find(heldButtons.begin(), heldButtons.end(), step.button) == heldButtons.end()) {
                            heldButtons.push_back(step.button);
                        }
                    }
                    ++actionCount;
                    break;
                }
                case MacroStepType::MouseUp: {
                    const auto pos = resolvePos(step);
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        void* bg = reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd));
                        InputSender::PostMouseButton(bg, step.button, false, pos ? pos->first : 0, pos ? pos->second : 0, pos.has_value());
                    } else {
                        InputSender::MouseUp(step.button, pos);
                        heldButtons.erase(std::remove(heldButtons.begin(), heldButtons.end(), step.button), heldButtons.end());
                    }
                    break;
                }
                case MacroStepType::MouseMove: {
                    if (!(safety.backgroundWindowMode && safety.targetHwnd != 0)) {
                        const auto pos = pacing.ApplyDrift(step.x, step.y, doc.playback.pacing);
                        InputSender::MoveMouseAbsolute(pos.first, pos.second);
                    }
                    break;
                }
                case MacroStepType::MouseScroll:
                    if (!(safety.backgroundWindowMode && safety.targetHwnd != 0)) {
                        InputSender::MouseScroll(step.scrollDelta, resolvePos(step));
                    }
                    break;
                case MacroStepType::KeyPress: {
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        InputSender::PostKeyPress(reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd)), step.vkCode);
                    } else {
                        const double holdMs = pacing.SampleHoldDurationMs(doc.playback.pacing);
                        ExecuteKeyPressStep(step.vkCode, step.modifiers, holdMs, timer, m_playbackStopRequested);
                    }
                    ++actionCount;
                    break;
                }
                case MacroStepType::KeyDown:
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        InputSender::PostKeyEvent(reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd)), step.vkCode, true);
                    } else {
                        InputSender::KeyDown(step.vkCode);
                        if (std::find(heldKeys.begin(), heldKeys.end(), step.vkCode) == heldKeys.end()) {
                            heldKeys.push_back(step.vkCode);
                        }
                    }
                    ++actionCount;
                    break;
                case MacroStepType::KeyUp:
                    if (safety.backgroundWindowMode && safety.targetHwnd != 0) {
                        InputSender::PostKeyEvent(reinterpret_cast<void*>(static_cast<uintptr_t>(safety.targetHwnd)), step.vkCode, false);
                    } else {
                        InputSender::KeyUp(step.vkCode);
                        heldKeys.erase(std::remove(heldKeys.begin(), heldKeys.end(), step.vkCode), heldKeys.end());
                    }
                    break;
                case MacroStepType::TextType:
                    InputSender::TypeUnicodeText(step.text);
                    ++actionCount;
                    break;
            }
        }
    }

    releaseAllHeld();
    m_playing.store(false, std::memory_order_release);

    LiveStats finalStats{};
    finalStats.state = EngineState::Idle;
    finalStats.clickCount = actionCount;
    finalStats.currentMacroStep = -1;
    finalStats.totalMacroSteps = totalSteps;
    finalStats.currentLoop = currentLoop;
    PublishStats(finalStats, true);
}

} // namespace bp
