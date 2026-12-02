#pragma once

#include "core/Types.h"

#include <windows.h>

#include <cstdint>
#include <string>
#include <vector>

namespace bp {

class WindowManager {
public:
    static std::vector<WindowInfo> EnumerateVisibleWindows(HWND excludeHwnd = nullptr);
    static bool IsProcessElevated(uint32_t pid);
    static bool IsCurrentProcessElevated();
    static bool IsTargetWindowFocusedAndActive(
        const SafetyConfig& safety,
        HWND* outMatchedHwnd = nullptr,
        bool* outElevatedWarning = nullptr);
    static std::wstring GetWindowTitleAtPoint(int32_t physX, int32_t physY);
};

} // namespace bp
