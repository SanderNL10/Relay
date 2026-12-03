#include "win32/InputSender.h"

#include "win32/DpiHelper.h"

#include <windows.h>

#include <chrono>
#include <thread>
#include <vector>

namespace bp {
namespace {

INPUT MakeAbsoluteMoveInput(int32_t physX, int32_t physY) {
    const auto [absX, absY] = DpiHelper::PhysicalToSendInputAbs(physX, physY);
    INPUT in{};
    in.type = INPUT_MOUSE;
    in.mi.dx = static_cast<LONG>(absX);
    in.mi.dy = static_cast<LONG>(absY);
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    in.mi.dwExtraInfo = static_cast<ULONG_PTR>(kInjectedExtraInfo);
    return in;
}

INPUT MakeMouseButtonInput(MouseButton btn, bool down) {
    INPUT in{};
    in.type = INPUT_MOUSE;
    in.mi.dwExtraInfo = static_cast<ULONG_PTR>(kInjectedExtraInfo);

    switch (btn) {
        case MouseButton::Left:
            in.mi.dwFlags = down ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP;
            break;
        case MouseButton::Right:
            in.mi.dwFlags = down ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP;
            break;
        case MouseButton::Middle:
            in.mi.dwFlags = down ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP;
            break;
        case MouseButton::X1:
            in.mi.dwFlags = down ? MOUSEEVENTF_XDOWN : MOUSEEVENTF_XUP;
            in.mi.mouseData = XBUTTON1;
            break;
        case MouseButton::X2:
            in.mi.dwFlags = down ? MOUSEEVENTF_XDOWN : MOUSEEVENTF_XUP;
            in.mi.mouseData = XBUTTON2;
            break;
    }
    return in;
}

bool IsExtendedVirtualKey(uint32_t vk) {
    switch (vk) {
        case VK_LEFT:
        case VK_UP:
        case VK_RIGHT:
        case VK_DOWN:
        case VK_INSERT:
        case VK_DELETE:
        case VK_HOME:
        case VK_END:
        case VK_PRIOR:
        case VK_NEXT:
        case VK_RCONTROL:
        case VK_RMENU:
        case VK_LWIN:
        case VK_RWIN:
        case VK_APPS:
        case VK_DIVIDE:
        case VK_NUMLOCK:
        case VK_SNAPSHOT:
        case VK_CANCEL:
            return true;
        default:
            return false;
    }
}

INPUT MakeKeyInput(uint32_t vkCode, bool down) {
    INPUT in{};
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = static_cast<WORD>(vkCode);
    in.ki.wScan = static_cast<WORD>(MapVirtualKeyW(static_cast<UINT>(vkCode), MAPVK_VK_TO_VSC));
    in.ki.dwFlags = down ? 0u : KEYEVENTF_KEYUP;
    if (IsExtendedVirtualKey(vkCode)) {
        in.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY;
    }
    in.ki.dwExtraInfo = static_cast<ULONG_PTR>(kInjectedExtraInfo);
    return in;
}

void SendMouseAction(MouseButton btn, bool down, std::optional<std::pair<int32_t, int32_t>> pos) {
    if (pos.has_value()) {
        INPUT inputs[2]{
            MakeAbsoluteMoveInput(pos->first, pos->second),
            MakeMouseButtonInput(btn, down)
        };
        SendInput(2, inputs, sizeof(INPUT));
    } else {
        INPUT input = MakeMouseButtonInput(btn, down);
        SendInput(1, &input, sizeof(INPUT));
    }
}

} // namespace

void InputSender::MoveMouseAbsolute(int32_t physX, int32_t physY) {
    INPUT input = MakeAbsoluteMoveInput(physX, physY);
    SendInput(1, &input, sizeof(INPUT));
}

void InputSender::MouseDown(MouseButton btn, std::optional<std::pair<int32_t, int32_t>> pos) {
    SendMouseAction(btn, true, pos);
}

void InputSender::MouseUp(MouseButton btn, std::optional<std::pair<int32_t, int32_t>> pos) {
    SendMouseAction(btn, false, pos);
}

void InputSender::MouseClickBatch(MouseButton btn, int32_t count, std::optional<std::pair<int32_t, int32_t>> pos) {
    if (count <= 0) return;
    // Cap per-syscall batch to 32 click pairs (64 inputs + optional move) so Win32 input queue never overflows.
    const int32_t clamped = count > 32 ? 32 : count;
    INPUT inputs[65]{};
    UINT idx = 0;
    if (pos.has_value()) {
        inputs[idx++] = MakeAbsoluteMoveInput(pos->first, pos->second);
    }
    const INPUT downIn = MakeMouseButtonInput(btn, true);
    const INPUT upIn = MakeMouseButtonInput(btn, false);
    for (int32_t i = 0; i < clamped; ++i) {
        inputs[idx++] = downIn;
        inputs[idx++] = upIn;
    }
    SendInput(idx, inputs, sizeof(INPUT));
}

void InputSender::MouseScroll(int32_t delta, std::optional<std::pair<int32_t, int32_t>> pos) {
    INPUT scroll{};
    scroll.type = INPUT_MOUSE;
    scroll.mi.dwFlags = MOUSEEVENTF_WHEEL;
    scroll.mi.mouseData = static_cast<DWORD>(delta);
    scroll.mi.dwExtraInfo = static_cast<ULONG_PTR>(kInjectedExtraInfo);

    if (pos.has_value()) {
        INPUT inputs[2]{
            MakeAbsoluteMoveInput(pos->first, pos->second),
            scroll
        };
        SendInput(2, inputs, sizeof(INPUT));
    } else {
        SendInput(1, &scroll, sizeof(INPUT));
    }
}

void InputSender::KeyDown(uint32_t vkCode) {
    if (vkCode == 0) {
        return;
    }
    INPUT input = MakeKeyInput(vkCode, true);
    SendInput(1, &input, sizeof(INPUT));
}

void InputSender::KeyUp(uint32_t vkCode) {
    if (vkCode == 0) {
        return;
    }
    INPUT input = MakeKeyInput(vkCode, false);
    SendInput(1, &input, sizeof(INPUT));
}

void InputSender::KeyComboPress(uint32_t vkCode, uint32_t modifiers, double holdMs) {
    std::vector<uint32_t> activeMods;
    activeMods.reserve(4);

    if ((modifiers & 1u) != 0 && vkCode != VK_CONTROL && vkCode != VK_LCONTROL && vkCode != VK_RCONTROL) {
        activeMods.push_back(VK_CONTROL);
    }
    if ((modifiers & 2u) != 0 && vkCode != VK_MENU && vkCode != VK_LMENU && vkCode != VK_RMENU) {
        activeMods.push_back(VK_MENU);
    }
    if ((modifiers & 4u) != 0 && vkCode != VK_SHIFT && vkCode != VK_LSHIFT && vkCode != VK_RSHIFT) {
        activeMods.push_back(VK_SHIFT);
    }
    if ((modifiers & 8u) != 0 && vkCode != VK_LWIN && vkCode != VK_RWIN) {
        activeMods.push_back(VK_LWIN);
    }

    for (uint32_t modVk : activeMods) {
        KeyDown(modVk);
    }

    if (vkCode != 0) {
        KeyDown(vkCode);
    }

    if (holdMs > 0.0) {
        std::this_thread::sleep_for(std::chrono::duration<double, std::milli>(holdMs));
    }

    if (vkCode != 0) {
        KeyUp(vkCode);
    }

    for (auto it = activeMods.rbegin(); it != activeMods.rend(); ++it) {
        KeyUp(*it);
    }
}

void InputSender::TypeUnicodeText(const std::wstring& text) {
    if (text.empty()) {
        return;
    }

    std::vector<INPUT> inputs;
    inputs.reserve(text.size() * 2);

    for (wchar_t ch : text) {
        INPUT down{};
        down.type = INPUT_KEYBOARD;
        down.ki.wVk = 0;
        down.ki.wScan = static_cast<WORD>(ch);
        down.ki.dwFlags = KEYEVENTF_UNICODE;
        down.ki.dwExtraInfo = static_cast<ULONG_PTR>(kInjectedExtraInfo);
        inputs.push_back(down);

        INPUT up = down;
        up.ki.dwFlags = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;
        inputs.push_back(up);
    }

    SendInput(static_cast<UINT>(inputs.size()), inputs.data(), sizeof(INPUT));
}

bool InputSender::PostMouseClick(void* rawHwnd, MouseButton btn, int32_t screenX, int32_t screenY, bool useScreenPos) {
    HWND hwnd = static_cast<HWND>(rawHwnd);
    if (!hwnd || !IsWindow(hwnd)) return false;

    POINT pt{};
    if (useScreenPos) {
        pt.x = screenX;
        pt.y = screenY;
        ScreenToClient(hwnd, &pt);
    } else {
        RECT rc{};
        GetClientRect(hwnd, &rc);
        pt.x = (rc.right - rc.left) / 2;
        pt.y = (rc.bottom - rc.top) / 2;
    }

    const LPARAM lp = MAKELPARAM(static_cast<WORD>(pt.x), static_cast<WORD>(pt.y));
    UINT downMsg = WM_LBUTTONDOWN;
    UINT upMsg = WM_LBUTTONUP;
    WPARAM wDown = MK_LBUTTON;
    switch (btn) {
        case MouseButton::Right:  downMsg = WM_RBUTTONDOWN; upMsg = WM_RBUTTONUP; wDown = MK_RBUTTON; break;
        case MouseButton::Middle: downMsg = WM_MBUTTONDOWN; upMsg = WM_MBUTTONUP; wDown = MK_MBUTTON; break;
        case MouseButton::X1:     downMsg = WM_XBUTTONDOWN; upMsg = WM_XBUTTONUP; wDown = MAKEWPARAM(MK_XBUTTON1, XBUTTON1); break;
        case MouseButton::X2:     downMsg = WM_XBUTTONDOWN; upMsg = WM_XBUTTONUP; wDown = MAKEWPARAM(MK_XBUTTON2, XBUTTON2); break;
        default: break;
    }
    PostMessageW(hwnd, downMsg, wDown, lp);
    PostMessageW(hwnd, upMsg, 0, lp);
    return true;
}

bool InputSender::PostKeyPress(void* rawHwnd, uint32_t vkCode) {
    HWND hwnd = static_cast<HWND>(rawHwnd);
    if (!hwnd || !IsWindow(hwnd) || vkCode == 0) return false;
    const UINT scan = MapVirtualKeyW(vkCode, MAPVK_VK_TO_VSC);
    const LPARAM lDown = 1 | (static_cast<LPARAM>(scan) << 16);
    const LPARAM lUp = 1 | (static_cast<LPARAM>(scan) << 16) | (1LL << 30) | (1LL << 31);
    PostMessageW(hwnd, WM_KEYDOWN, static_cast<WPARAM>(vkCode), lDown);
    PostMessageW(hwnd, WM_KEYUP, static_cast<WPARAM>(vkCode), lUp);
    return true;
}

bool InputSender::SendAntiAfkPulse(void* rawTarget, uint32_t vkCode, bool briefFocus) {
    HWND target = static_cast<HWND>(rawTarget);
    if (!target || !IsWindow(target)) return false;

    if (!briefFocus) {
        return PostKeyPress(target, vkCode);
    }

    HWND prev = GetForegroundWindow();
    const bool alreadyFocused = (prev == target);
    if (!alreadyFocused) {
        if (IsIconic(target)) {
            ShowWindow(target, SW_RESTORE);
        }
        SetForegroundWindow(target);
        Sleep(45);
    }

    KeyDown(vkCode);
    Sleep(45);
    KeyUp(vkCode);

    if (!alreadyFocused && prev && IsWindow(prev)) {
        Sleep(30);
        SetForegroundWindow(prev);
    }
    return true;
}

} // namespace bp
