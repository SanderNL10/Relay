#include "core/HighResTimer.h"
#include "core/JsonStorage.h"
#include "core/NaturalPacing.h"
#include "core/Types.h"
#include "win32/DpiHelper.h"
#include "win32/InputSender.h"
#include "win32/WindowManager.h"

#include <atomic>
#include <cmath>
#include <filesystem>
#include <iostream>

using namespace bp;

static int g_failures = 0;

#define CHECK(cond, msg)                                                           \
    do {                                                                           \
        if (!(cond)) {                                                             \
            std::cerr << "[FAIL] " << msg << " (" << #cond << ")\n";               \
            ++g_failures;                                                          \
        } else {                                                                   \
            std::cout << "[PASS] " << msg << "\n";                                 \
        }                                                                          \
    } while (0)

int main() {
    std::cout << "=== BluePulse Engine & Core Verification Suite ===\n";

    // 1. HighResTimer precision test (target 15.0 ms)
    {
        HighResTimer timer;
        std::atomic<bool> cancel{ false };
        double t0 = HighResTimer::NowMs();
        bool completed = timer.WaitMilliseconds(15.0, cancel);
        double elapsed = HighResTimer::NowMs() - t0;
        CHECK(completed, "HighResTimer completed without cancel");
        CHECK(elapsed >= 14.0 && elapsed <= 22.0, "HighResTimer 15ms wait within tolerance (" + std::to_string(elapsed) + " ms)");

        // Cancellation test
        std::atomic<bool> cancelNow{ true };
        double t1 = HighResTimer::NowMs();
        bool completed2 = timer.WaitMilliseconds(500.0, cancelNow);
        double elapsed2 = HighResTimer::NowMs() - t1;
        CHECK(!completed2 && elapsed2 < 5.0, "HighResTimer cancels immediately when flag set");

        // 200 CPS (5ms) drift-free steady_clock pacing test with ScopedTimerResolution(1)
        {
            ScopedTimerResolution res(1);
            auto deadline = std::chrono::steady_clock::now();
            auto start = deadline;
            const auto step = std::chrono::milliseconds(5);
            for (int i = 0; i < 20; ++i) {
                deadline += step;
                timer.WaitUntil(deadline, cancel);
            }
            double totalMs = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count();
            double measuredCps = 20000.0 / totalMs;
            CHECK(measuredCps >= 180.0 && measuredCps <= 220.0, "200 CPS drift-free pacing accurate (" + std::to_string(measuredCps) + " CPS)");
        }

        // Full hardware + runtime CPU power benchmark test (with progress callback + cancellation test)
        {
            int progressCalls = 0;
            double lastRemaining = 999.0;
            auto bench = HighResTimer::BenchmarkRecommendedCps(
                [&](double remSec, const wchar_t*) {
                    ++progressCalls;
                    lastRemaining = remSec;
                },
                nullptr);
            CHECK(!bench.cancelled && bench.recommendedCps >= 15.0 && bench.recommendedCps <= 1000.0 &&
                  bench.singleThreadMops > 0.0 && bench.multiThreadMops > 0.0 && progressCalls >= 5 && lastRemaining <= 0.05,
                "CPU Power Benchmark: " + std::to_string(bench.recommendedCps) + " CPS | " +
                std::to_string(bench.physicalCores) + "C/" + std::to_string(bench.logicalCores) + "T | ST:" +
                std::to_string(static_cast<int>(bench.singleThreadMops)) + "Mops/s MT:" +
                std::to_string(static_cast<int>(bench.multiThreadMops)) + "Mops/s | load:" +
                std::to_string(static_cast<int>(bench.cpuLoadPercent)) + "% avgJitter:" +
                std::to_string(bench.avgJitterMs) + "ms p95:" + std::to_string(bench.p95JitterMs) + "ms");

            std::atomic<bool> preCancel{ true };
            auto cancelledBench = HighResTimer::BenchmarkRecommendedCps(nullptr, &preCancel);
            CHECK(cancelledBench.cancelled, "CPU Power Benchmark honors cancellation flag immediately");
        }

        // Zero-focus background input guard test (null HWND must fail safely)
        {
            CHECK(InputSender::PostMouseClickBatch(nullptr, MouseButton::Left, 4, 0, 0, false) == 0,
                "PostMouseClickBatch rejects null HWND safely");
            CHECK(!InputSender::SendAntiAfkPulse(nullptr, 0x20, false),
                "SendAntiAfkPulse rejects null HWND safely");
        }
    }

    // 2. NaturalPacing bounds & distribution test
    {
        NaturalPacing pacing;
        NaturalPacingConfig cfg;
        cfg.enabled = true;
        cfg.jitterPercent = 15.0;
        cfg.holdMinMs = 25;
        cfg.holdMaxMs = 65;
        cfg.driftEnabled = true;
        cfg.driftRadiusPx = 3;

        double sum = 0.0;
        bool boundsOk = true;
        bool driftOk = true;
        for (int i = 0; i < 200; ++i) {
            double v = pacing.ApplyIntervalJitter(100.0, cfg);
            if (v < 39.9 || v > 220.1) boundsOk = false;
            sum += v;

            double hold = pacing.SampleHoldDurationMs(cfg);
            if (hold < 25.0 || hold > 65.0) boundsOk = false;

            auto [dx, dy] = pacing.ApplyDrift(500, 500, cfg);
            double dist = std::hypot(dx - 500, dy - 500);
            if (dist > 3.5) driftOk = false;
        }
        double mean = sum / 200.0;
        CHECK(boundsOk, "NaturalPacing jitter & hold durations within bounds");
        CHECK(mean > 85.0 && mean < 115.0, "NaturalPacing Gaussian mean centered near 100ms (" + std::to_string(mean) + " ms)");
        CHECK(driftOk, "NaturalPacing coordinate drift stays within 3px radius");
    }

    // 3. JsonStorage round-trip persistence test (in temp dir)
    {
        auto tempRoot = std::filesystem::temp_directory_path() / L"BluePulseTestData";
        std::error_code ec;
        std::filesystem::remove_all(tempRoot, ec);
        JsonStorage::SetDataRootForTesting(tempRoot.wstring());

        AppConfig saved;
        saved.clicker.intervalMs = 42.5;
        saved.clicker.button = MouseButton::Right;
        saved.clicker.action = ClickAction::Double;
        saved.clicker.triggerMode = TriggerMode::Burst;
        saved.clicker.burstCount = 25;
        saved.clicker.targetMode = TargetMode::MultiPoint;
        saved.clicker.multiPoints.push_back(ClickPoint{ 120, 340, MouseButton::Left, 2, 75, L"Button A" });
        saved.clicker.pacing.enabled = true;
        saved.clicker.pacing.driftEnabled = true;
        saved.hotkeys.clickerToggle = HotkeyBinding{ 0x05, 1, true };
        saved.safety.windowLockEnabled = true;
        saved.safety.lockedWindowTitle = L"Test Window \"Alpha\"";
        saved.safety.backgroundWindowMode = true;
        saved.safety.antiAfkEnabled = true;
        saved.safety.antiAfkIntervalSec = 45;
        saved.safety.antiAfkAction = AntiAfkAction::MouseClick;
        saved.safety.antiAfkKeyVk = 'W';
        saved.safety.antiAfkMouseButton = MouseButton::Right;
        saved.safety.antiAfkUsePos = true;
        saved.safety.antiAfkX = 320;
        saved.safety.antiAfkY = 240;
        saved.safety.antiAfkMacroName = L"Smoke Macro";
        saved.safety.accentPreset = 7;
        saved.safety.hudCompact = true;
        saved.safety.hudShowRecord = false;

        CHECK(JsonStorage::SaveSession(saved), "JsonStorage::SaveSession writes session.json");
        AppConfig loaded;
        CHECK(JsonStorage::LoadSession(loaded), "JsonStorage::LoadSession reads session.json");
        CHECK(std::abs(loaded.clicker.intervalMs - 42.5) < 0.01, "Session intervalMs preserved");
        CHECK(loaded.clicker.button == MouseButton::Right && loaded.clicker.burstCount == 25, "Session clicker fields preserved");
        CHECK(loaded.clicker.multiPoints.size() == 1 && loaded.clicker.multiPoints[0].x == 120 && loaded.clicker.multiPoints[0].label == L"Button A", "Session multiPoints preserved");
        CHECK(loaded.hotkeys.clickerToggle == saved.hotkeys.clickerToggle, "Session mouse hotkey preserved");
        CHECK(loaded.safety.lockedWindowTitle == L"Test Window \"Alpha\"", "Session escaped quotes preserved");
        CHECK(loaded.safety.antiAfkEnabled && loaded.safety.antiAfkIntervalSec == 45 &&
              loaded.safety.antiAfkAction == AntiAfkAction::MouseClick &&
              loaded.safety.antiAfkKeyVk == 'W' && loaded.safety.antiAfkMouseButton == MouseButton::Right &&
              loaded.safety.antiAfkUsePos && loaded.safety.antiAfkX == 320 && loaded.safety.antiAfkY == 240 &&
              loaded.safety.antiAfkMacroName == L"Smoke Macro" &&
              loaded.safety.accentPreset == 7 && loaded.safety.hudCompact && !loaded.safety.hudShowRecord,
              "Session custom Keep-Active, theme preset & HUD config preserved");

        MacroDocument macro;
        macro.name = L"Smoke Macro";
        macro.playback.speedMultiplier = 2.0;
        macro.playback.loopCount = 3;
        MacroStep s1; s1.type = MacroStepType::MouseClick; s1.x = 640; s1.y = 480; s1.button = MouseButton::Left;
        MacroStep s2; s2.type = MacroStepType::Delay; s2.delayMs = 150;
        MacroStep s3; s3.type = MacroStepType::TextType; s3.text = L"Hello BluePulse!";
        macro.steps = { s1, s2, s3 };

        CHECK(JsonStorage::SaveMacro(macro), "JsonStorage::SaveMacro writes macro file");
        MacroDocument loadedMacro;
        CHECK(JsonStorage::LoadMacro(L"Smoke Macro", loadedMacro), "JsonStorage::LoadMacro reads macro file");
        CHECK(loadedMacro.steps.size() == 3 && loadedMacro.steps[2].text == L"Hello BluePulse!", "Macro steps & text preserved");

        JsonStorage::SetDataRootForTesting(L"");
        std::filesystem::remove_all(tempRoot, ec);
    }

    // 4. DpiHelper & WindowManager sanity
    {
        auto vs = DpiHelper::GetVirtualScreenRect();
        CHECK(vs.width > 0 && vs.height > 0, "Virtual screen rect valid (" + std::to_string(vs.width) + "x" + std::to_string(vs.height) + ")");
        auto [ax, ay] = DpiHelper::PhysicalToSendInputAbs(vs.left, vs.top);
        auto [bx, by] = DpiHelper::PhysicalToSendInputAbs(vs.left + vs.width - 1, vs.top + vs.height - 1);
        CHECK(ax >= 0 && ax <= 10 && ay >= 0 && ay <= 10, "Top-left virtual pixel maps near (0,0)");
        CHECK(bx >= 65520 && bx <= 65535 && by >= 65520 && by <= 65535, "Bottom-right virtual pixel maps near (65535,65535)");

        auto wins = WindowManager::EnumerateVisibleWindows(nullptr);
        CHECK(true, "WindowManager enumerated " + std::to_string(wins.size()) + " visible windows");
    }

    std::cout << "=== Result: " << (g_failures == 0 ? "ALL PASSED" : std::to_string(g_failures) + " FAILED") << " ===\n";
    return g_failures == 0 ? 0 : 1;
}
