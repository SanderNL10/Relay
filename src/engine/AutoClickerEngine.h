#pragma once

#include "core/Types.h"

#include <atomic>
#include <functional>
#include <mutex>
#include <thread>

namespace bp {

// Executes high-precision automated mouse clicking on a dedicated worker thread.
class AutoClickerEngine {
public:
    AutoClickerEngine();
    ~AutoClickerEngine();

    AutoClickerEngine(const AutoClickerEngine&) = delete;
    AutoClickerEngine& operator=(const AutoClickerEngine&) = delete;
    AutoClickerEngine(AutoClickerEngine&&) = delete;
    AutoClickerEngine& operator=(AutoClickerEngine&&) = delete;

    void SetStatsCallback(std::function<void(LiveStats)> cb);
    void UpdateConfig(const ClickerConfig& cfg, const SafetyConfig& safety);

    void Start();
    void Stop();
    void RequestStopFast() noexcept;
    void Toggle();
    void SetHoldActive(bool down);
    void SetStopHotkeyVk(uint32_t vkCode, bool isMouse) noexcept;

    bool IsRunning() const;
    LiveStats GetStats() const;

private:
    void WorkerLoop();
    void StartLocked();
    void StopLocked();
    void JoinFinishedWorkerLocked();
    void PublishStats(const LiveStats& stats, bool force);

    ClickerConfig m_config{};
    SafetyConfig m_safety{};
    mutable std::mutex m_configMutex;

    std::function<void(LiveStats)> m_statsCallback;
    mutable std::mutex m_callbackMutex;

    LiveStats m_stats{};
    mutable std::mutex m_statsMutex;

    std::mutex m_lifecycleMutex;
    std::thread m_worker;
    std::atomic<bool> m_running{ false };
    std::atomic<bool> m_stopRequested{ false };
    std::atomic<bool> m_holdActive{ false };
    std::atomic<uint32_t> m_stopVk{ 0x75 }; // Default VK_F6
    std::atomic<bool> m_stopIsMouse{ false };
    std::atomic<uint64_t> m_configVersion{ 0 };
    double m_frameIntervalMs = 16.6;
    double m_lastStatsEmitMs = 0.0;
};

} // namespace bp
