#include "core/NaturalPacing.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>

namespace bp {

NaturalPacing::NaturalPacing() {
    std::random_device rd;
    std::array<uint32_t, 4> seedData{ rd(), rd(), rd(), rd() };
    std::seed_seq seq(seedData.begin(), seedData.end());
    m_rng.seed(seq);
}

double NaturalPacing::ApplyIntervalJitter(double baseMs, const NaturalPacingConfig& cfg) {
    if (!cfg.enabled || cfg.jitterPercent <= 0.0 || baseMs <= 0.0 || !std::isfinite(baseMs)) {
        return baseMs;
    }

    const double minMs = (std::max)(0.25, baseMs * 0.4);
    const double maxMs = (std::max)(minMs, baseMs * 2.2);
    const double stddev = baseMs * (cfg.jitterPercent / 100.0);

    std::normal_distribution<double> dist(baseMs, stddev);
    std::lock_guard<std::mutex> lock(m_mutex);
    return std::clamp(dist(m_rng), minMs, maxMs);
}

double NaturalPacing::SampleHoldDurationMs(const NaturalPacingConfig& cfg) {
    if (!cfg.enabled) {
        return 0.0;
    }

    int32_t minHold = (std::max)(int32_t{ 1 }, cfg.holdMinMs);
    int32_t maxHold = (std::max)(int32_t{ 1 }, cfg.holdMaxMs);
    if (minHold > maxHold) {
        std::swap(minHold, maxHold);
    }
    if (minHold == maxHold) {
        return static_cast<double>(minHold);
    }

    const double minD = static_cast<double>(minHold);
    const double maxD = static_cast<double>(maxHold);
    const double mean = (minD + maxD) * 0.5;
    // Span ~4 standard deviations across [minHold, maxHold] for natural clustering.
    const double stddev = (std::max)(0.5, (maxD - minD) / 4.0);

    std::normal_distribution<double> dist(mean, stddev);
    std::lock_guard<std::mutex> lock(m_mutex);
    return std::clamp(dist(m_rng), minD, maxD);
}

std::pair<int32_t, int32_t> NaturalPacing::ApplyDrift(int32_t x, int32_t y, const NaturalPacingConfig& cfg) {
    if (!cfg.enabled || !cfg.driftEnabled) {
        return { x, y };
    }

    const int32_t radius = std::clamp(cfg.driftRadiusPx, 1, 3);
    const int32_t radiusSq = radius * radius;
    std::uniform_int_distribution<int32_t> dist(-radius, radius);

    int32_t dx = 0;
    int32_t dy = 0;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        do {
            dx = dist(m_rng);
            dy = dist(m_rng);
        } while (dx * dx + dy * dy > radiusSq);
    }

    const auto clampedAdd = [](int32_t base, int32_t delta) -> int32_t {
        const int64_t sum = static_cast<int64_t>(base) + static_cast<int64_t>(delta);
        return static_cast<int32_t>(std::clamp<int64_t>(
            sum,
            (std::numeric_limits<int32_t>::min)(),
            (std::numeric_limits<int32_t>::max)()));
    };

    return { clampedAdd(x, dx), clampedAdd(y, dy) };
}

} // namespace bp
