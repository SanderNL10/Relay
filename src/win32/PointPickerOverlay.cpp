#include "win32/PointPickerOverlay.h"

#include "win32/DpiHelper.h"

#include <windows.h>
#include <dwmapi.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cwctype>
#include <string>
#include <thread>

namespace bp {
namespace {

constexpr wchar_t kPickerClassName[] = L"BluePulsePointPickerOverlay";
std::atomic<bool> s_pickerActive{ false };

struct ActiveGuard {
    ~ActiveGuard() {
        s_pickerActive.store(false, std::memory_order_release);
    }
};

struct WindowAtPointSearch {
    HWND excludeHwnd = nullptr;
    POINT physPt{};
    std::wstring title;
};

bool IsCloakedWindow(HWND hwnd) {
    DWORD cloaked = 0;
    const HRESULT hr = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked));
    return SUCCEEDED(hr) && cloaked != 0;
}

std::wstring ReadTitleSafe(HWND hwnd) {
    const int len = GetWindowTextLengthW(hwnd);
    if (len <= 0) {
        return {};
    }
    std::wstring buf(static_cast<size_t>(len) + 1, L'\0');
    const int copied = GetWindowTextW(hwnd, buf.data(), len + 1);
    if (copied <= 0) {
        return {};
    }
    buf.resize(static_cast<size_t>(copied));
    return buf;
}

BOOL CALLBACK FindTopWindowAtPointProc(HWND hwnd, LPARAM lParam) {
    auto* search = reinterpret_cast<WindowAtPointSearch*>(lParam);
    if (search == nullptr) {
        return FALSE;
    }
    if (hwnd == search->excludeHwnd || !IsWindowVisible(hwnd) || IsIconic(hwnd)) {
        return TRUE;
    }
    const LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if ((exStyle & WS_EX_TOOLWINDOW) != 0) {
        return TRUE;
    }
    if (IsCloakedWindow(hwnd)) {
        return TRUE;
    }

    RECT rc{};
    if (FAILED(DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &rc, sizeof(rc)))) {
        if (!GetWindowRect(hwnd, &rc)) {
            return TRUE;
        }
    }
    if (!PtInRect(&rc, search->physPt)) {
        return TRUE;
    }

    std::wstring title = ReadTitleSafe(hwnd);
    const bool blank = std::all_of(title.begin(), title.end(), [](wchar_t ch) {
        return std::iswspace(ch) != 0;
    });
    if (title.empty() || blank) {
        return TRUE;
    }

    search->title = std::move(title);
    return FALSE; // Stop at topmost matching window
}

std::wstring FindHoveredWindowTitle(HWND overlayHwnd, int32_t physX, int32_t physY) {
    WindowAtPointSearch search{};
    search.excludeHwnd = overlayHwnd;
    search.physPt = POINT{ static_cast<LONG>(physX), static_cast<LONG>(physY) };
    EnumWindows(&FindTopWindowAtPointProc, reinterpret_cast<LPARAM>(&search));
    return search.title;
}

struct PickerState {
    HWND hwnd = nullptr;
    std::optional<std::pair<int32_t, int32_t>> result;
    bool finished = false;

    int32_t physX = 0;
    int32_t physY = 0;
    int32_t clientX = 0;
    int32_t clientY = 0;
    std::wstring hoveredTitle;
    int32_t lastLookupX = 0;
    int32_t lastLookupY = 0;
    std::chrono::steady_clock::time_point lastLookupTime{};

    HDC memDc = nullptr;
    HBITMAP memBmp = nullptr;
    HBITMAP oldBmp = nullptr;
    int32_t bufWidth = 0;
    int32_t bufHeight = 0;

    HBRUSH bgBrush = nullptr;
    HBRUSH cardBrush = nullptr;
    HPEN linePen = nullptr;
    HPEN reticlePen = nullptr;
    HPEN cardBorderPen = nullptr;
    HFONT titleFont = nullptr;
    HFONT subFont = nullptr;

    void InitGdi(HWND wnd) {
        bgBrush = CreateSolidBrush(RGB(8, 22, 46));
        cardBrush = CreateSolidBrush(RGB(14, 36, 70));
        linePen = CreatePen(PS_SOLID, 1, RGB(70, 175, 240));
        reticlePen = CreatePen(PS_SOLID, 2, RGB(135, 225, 255));
        cardBorderPen = CreatePen(PS_SOLID, 1, RGB(96, 200, 255));

        const uint32_t dpi = DpiHelper::GetDpiForWindowSafe(wnd);
        const int titleHeight = -MulDiv(11, static_cast<int>(dpi), 72);
        const int subHeight = -MulDiv(9, static_cast<int>(dpi), 72);

        titleFont = CreateFontW(
            titleHeight, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE,
            DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
            DEFAULT_PITCH | FF_SWISS, L"Segoe UI");
        subFont = CreateFontW(
            subHeight, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
            DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
            DEFAULT_PITCH | FF_SWISS, L"Segoe UI");
    }

