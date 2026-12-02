#pragma once

#include <windows.h>

#include <cstdint>
#include <utility>

namespace bp {

struct ScreenRect {
    int32_t left = 0;
    int32_t top = 0;
    int32_t width = 0;
    int32_t height = 0;
};

class DpiHelper {
public:
    static ScreenRect GetVirtualScreenRect();
    static std::pair<int32_t, int32_t> PhysicalToSendInputAbs(int32_t physX, int32_t physY);
    static std::pair<int32_t, int32_t> GetCursorPhysicalPos();
    static uint32_t GetDpiForWindowSafe(HWND hwnd);
    static double GetMonitorRefreshRateHz(HWND hwnd = nullptr);
};

} // namespace bp
