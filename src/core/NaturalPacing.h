#pragma once

#include "core/Types.h"

#include <cstdint>
#include <mutex>
#include <random>
#include <utility>

namespace bp {

class NaturalPacing {
public:
    NaturalPacing();

    double ApplyIntervalJitter(double baseMs, const NaturalPacingConfig& cfg);
    double SampleHoldDurationMs(const NaturalPacingConfig& cfg);
    std::pair<int32_t, int32_t> ApplyDrift(int32_t x, int32_t y, const NaturalPacingConfig& cfg);

private:
    std::mt19937_64 m_rng;
    std::mutex m_mutex;
};

} // namespace bp
