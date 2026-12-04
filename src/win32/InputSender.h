#pragma once

#include "core/Types.h"

#include <cstdint>
#include <optional>
#include <string>
#include <utility>

namespace bp {

class InputSender {
public:
    static void MoveMouseAbsolute(int32_t physX, int32_t physY);
    static void MouseDown(MouseButton btn, std::optional<std::pair<int32_t, int32_t>> pos = std::nullopt);
    static void MouseUp(MouseButton btn, std::optional<std::pair<int32_t, int32_t>> pos = std::nullopt);
    static void MouseClickBatch(MouseButton btn, int32_t count, std::optional<std::pair<int32_t, int32_t>> pos = std::nullopt);
    static void MouseScroll(int32_t delta, std::optional<std::pair<int32_t, int32_t>> pos = std::nullopt);
    static void KeyDown(uint32_t vkCode);
    static void KeyUp(uint32_t vkCode);
    static void KeyComboPress(uint32_t vkCode, uint32_t modifiers, double holdMs = 0.0);
    static void TypeUnicodeText(const std::wstring& text);

    static bool PostMouseClick(void* hwnd, MouseButton btn, int32_t screenX, int32_t screenY, bool useScreenPos);
    static int32_t PostMouseClickBatch(void* hwnd, MouseButton btn, int32_t count, int32_t screenX, int32_t screenY, bool useScreenPos);
    static bool PostMouseButton(void* hwnd, MouseButton btn, bool down, int32_t screenX, int32_t screenY, bool useScreenPos);
    static bool PostKeyEvent(void* hwnd, uint32_t vkCode, bool down);
    static bool PostKeyPress(void* hwnd, uint32_t vkCode);
    static bool SendAntiAfkPulse(void* targetHwnd, uint32_t vkCode, bool briefFocus = false);
};

} // namespace bp
