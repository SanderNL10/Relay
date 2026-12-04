#include "core/HighResTimer.h"

#include <windows.h>
#include <mmsystem.h>
#include <powerbase.h>
#include <intrin.h>

#include <algorithm>
#include <cmath>
#include <limits>
#include <thread>
#include <type_traits>
#include <vector>

#ifndef CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
#define CREATE_WAITABLE_TIMER_HIGH_RESOLUTION 0x00000002
#endif

namespace bp {

static_assert(std::is_same_v<HANDLE, void*>, "Expected Windows HANDLE to be void*");

namespace {

int64_t QueryQpcFrequency() {
    LARGE_INTEGER freq{};
    QueryPerformanceFrequency(&freq);
    return freq.QuadPart > 0 ? freq.QuadPart : 1;
}

int64_t GetQpcFrequency() {
    static const int64_t kFreq = QueryQpcFrequency();
    return kFreq;
}

} // namespace

ScopedTimerResolution::ScopedTimerResolution(uint32_t periodMs)
    : m_periodMs(periodMs) {
    if (m_periodMs > 0 && timeBeginPeriod(static_cast<UINT>(m_periodMs)) == TIMERR_NOERROR) {
        m_active = true;
    }
}

ScopedTimerResolution::~ScopedTimerResolution() {
    if (m_active) {
        timeEndPeriod(static_cast<UINT>(m_periodMs));
        m_active = false;
    }
}

HighResTimer::HighResTimer() {
    HANDLE timer = CreateWaitableTimerExW(
        nullptr,
        nullptr,
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
        TIMER_ALL_ACCESS);
    if (timer == nullptr) {
        timer = CreateWaitableTimerW(nullptr, FALSE, nullptr);
    }
    m_timer = timer;
}

HighResTimer::~HighResTimer() {
    if (m_timer != nullptr) {
        CloseHandle(static_cast<HANDLE>(m_timer));
        m_timer = nullptr;
    }
}

HighResTimer::HighResTimer(HighResTimer&& other) noexcept
    : m_timer(other.m_timer) {
    other.m_timer = nullptr;
}

HighResTimer& HighResTimer::operator=(HighResTimer&& other) noexcept {
    if (this != &other) {
        if (m_timer != nullptr) {
            CloseHandle(static_cast<HANDLE>(m_timer));
        }
        m_timer = other.m_timer;
        other.m_timer = nullptr;
    }
    return *this;
}

int64_t HighResTimer::NowQpc() {
    LARGE_INTEGER counter{};
    QueryPerformanceCounter(&counter);
    return counter.QuadPart;
}

double HighResTimer::QpcToMs(int64_t delta) {
    return (static_cast<double>(delta) * 1000.0) / static_cast<double>(GetQpcFrequency());
}

double HighResTimer::NowMs() {
    return QpcToMs(NowQpc());
}

bool HighResTimer::WaitMilliseconds(double ms, const std::atomic<bool>& cancelFlag) {
    if (cancelFlag.load(std::memory_order_relaxed)) {
        return false;
    }
    if (ms <= 0.0 || !std::isfinite(ms)) {
        return true;
    }

    const int64_t startQpc = NowQpc();
    const double ticksDouble = (ms / 1000.0) * static_cast<double>(GetQpcFrequency());
    const double maxTicks = static_cast<double>((std::numeric_limits<int64_t>::max)() - startQpc);
    const int64_t deltaTicks = ticksDouble >= maxTicks
        ? (std::numeric_limits<int64_t>::max)() - startQpc
        : static_cast<int64_t>(std::llround(ticksDouble));
    const int64_t targetQpc = startQpc + deltaTicks;

    constexpr double kSleepThresholdMs = 0.6;
    constexpr double kSleepMarginMs = 0.55;
    constexpr double kMaxChunkMs = 20.0;

    for (;;) {
        if (cancelFlag.load(std::memory_order_relaxed)) {
            return false;
        }

        const int64_t now = NowQpc();
        if (now >= targetQpc) {
            return true;
        }

        const double remainingMs = QpcToMs(targetQpc - now);

        if (remainingMs > kSleepThresholdMs) {
            if (m_timer != nullptr) {
                const double sleepMs = (std::min)(kMaxChunkMs, remainingMs - kSleepMarginMs);
                // Negative dueTime specifies relative interval in 100-nanosecond units.
                const int64_t rel100ns = -(std::max)(int64_t{ 1 }, static_cast<int64_t>(sleepMs * 10000.0));
                LARGE_INTEGER dueTime{};
                dueTime.QuadPart = rel100ns;
                if (SetWaitableTimer(static_cast<HANDLE>(m_timer), &dueTime, 0, nullptr, nullptr, FALSE)) {
                    WaitForSingleObject(static_cast<HANDLE>(m_timer), 50);
                    continue;
                }
            }

            if (remainingMs > 2.0) {
                const DWORD fallbackMs = static_cast<DWORD>((std::min)(15.0, remainingMs - 1.0));
                Sleep(fallbackMs > 0 ? fallbackMs : 1);
            } else {
                SwitchToThread();
            }
        } else {
            // Final ~0.5ms: spin-yield to hit sub-millisecond deadline without full CPU burn.
            if (remainingMs > 0.2) {
                if (!SwitchToThread()) {
                    _mm_pause();
                }
            } else {
                _mm_pause();
            }
        }
    }
}

bool HighResTimer::WaitUntil(std::chrono::steady_clock::time_point target, const std::atomic<bool>& cancelFlag) {
    using namespace std::chrono;
    for (;;) {
        if (cancelFlag.load(std::memory_order_relaxed)) {
            return false;
        }
        const auto now = steady_clock::now();
        if (now >= target) {
            return true;
        }
        const auto remUs = duration_cast<microseconds>(target - now).count();
        if (remUs > 500) {
            // Sleep via high-res waitable timer leaving ~0.35ms margin so CPU stays near 0%
            const double sleepMs = (std::min)(20.0, (static_cast<double>(remUs) / 1000.0) - 0.35);
            const int64_t rel100ns = -(std::max)(int64_t{ 1 }, static_cast<int64_t>(sleepMs * 10000.0));
            LARGE_INTEGER dueTime{};
            dueTime.QuadPart = rel100ns;
            if (m_timer != nullptr && SetWaitableTimer(static_cast<HANDLE>(m_timer), &dueTime, 0, nullptr, nullptr, FALSE)) {
                WaitForSingleObject(static_cast<HANDLE>(m_timer), INFINITE);
            } else {
                Sleep(1);
            }
        } else {
            // Final <=0.5 ms: yield cleanly to other threads
            SwitchToThread();
            _mm_pause();
        }
    }
}

namespace {

struct ProcessorPowerInfo {
    ULONG Number;
    ULONG MaxMhz;
    ULONG CurrentMhz;
    ULONG MhzLimit;
    ULONG MaxIdleState;
    ULONG CurrentIdleState;
};

uint64_t FileTimeToU64(const FILETIME& ft) {
    return (static_cast<uint64_t>(ft.dwHighDateTime) << 32) | ft.dwLowDateTime;
}

std::wstring QueryCpuBrand() {
    int regs[4]{};
    __cpuid(regs, 0x80000000);
    if (static_cast<unsigned>(regs[0]) < 0x80000004u) return L"CPU";
    char brand[49]{};
    __cpuid(reinterpret_cast<int*>(brand), 0x80000002);
    __cpuid(reinterpret_cast<int*>(brand + 16), 0x80000003);
    __cpuid(reinterpret_cast<int*>(brand + 32), 0x80000004);
    std::string s(brand);
    while (!s.empty() && s.front() == ' ') s.erase(s.begin());
    while (!s.empty() && s.back() == ' ') s.pop_back();
    return std::wstring(s.begin(), s.end());
}

void QueryCpuTopologyAndCaches(CpuBenchmarkResult& out) {
    DWORD len = 0;
    GetLogicalProcessorInformationEx(RelationAll, nullptr, &len);
    if (len == 0) return;

    std::vector<uint8_t> buf(len);
    if (!GetLogicalProcessorInformationEx(
            RelationAll,
            reinterpret_cast<PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(buf.data()),
            &len)) {
        return;
    }

    uint32_t physCores = 0;
    uint64_t l1Bytes = 0, l2Bytes = 0, l3Bytes = 0;
    DWORD offset = 0;
    while (offset < len) {
        auto* info = reinterpret_cast<PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(buf.data() + offset);
        if (info->Relationship == RelationProcessorCore) {
            ++physCores;
        } else if (info->Relationship == RelationCache) {
            const auto& c = info->Cache;
            if (c.Level == 1) l1Bytes += c.CacheSize;
            else if (c.Level == 2) l2Bytes += c.CacheSize;
            else if (c.Level == 3) l3Bytes += c.CacheSize;
        }
        offset += info->Size;
    }

    if (physCores > 0) out.physicalCores = physCores;
    out.l1CacheKb = static_cast<uint32_t>(l1Bytes / 1024ULL);
    out.l2CacheKb = static_cast<uint32_t>(l2Bytes / 1024ULL);
    out.l3CacheMb = static_cast<double>(l3Bytes) / (1024.0 * 1024.0);
}

double QueryMaxCpuGhz(uint32_t logicalCores) {
    std::vector<ProcessorPowerInfo> ppi(logicalCores);
    if (CallNtPowerInformation(
            ProcessorInformation,
            nullptr, 0,
            ppi.data(), static_cast<ULONG>(ppi.size() * sizeof(ProcessorPowerInfo))) == 0) {
        ULONG bestMhz = 0;
        for (const auto& p : ppi) {
            bestMhz = (std::max)(bestMhz, (std::max)(p.MaxMhz, p.CurrentMhz));
        }
        if (bestMhz > 0) return static_cast<double>(bestMhz) / 1000.0;
    }
    return 0.0;
}

} // namespace

CpuBenchmarkResult HighResTimer::BenchmarkRecommendedCps(
    BenchmarkProgressCallback onProgress,
    const std::atomic<bool>* cancelFlag) {
    CpuBenchmarkResult out{};
    out.logicalCores = (std::max)(1u, std::thread::hardware_concurrency());
    out.physicalCores = out.logicalCores;
    out.cpuBrand = QueryCpuBrand();
    QueryCpuTopologyAndCaches(out);
    out.maxGhz = QueryMaxCpuGhz(out.logicalCores);

    constexpr double kTotalDurationSec = 2.5;
    const double benchStartMs = NowMs();

    auto isCancelled = [&]() -> bool {
        return cancelFlag != nullptr && cancelFlag->load(std::memory_order_acquire);
    };

    auto reportProgress = [&](const wchar_t* stage) {
        if (!onProgress) return;
        const double elapsedSec = (NowMs() - benchStartMs) / 1000.0;
        const double remaining = (std::max)(0.0, kTotalDurationSec - elapsedSec);
        onProgress(remaining, stage);
    };

    ScopedTimerResolution res(1);
    HighResTimer timer;
    std::atomic<bool> localCancel{ false };
    const std::atomic<bool>& activeCancel = cancelFlag ? *cancelFlag : localCancel;

    reportProgress(L"Measuring single-core CPU power");

    // Phase 1 (~350ms): Single-core deterministic throughput kernel
    constexpr uint32_t kChunkIters = 200000u;
    uint64_t stIters = 0;
    volatile uint64_t sink = 0;
    const double stStartMs = NowMs();
    double lastReportMs = stStartMs;
    while (!isCancelled() && (NowMs() - stStartMs) < 350.0) {
        uint64_t acc = 0x9E3779B97F4A7C15ULL ^ stIters;
        for (uint32_t i = 0; i < kChunkIters; ++i) {
            acc = (acc ^ (acc >> 30)) * 0xBF58476D1CE4E5B9ULL + i;
        }
        sink = acc;
        stIters += kChunkIters;
        const double now = NowMs();
        if (now - lastReportMs >= 100.0) {
            lastReportMs = now;
            reportProgress(L"Measuring single-core CPU power");
        }
    }
    const double stElapsedMs = (std::max)(1.0, NowMs() - stStartMs);
    out.singleThreadMops = (static_cast<double>(stIters) / stElapsedMs) / 1000.0;

    if (isCancelled()) {
        out.cancelled = true;
        return out;
    }

    // Phase 2 (~350ms): Multi-core throughput burst (capped at 8 threads to avoid system stutter)
    reportProgress(L"Measuring multi-core headroom");
    const uint32_t workers = std::clamp(out.physicalCores, 1u, 8u);
    std::atomic<uint64_t> mtTotalIters{ 0 };
    const double mtStartMs = NowMs();
    {
        std::vector<std::thread> pool;
        pool.reserve(workers);
        for (uint32_t w = 0; w < workers; ++w) {
            pool.emplace_back([&, w]() {
                uint64_t localIters = 0;
                uint64_t acc = 0x517CC1B727220A95ULL ^ (static_cast<uint64_t>(w) << 32);
                while (!isCancelled() && (NowMs() - mtStartMs) < 350.0) {
                    for (uint32_t i = 0; i < kChunkIters; ++i) {
                        acc = (acc ^ (acc >> 30)) * 0x94D049BB133111EBULL + i;
                    }
                    localIters += kChunkIters;
                }
                sink = acc;
                mtTotalIters.fetch_add(localIters, std::memory_order_relaxed);
            });
        }
        while (!isCancelled() && (NowMs() - mtStartMs) < 350.0) {
            timer.WaitMilliseconds(100.0, activeCancel);
            reportProgress(L"Measuring multi-core headroom");
        }
        for (auto& t : pool) {
            if (t.joinable()) t.join();
        }
    }
    const double mtElapsedMs = (std::max)(1.0, NowMs() - mtStartMs);
    out.multiThreadMops = (static_cast<double>(mtTotalIters.load(std::memory_order_relaxed)) / mtElapsedMs) / 1000.0;

    if (isCancelled()) {
        out.cancelled = true;
        return out;
    }

    // Phase 3 (~1800ms): High-resolution OS timer & scheduler stability test (2 ms ticks)
    reportProgress(L"Testing timer stability");
    FILETIME idle0{}, kernel0{}, user0{};
    FILETIME idle1{}, kernel1{}, user1{};
    const bool hasTimes0 = GetSystemTimes(&idle0, &kernel0, &user0) != FALSE;

    std::vector<double> jitterSamples;
    jitterSamples.reserve(900);
    auto deadline = std::chrono::steady_clock::now();
    const auto step = std::chrono::microseconds(2000);
    const double timerStartMs = NowMs();
    lastReportMs = timerStartMs;

    while (!isCancelled() && (NowMs() - timerStartMs) < 1750.0) {
        deadline += step;
        if (!timer.WaitUntil(deadline, activeCancel)) {
            break;
        }
        const auto actual = std::chrono::steady_clock::now();
        const double jitterMs = std::abs(std::chrono::duration<double, std::milli>(actual - deadline).count());
        jitterSamples.push_back(jitterMs);

        const double now = NowMs();
        if (now - lastReportMs >= 100.0) {
            lastReportMs = now;
            reportProgress(L"Testing timer stability");
        }
    }

    if (isCancelled()) {
        out.cancelled = true;
        return out;
    }

    const bool hasTimes1 = GetSystemTimes(&idle1, &kernel1, &user1) != FALSE;

    if (!jitterSamples.empty()) {
        double sum = 0.0;
        for (double j : jitterSamples) sum += j;
        out.avgJitterMs = sum / static_cast<double>(jitterSamples.size());
        std::sort(jitterSamples.begin(), jitterSamples.end());
        const size_t p95Idx = (std::min)(jitterSamples.size() - 1, (jitterSamples.size() * 95) / 100);
        out.p95JitterMs = jitterSamples[p95Idx];
    }

    if (hasTimes0 && hasTimes1) {
        const uint64_t idleDelta = FileTimeToU64(idle1) - FileTimeToU64(idle0);
        const uint64_t totalDelta = (FileTimeToU64(kernel1) - FileTimeToU64(kernel0))
            + (FileTimeToU64(user1) - FileTimeToU64(user0));
        if (totalDelta > 0) {
            const double busy = static_cast<double>(totalDelta > idleDelta ? (totalDelta - idleDelta) : 0ULL);
            out.cpuLoadPercent = std::clamp((busy * 100.0) / static_cast<double>(totalDelta), 0.0, 100.0);
        }
    }

    // Dynamic calibration from measured single-core throughput, multi-core capacity, timer stability, and CPU headroom.
    // Normalized around a 6C/12T ~3.6-4.2 GHz mid-range desktop (~180 CPS) with 0.1 CPS decimal resolution.
    const double stScore = std::pow(std::clamp(out.singleThreadMops / 670.0, 0.25, 3.0), 0.55);
    const double effectiveCores = static_cast<double>(out.physicalCores)
        + 0.35 * static_cast<double>(out.logicalCores > out.physicalCores ? (out.logicalCores - out.physicalCores) : 0u);
    const double coreScore = std::pow(std::clamp(effectiveCores / 8.1, 0.35, 3.0), 0.45);
    const double mtEfficiency = out.singleThreadMops > 1.0
        ? std::clamp((out.multiThreadMops / (out.singleThreadMops * static_cast<double>(workers))), 0.45, 1.15)
        : 0.85;
    const double timerScore = 1.0 / (1.0 + out.avgJitterMs * 1.4 + out.p95JitterMs * 0.45);
    const double loadScore = std::clamp(1.0 - (out.cpuLoadPercent / 140.0), 0.35, 1.0);

    const double derivedCps = 225.0 * stScore * coreScore * std::sqrt(mtEfficiency) * timerScore * loadScore;
    out.recommendedCps = std::round(std::clamp(derivedCps, 15.0, 1000.0) * 10.0) / 10.0;

    if (onProgress) {
        onProgress(0.0, L"Complete");
    }
    return out;
}

} // namespace bp
