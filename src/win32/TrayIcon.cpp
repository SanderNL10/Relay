#include "win32/TrayIcon.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace bp {
namespace {

constexpr wchar_t kTrayWindowClass[] = L"BluePulseTrayMessageWindow";
constexpr UINT kTrayCallbackMsg = WM_APP + 101;
constexpr UINT kTrayIconId = 1;

constexpr UINT kCmdShowHide = 1001;
constexpr UINT kCmdToggleClicker = 1002;
constexpr UINT kCmdToggleMiniHud = 1003;
constexpr UINT kCmdExit = 1004;

void CopyTooltipTruncated(wchar_t* dst, size_t dstCount, const std::wstring& src) {
    if (dstCount == 0) {
        return;
    }
    const size_t maxChars = dstCount - 1;
    const size_t len = std::min(src.size(), maxChars);
    if (len > 0) {
        std::wmemcpy(dst, src.data(), len);
    }
    dst[len] = L'\0';
}

} // namespace

TrayIcon::TrayIcon() = default;

TrayIcon::~TrayIcon() {
    Destroy();
}

HICON TrayIcon::CreateCircleIcon(bool running) {
    constexpr int size = 32;

    BITMAPV5HEADER bi{};
    bi.bV5Size = sizeof(BITMAPV5HEADER);
    bi.bV5Width = size;
    bi.bV5Height = -size; // Top-down DIB
    bi.bV5Planes = 1;
    bi.bV5BitCount = 32;
    bi.bV5Compression = BI_BITFIELDS;
    bi.bV5RedMask = 0x00FF0000;
    bi.bV5GreenMask = 0x0000FF00;
    bi.bV5BlueMask = 0x000000FF;
    bi.bV5AlphaMask = 0xFF000000;

    void* bits = nullptr;
    HDC screenDc = GetDC(nullptr);
    HBITMAP colorBmp = CreateDIBSection(
        screenDc,
        reinterpret_cast<BITMAPINFO*>(&bi),
        DIB_RGB_COLORS,
        &bits,
        nullptr,
        0);
    ReleaseDC(nullptr, screenDc);

    if (colorBmp == nullptr || bits == nullptr) {
        if (colorBmp != nullptr) {
            DeleteObject(colorBmp);
        }
        return nullptr;
    }

    auto* pixels = static_cast<uint32_t*>(bits);
    const double center = (static_cast<double>(size) - 1.0) * 0.5;
    const double outerR = 13.5;
    const double innerRingR = 10.5;
    const double coreR = running ? 5.2 : 3.8;

    for (int y = 0; y < size; ++y) {
        for (int x = 0; x < size; ++x) {
            const double dx = static_cast<double>(x) - center;
            const double dy = static_cast<double>(y) - center;
            const double dist = std::sqrt(dx * dx + dy * dy);

            double alpha = std::clamp(outerR + 0.75 - dist, 0.0, 1.0);
            if (alpha <= 0.0) {
                pixels[y * size + x] = 0;
                continue;
            }

            uint8_t r = running ? 30 : 28;
            uint8_t g = running ? 175 : 122;
            uint8_t b = 255;

            if (dist < coreR) {
                r = running ? 190 : 140;
                g = running ? 245 : 215;
                b = 255;
            } else if (dist > innerRingR) {
                r = running ? 64 : 20;
                g = running ? 210 : 95;
                b = running ? 255 : 225;
            }

            const auto aByte = static_cast<uint8_t>(std::lround(alpha * 255.0));
            const auto rPremul = static_cast<uint8_t>((static_cast<uint32_t>(r) * aByte) / 255u);
            const auto gPremul = static_cast<uint8_t>((static_cast<uint32_t>(g) * aByte) / 255u);
            const auto bPremul = static_cast<uint8_t>((static_cast<uint32_t>(b) * aByte) / 255u);

            pixels[y * size + x] =
                (static_cast<uint32_t>(aByte) << 24) |
                (static_cast<uint32_t>(rPremul) << 16) |
                (static_cast<uint32_t>(gPremul) << 8) |
                static_cast<uint32_t>(bPremul);
        }
    }

    HBITMAP maskBmp = CreateBitmap(size, size, 1, 1, nullptr);
    if (maskBmp == nullptr) {
        DeleteObject(colorBmp);
        return nullptr;
    }

    ICONINFO ii{};
    ii.fIcon = TRUE;
    ii.hbmMask = maskBmp;
    ii.hbmColor = colorBmp;

    HICON icon = CreateIconIndirect(&ii);
    DeleteObject(maskBmp);
    DeleteObject(colorBmp);
    return icon;
}

