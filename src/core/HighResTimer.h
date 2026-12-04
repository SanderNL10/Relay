#pragma once

#include <atomic>
#include <chrono>
#include <cstdint>
#include <functional>
#include <string>

namespace bp {

struct CpuBenchmarkResult {
    std::wstring cpuBrand;
    uint32_t physicalCores = 1;
    uint32_t logicalCores = 1;
    double maxGhz = 0.0;
    uint32_t l1CacheKb = 0;
    uint32_t l2CacheKb = 0;
    double l3CacheMb = 0.0;
    double singleThreadMops = 0.0;
    double multiThreadMops = 0.0;
    double avgJitterMs = 0.0;
    double p95JitterMs = 0.0;
    double cpuLoadPercent = 0.0;
    double recommendedCps = 120.0;
    bool cancelled = false;
};

using BenchmarkProgressCallback = std::function<void(double remainingSec, const wchar_t* stage)>;

class ScopedTimerResolution {
public:
    explicit ScopedTimerResolution(uint32_t periodMs = 1);
    ~ScopedTimerResolution();

    ScopedTimerResolution(const ScopedTimerResolution&) = delete;
    ScopedTimerResolution& operator=(const ScopedTimerResolution&) = delete;

private:
    uint32_t m_periodMs = 0;
    bool m_active = false;
};

class HighResTimer {
public:
    HighResTimer();
    ~HighResTimer();

    HighResTimer(const HighResTimer&) = delete;
    HighResTimer& operator=(const HighResTimer&) = delete;

    HighResTimer(HighResTimer&& other) noexcept;
    HighResTimer& operator=(HighResTimer&& other) noexcept;

    static int64_t NowQpc();
    static double QpcToMs(int64_t delta);
    static double NowMs();
    static CpuBenchmarkResult BenchmarkRecommendedCps(
        BenchmarkProgressCallback onProgress = nullptr,
        const std::atomic<bool>* cancelFlag = nullptr);

    bool WaitMilliseconds(double ms, const std::atomic<bool>& cancelFlag);
    bool WaitUntil(std::chrono::steady_clock::time_point target, const std::atomic<bool>& cancelFlag);

private:
    void* m_timer = nullptr;
};

} // namespace bp
