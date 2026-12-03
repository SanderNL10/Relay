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

CpuBenchmarkResult HighResTimer::BenchmarkRecommendedCps() {
    CpuBenchmarkResult out{};
    out.logicalCores = (std::max)(1u, std::thread::hardware_concurrency());
    out.physicalCores = out.logicalCores;
    out.cpuBrand = QueryCpuBrand();
    QueryCpuTopologyAndCaches(out);
    out.maxGhz = QueryMaxCpuGhz(out.logicalCores);

    ScopedTimerResolution res(1);
    HighResTimer timer;
    std::atomic<bool> neverCancel{ false };

    // Single-core integer mix to gauge raw per-core IPC/frequency
    const int64_t compStart = NowQpc();
    volatile uint64_t acc = 0x9E3779B97F4A7C15ULL;
    for (uint32_t i = 0; i < 250000u; ++i) {
        acc = (acc ^ (acc >> 30)) * 0xBF58476D1CE4E5B9ULL + i;
    }
    const double computeMs = QpcToMs(NowQpc() - compStart);

    // Sample live system CPU load + OS scheduling jitter across 60 x 2 ms ticks (~120 ms)
    FILETIME idle0{}, kernel0{}, user0{};
    FILETIME idle1{}, kernel1{}, user1{};
    const bool hasTimes0 = GetSystemTimes(&idle0, &kernel0, &user0) != FALSE;

    constexpr int kSamples = 60;
    double jitterSumMs = 0.0;
    auto deadline = std::chrono::steady_clock::now();
    const auto step = std::chrono::microseconds(2000);

    for (int i = 0; i < kSamples; ++i) {
        deadline += step;
        timer.WaitUntil(deadline, neverCancel);
        const auto actual = std::chrono::steady_clock::now();
        jitterSumMs += std::abs(std::chrono::duration<double, std::milli>(actual - deadline).count());
    }

    const bool hasTimes1 = GetSystemTimes(&idle1, &kernel1, &user1) != FALSE;
    out.avgJitterMs = jitterSumMs / static_cast<double>(kSamples);

    if (hasTimes0 && hasTimes1) {
        const uint64_t idleDelta = FileTimeToU64(idle1) - FileTimeToU64(idle0);
        const uint64_t totalDelta = (FileTimeToU64(kernel1) - FileTimeToU64(kernel0))
            + (FileTimeToU64(user1) - FileTimeToU64(user0));
        if (totalDelta > 0) {
            const double busy = static_cast<double>(totalDelta > idleDelta ? (totalDelta - idleDelta) : 0ULL);
            out.cpuLoadPercent = std::clamp((busy * 100.0) / static_cast<double>(totalDelta), 0.0, 100.0);
        }
    }

    // Weighted hardware + live-runtime score -> smooth, zero-drop recommended CPS (40..400)
    // Weak/busy CPUs get a conservative cap; high-core/high-clock CPUs with low jitter get higher caps.
    double score = 0.0;
    score += std::clamp(static_cast<double>(out.physicalCores) / 8.0, 0.20, 2.0) * 35.0;
    score += std::clamp(static_cast<double>(out.logicalCores) / 16.0, 0.20, 2.0) * 20.0;
    score += std::clamp((out.maxGhz > 0.0 ? out.maxGhz : 3.2) / 4.5, 0.35, 1.4) * 25.0;
    score += std::clamp((out.l3CacheMb + (out.l2CacheKb / 1024.0)) / 32.0, 0.15, 1.8) * 15.0;
    score += std::clamp(2.5 / (std::max)(0.35, computeMs), 0.25, 1.5) * 20.0;

    const double jitterFactor = (out.avgJitterMs < 0.15) ? 1.0
        : (out.avgJitterMs < 0.35) ? 0.85
        : (out.avgJitterMs < 0.70) ? 0.68 : 0.50;
    const double loadFactor = (out.cpuLoadPercent < 45.0) ? 1.0
        : (out.cpuLoadPercent < 75.0) ? 0.78 : 0.50;

    double rawCps = 30.0 + score * 1.9 * jitterFactor * loadFactor;
    out.recommendedCps = std::clamp(std::round(rawCps / 10.0) * 10.0, 40.0, 400.0);
    return out;
}

} // namespace bp