bool TrayIcon::Create(const std::wstring& tooltip, Callbacks cb) {
    Destroy();

    const HINSTANCE hInst = GetModuleHandleW(nullptr);
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &TrayIcon::WndProc;
    wc.hInstance = hInst;
    wc.lpszClassName = kTrayWindowClass;
    RegisterClassExW(&wc);

    HWND hwnd = CreateWindowExW(
        0,
        kTrayWindowClass,
        L"BluePulseTrayHost",
        WS_OVERLAPPED,
        0, 0, 0, 0,
        nullptr,
        nullptr,
        hInst,
        this);

    if (hwnd == nullptr) {
        return false;
    }

    HICON idleIcon = static_cast<HICON>(LoadImageW(
        hInst,
        MAKEINTRESOURCEW(1),
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        LR_DEFAULTCOLOR));
    bool ownsIdle = (idleIcon != nullptr);
    if (idleIcon == nullptr) {
        idleIcon = CreateCircleIcon(false);
        ownsIdle = (idleIcon != nullptr);
    }
    if (idleIcon == nullptr) {
        idleIcon = LoadIconW(nullptr, IDI_APPLICATION);
    }

    HICON runIcon = CreateCircleIcon(true);
    bool ownsRun = (runIcon != nullptr);
    if (runIcon == nullptr) {
        runIcon = idleIcon;
    }

    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_hwnd = hwnd;
        m_callbacks = std::move(cb);
        m_tooltip = tooltip.empty() ? L"Relay" : tooltip;
        m_idleIcon = idleIcon;
        m_runningIcon = runIcon;
        m_ownsIdleIcon = ownsIdle;
        m_ownsRunningIcon = ownsRun;
        m_isRunning = false;
        m_miniHudVisible = false;
        m_taskbarCreatedMsg = RegisterWindowMessageW(L"TaskbarCreated");
        m_created = true;
        UpdateNotifyIconLocked(NIM_ADD);
    }

    return true;
}

void TrayIcon::Destroy() {
    HWND hwndToDestroy = nullptr;
    HICON idleToDestroy = nullptr;
    HICON runToDestroy = nullptr;

    {
        std::lock_guard<std::mutex> lock(m_mutex);
        if (m_created && m_hwnd != nullptr) {
            NOTIFYICONDATAW nid{};
            nid.cbSize = sizeof(nid);
            nid.hWnd = m_hwnd;
            nid.uID = kTrayIconId;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }

        hwndToDestroy = m_hwnd;
        m_hwnd = nullptr;
        m_created = false;
        m_callbacks = {};

        if (m_ownsIdleIcon) {
            idleToDestroy = m_idleIcon;
        }
        if (m_ownsRunningIcon && m_runningIcon != m_idleIcon) {
            runToDestroy = m_runningIcon;
        }
        m_idleIcon = nullptr;
        m_runningIcon = nullptr;
        m_ownsIdleIcon = false;
        m_ownsRunningIcon = false;
    }

    if (hwndToDestroy != nullptr && IsWindow(hwndToDestroy)) {
        DestroyWindow(hwndToDestroy);
    }
    if (idleToDestroy != nullptr) {
        DestroyIcon(idleToDestroy);
    }
    if (runToDestroy != nullptr) {
        DestroyIcon(runToDestroy);
    }
}

void TrayIcon::SetTooltip(const std::wstring& tooltip) {
    std::lock_guard<std::mutex> lock(m_mutex);
    m_tooltip = tooltip;
    if (m_created && m_hwnd != nullptr) {
        UpdateNotifyIconLocked(NIM_MODIFY);
    }
}