    void EnsureBackBuffer(HDC hdc, int32_t w, int32_t h) {
        if (w <= 0 || h <= 0) {
            return;
        }
        if (memDc != nullptr && bufWidth == w && bufHeight == h) {
            return;
        }
        ReleaseBackBuffer();
        memDc = CreateCompatibleDC(hdc);
        memBmp = CreateCompatibleBitmap(hdc, w, h);
        if (memDc != nullptr && memBmp != nullptr) {
            oldBmp = static_cast<HBITMAP>(SelectObject(memDc, memBmp));
            bufWidth = w;
            bufHeight = h;
        }
    }

    void ReleaseBackBuffer() {
        if (memDc != nullptr) {
            if (oldBmp != nullptr) {
                SelectObject(memDc, oldBmp);
                oldBmp = nullptr;
            }
            DeleteDC(memDc);
            memDc = nullptr;
        }
        if (memBmp != nullptr) {
            DeleteObject(memBmp);
            memBmp = nullptr;
        }
        bufWidth = 0;
        bufHeight = 0;
    }

    void CleanupGdi() {
        ReleaseBackBuffer();
        if (bgBrush != nullptr) { DeleteObject(bgBrush); bgBrush = nullptr; }
        if (cardBrush != nullptr) { DeleteObject(cardBrush); cardBrush = nullptr; }
        if (linePen != nullptr) { DeleteObject(linePen); linePen = nullptr; }
        if (reticlePen != nullptr) { DeleteObject(reticlePen); reticlePen = nullptr; }
        if (cardBorderPen != nullptr) { DeleteObject(cardBorderPen); cardBorderPen = nullptr; }
        if (titleFont != nullptr) { DeleteObject(titleFont); titleFont = nullptr; }
        if (subFont != nullptr) { DeleteObject(subFont); subFont = nullptr; }
    }

    void UpdateCursorInfo(bool forceLookup) {
        const auto [px, py] = DpiHelper::GetCursorPhysicalPos();
        physX = px;
        physY = py;

        POINT pt{};
        if (GetCursorPos(&pt) && hwnd != nullptr) {
            ScreenToClient(hwnd, &pt);
            clientX = static_cast<int32_t>(pt.x);
            clientY = static_cast<int32_t>(pt.y);
        }

        const auto now = std::chrono::steady_clock::now();
        const int32_t moved = std::abs(px - lastLookupX) + std::abs(py - lastLookupY);
        const auto elapsedMs = std::chrono::duration_cast<std::chrono::milliseconds>(now - lastLookupTime).count();
        if (forceLookup || (moved >= 4 && elapsedMs >= 35) || elapsedMs >= 120) {
            hoveredTitle = FindHoveredWindowTitle(hwnd, px, py);
            lastLookupX = px;
            lastLookupY = py;
            lastLookupTime = now;
        }
    }

