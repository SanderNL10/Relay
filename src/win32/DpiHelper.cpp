#include "win32/DpiHelper.h"

#include <algorithm>
#include <cmath>

namespace bp {

ScreenRect DpiHelper::GetVirtualScreenRect() {
    ScreenRect rect{};
    rect.left = static_cast<int32_t>(GetSystemMetrics(SM_XVIRTUALSCREEN));
    rect.top = static_cast<int32_t>(GetSystemMetrics(SM_YVIRTUALSCREEN));
    rect.width = static_cast<int32_t>(GetSystemMetrics(SM_CXVIRTUALSCREEN));
    rect.height = static_cast<int32_t>(GetSystemMetrics(SM_CYVIRTUALSCREEN));

    if (rect.width <= 0) {
        rect.left = 0;
        rect.width = std::max<int32_t>(1, static_cast<int32_t>(GetSystemMetrics(SM_CXSCREEN)));
    }
    if (rect.height <= 0) {
        rect.top = 0;
        rect.height = std::max<int32_t>(1, static_cast<int32_t>(GetSystemMetrics(SM_CYSCREEN)));
    }
    return rect;
}

std::pair<int32_t, int32_t> DpiHelper::PhysicalToSendInputAbs(int32_t physX, int32_t physY) {
    const ScreenRect rect = GetVirtualScreenRect();

    auto mapAxis = [](int32_t value, int32_t origin, int32_t span) -> int32_t {
        if (span <= 1) {
            return 0;
        }
        const int64_t rel = static_cast<int64_t>(value) - static_cast<int64_t>(origin);
        const int64_t clamped = std::clamp<int64_t>(rel, 0, static_cast<int64_t>(span) - 1);
        const double scaled = (static_cast<double>(clamped) * 65535.0) / static_cast<double>(span - 1);
        return static_cast<int32_t>(std::clamp<int64_t>(std::llround(scaled), 0, 65535));
    };

    return {
        mapAxis(physX, rect.left, rect.width),
        mapAxis(physY, rect.top, rect.height)
    };
}

std::pair<int32_t, int32_t> DpiHelper::GetCursorPhysicalPos() {
    POINT pt{};
    if (GetPhysicalCursorPos(&pt)) {
        return { static_cast<int32_t>(pt.x), static_cast<int32_t>(pt.y) };
    }
    if (GetCursorPos(&pt)) {
        return { static_cast<int32_t>(pt.x), static_cast<int32_t>(pt.y) };
    }
    return { 0, 0 };
}

uint32_t DpiHelper::GetDpiForWindowSafe(HWND hwnd) {
    if (hwnd != nullptr && IsWindow(hwnd)) {
        const UINT dpi = GetDpiForWindow(hwnd);
        if (dpi > 0) {
            return static_cast<uint32_t>(dpi);
        }
    }
    const UINT sysDpi = GetDpiForSystem();
    return sysDpi > 0 ? static_cast<uint32_t>(sysDpi) : 96u;
}

double DpiHelper::GetMonitorRefreshRateHz(HWND hwnd) {
    HMONITOR hMon = nullptr;
    if (hwnd != nullptr && IsWindow(hwnd)) {
        hMon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    } else {
        POINT pt{ 0, 0 };
        hMon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
    }

    MONITORINFOEXW mi{};
    mi.cbSize = sizeof(mi);
    if (hMon != nullptr && GetMonitorInfoW(hMon, &mi)) {
        DEVMODEW dm{};
        dm.dmSize = sizeof(dm);
        if (EnumDisplaySettingsW(mi.szDevice, ENUM_CURRENT_SETTINGS, &dm) && dm.dmDisplayFrequency >= 30) {
            return static_cast<double>(dm.dmDisplayFrequency);
        }
    }
    return 60.0;
}

} // namespace bp