void TrayIcon::SetState(bool isRunning, bool miniHudVisible) {
    std::lock_guard<std::mutex> lock(m_mutex);
    const bool iconChanged = (m_isRunning != isRunning);
    m_isRunning = isRunning;
    m_miniHudVisible = miniHudVisible;
    if (iconChanged && m_created && m_hwnd != nullptr) {
        UpdateNotifyIconLocked(NIM_MODIFY);
    }
}

void TrayIcon::UpdateNotifyIconLocked(DWORD action) {
    NOTIFYICONDATAW nid{};
    nid.cbSize = sizeof(nid);
    nid.hWnd = m_hwnd;
    nid.uID = kTrayIconId;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = kTrayCallbackMsg;
    nid.hIcon = m_isRunning ? m_runningIcon : m_idleIcon;
    CopyTooltipTruncated(nid.szTip, std::size(nid.szTip), m_tooltip);
    Shell_NotifyIconW(action, &nid);
}

void TrayIcon::ShowContextMenu() {
    HWND hwnd = nullptr;
    bool isRunning = false;
    bool miniHud = false;
    Callbacks cbs{};
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        hwnd = m_hwnd;
        isRunning = m_isRunning;
        miniHud = m_miniHudVisible;
        cbs = m_callbacks;
    }

    if (hwnd == nullptr) {
        return;
    }

    HMENU menu = CreatePopupMenu();
    if (menu == nullptr) {
        return;
    }

    AppendMenuW(menu, MF_STRING, kCmdShowHide, L"Show / Hide Relay");
    AppendMenuW(menu, MF_STRING, kCmdToggleClicker, isRunning ? L"Stop Clicking" : L"Start Clicking");
    AppendMenuW(
        menu,
        MF_STRING | (miniHud ? MF_CHECKED : MF_UNCHECKED),
        kCmdToggleMiniHud,
        L"Floating bar");
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING, kCmdExit, L"Exit");

    POINT pt{};
    GetCursorPos(&pt);

    SetForegroundWindow(hwnd);
    const UINT cmd = static_cast<UINT>(TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        nullptr));
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);

    switch (cmd) {
        case kCmdShowHide:
            if (cbs.onShowHide) {
                cbs.onShowHide();
            }
            break;
        case kCmdToggleClicker:
            if (cbs.onToggleClicker) {
                cbs.onToggleClicker();
            }
            break;
        case kCmdToggleMiniHud:
            if (cbs.onToggleMiniHud) {
                cbs.onToggleMiniHud();
            }
            break;
        case kCmdExit:
            if (cbs.onExit) {
                cbs.onExit();
            }
            break;
        default:
            break;
    }
}

LRESULT CALLBACK TrayIcon::WndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    if (msg == WM_NCCREATE) {
        const auto* cs = reinterpret_cast<const CREATESTRUCTW*>(lParam);
        if (cs != nullptr) {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    auto* self = reinterpret_cast<TrayIcon*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (self != nullptr) {
        return self->HandleMessage(hwnd, msg, wParam, lParam);
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

LRESULT TrayIcon::HandleMessage(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    UINT taskbarMsg = 0;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        taskbarMsg = m_taskbarCreatedMsg;
    }

    if (taskbarMsg != 0 && msg == taskbarMsg) {
        std::lock_guard<std::mutex> lock(m_mutex);
        if (m_created && m_hwnd == hwnd) {
            UpdateNotifyIconLocked(NIM_ADD);
        }
        return 0;
    }

    if (msg == kTrayCallbackMsg) {
        const UINT event = LOWORD(lParam);
        if (event == WM_LBUTTONUP) {
            std::function<void()> cb;
            {
                std::lock_guard<std::mutex> lock(m_mutex);
                cb = m_callbacks.onShowHide;
            }
            if (cb) {
                cb();
            }
            return 0;
        }
        if (event == WM_RBUTTONUP || event == WM_CONTEXTMENU) {
            ShowContextMenu();
            return 0;
        }
    }

    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

} // namespace bp
