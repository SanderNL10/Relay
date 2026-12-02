#pragma once

#include <cstdint>
#include <functional>
#include <optional>
#include <utility>

namespace bp {

class PointPickerOverlay {
public:
    static void PickPointAsync(
        std::function<void(std::optional<std::pair<int32_t, int32_t>>)> onDone);
};

} // namespace bp