    void Paint(HDC hdc, int32_t w, int32_t h) {
        EnsureBackBuffer(hdc, w, h);
        HDC dc = (memDc != nullptr) ? memDc : hdc;

        const RECT fullRect{ 0, 0, w, h };
        FillRect(dc, &fullRect, bgBrush);

        HGDIOBJ oldPen = SelectObject(dc, linePen);
        MoveToEx(dc, 0, clientY, nullptr);
        LineTo(dc, w, clientY);
        MoveToEx(dc, clientX, 0, nullptr);
        LineTo(dc, clientX, h);

        SelectObject(dc, reticlePen);
        HGDIOBJ oldBrush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        constexpr int r = 10;
        Ellipse(dc, clientX - r, clientY - r, clientX + r + 1, clientY + r + 1);
        MoveToEx(dc, clientX - 18, clientY, nullptr);
        LineTo(dc, clientX - 4, clientY);
        MoveToEx(dc, clientX + 5, clientY, nullptr);
        LineTo(dc, clientX + 19, clientY);
        MoveToEx(dc, clientX, clientY - 18, nullptr);
        LineTo(dc, clientX, clientY - 4);
        MoveToEx(dc, clientX, clientY + 5, nullptr);
        LineTo(dc, clientX, clientY + 19);

        const int cardW = 310;
        const int cardH = 74;
        const int margin = 20;

        int cardX = clientX + margin;
        int cardY = clientY + margin;
        if (cardX + cardW > w - 8) {
            cardX = clientX - cardW - margin;
        }
        if (cardY + cardH > h - 8) {
            cardY = clientY - cardH - margin;
        }
        cardX = std::clamp(cardX, 8, std::max(8, w - cardW - 8));
        cardY = std::clamp(cardY, 8, std::max(8, h - cardH - 8));

        SelectObject(dc, cardBrush);
        SelectObject(dc, cardBorderPen);
        RoundRect(dc, cardX, cardY, cardX + cardW, cardY + cardH, 10, 10);

        SetBkMode(dc, TRANSPARENT);

        HGDIOBJ oldFont = SelectObject(dc, titleFont);
        SetTextColor(dc, RGB(150, 230, 255));
        const std::wstring coordText = L"X: " + std::to_wstring(physX) + L"   Y: " + std::to_wstring(physY);
        RECT coordRc{ cardX + 12, cardY + 8, cardX + cardW - 12, cardY + 30 };
        DrawTextW(dc, coordText.c_str(), -1, &coordRc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

        SelectObject(dc, subFont);
        SetTextColor(dc, RGB(230, 245, 255));
        const std::wstring winLabel = hoveredTitle.empty() ? L"Desktop / Background" : hoveredTitle;
        RECT titleRc{ cardX + 12, cardY + 30, cardX + cardW - 12, cardY + 50 };
        DrawTextW(dc, winLabel.c_str(), -1, &titleRc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

        SetTextColor(dc, RGB(145, 185, 220));
        RECT hintRc{ cardX + 12, cardY + 50, cardX + cardW - 12, cardY + 68 };
        DrawTextW(dc, L"Left-click to pick  |  Right-click or Esc to cancel", -1, &hintRc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

        SelectObject(dc, oldFont);
        SelectObject(dc, oldBrush);
        SelectObject(dc, oldPen);

        if (memDc != nullptr) {
            BitBlt(hdc, 0, 0, w, h, memDc, 0, 0, SRCCOPY);
        }
    }
};

LRESULT CALLBACK PickerWndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    if (msg == WM_NCCREATE) {
        const auto* cs = reinterpret_cast<const CREATESTRUCTW*>(lParam);
        if (cs != nullptr) {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    auto* state = reinterpret_cast<PickerState*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (state == nullptr) {
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    switch (msg) {
        case WM_CREATE:
            state->hwnd = hwnd;
            state->InitGdi(hwnd);
            state->UpdateCursorInfo(true);
            return 0;

        case WM_ERASEBKGND:
            return 1;

        case WM_MOUSEMOVE:
            state->UpdateCursorInfo(false);
            InvalidateRect(hwnd, nullptr, FALSE);
            return 0;

        case WM_LBUTTONDOWN:
            if (!state->finished) {
                state->result = DpiHelper::GetCursorPhysicalPos();
                state->finished = true;
                ReleaseCapture();
                DestroyWindow(hwnd);
            }
            return 0;

        case WM_RBUTTONDOWN:
            if (!state->finished) {
                state->result = std::nullopt;
                state->finished = true;
                ReleaseCapture();
                DestroyWindow(hwnd);
            }
            return 0;

        case WM_KEYDOWN:
            if (wParam == VK_ESCAPE && !state->finished) {
                state->result = std::nullopt;
                state->finished = true;
                ReleaseCapture();
                DestroyWindow(hwnd);
                return 0;
            }
            break;

        case WM_PAINT: {
            PAINTSTRUCT ps{};
            HDC hdc = BeginPaint(hwnd, &ps);
            RECT rc{};
            GetClientRect(hwnd, &rc);
            state->Paint(hdc, static_cast<int32_t>(rc.right - rc.left), static_cast<int32_t>(rc.bottom - rc.top));
            EndPaint(hwnd, &ps);
            return 0;
        }

        case WM_DESTROY:
            state->CleanupGdi();
            PostQuitMessage(0);
            return 0;

        default:
            break;
    }

    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

} // namespace

void PointPickerOverlay::PickPointAsync(
    std::function<void(std::optional<std::pair<int32_t, int32_t>>)> onDone) {
    bool expected = false;
    if (!s_pickerActive.compare_exchange_strong(expected, true, std::memory_order_acq_rel)) {
        if (onDone) {
            onDone(std::nullopt);
        }
        return;
    }

    std::thread([cb = std::move(onDone)]() mutable {
        ActiveGuard guard;

        const HINSTANCE hInst = GetModuleHandleW(nullptr);
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.style = CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = &PickerWndProc;
        wc.hInstance = hInst;
        wc.hCursor = LoadCursorW(nullptr, IDC_CROSS);
        wc.lpszClassName = kPickerClassName;
        RegisterClassExW(&wc);

        const ScreenRect vRect = DpiHelper::GetVirtualScreenRect();
        PickerState state{};

        HWND hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            kPickerClassName,
            L"BluePulse Point Picker",
            WS_POPUP | WS_VISIBLE,
            vRect.left,
            vRect.top,
            vRect.width,
            vRect.height,
            nullptr,
            nullptr,
            hInst,
            &state);

        if (hwnd == nullptr) {
            if (cb) {
                cb(std::nullopt);
            }
            return;
        }

        SetLayeredWindowAttributes(hwnd, 0, 160, LWA_ALPHA);
        SetWindowPos(hwnd, HWND_TOPMOST, vRect.left, vRect.top, vRect.width, vRect.height, SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetCapture(hwnd);

        MSG msg{};
        while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if (cb) {
            cb(state.result);
        }
    }).detach();
}

} // namespace bp
