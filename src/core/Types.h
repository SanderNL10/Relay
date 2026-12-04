#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace bp {

// Unique tag placed in SendInput dwExtraInfo so our own hooks ignore synthetic events.
inline constexpr uintptr_t kInjectedExtraInfo = 0x42504143ULL; // "BPAC"

enum class EngineState : int {
    Idle = 0,
    Countdown = 1,
    Clicking = 2,
    PausedFocus = 3,
    Recording = 4,
    PlayingMacro = 5
};

enum class MouseButton : int {
    Left = 0,
    Right = 1,
    Middle = 2,
    X1 = 3,
    X2 = 4
};

enum class ClickAction : int {
    Single = 0,
    Double = 1,
    Triple = 2,
    PressAndHold = 3
};

enum class TriggerMode : int {
    Toggle = 0,
    HoldToClick = 1,
    Burst = 2
};

enum class TargetMode : int {
    FollowCursor = 0,
    FixedPoint = 1,
    MultiPoint = 2
};

enum class RepeatMode : int {
    UntilStopped = 0,
    Count = 1,
    Duration = 2
};

struct ClickPoint {
    int32_t x = 0;
    int32_t y = 0;
    MouseButton button = MouseButton::Left;
    int32_t clickCount = 1;
    int32_t delayAfterMs = 100;
    std::wstring label;
};

struct NaturalPacingConfig {
    bool enabled = false;
    double jitterPercent = 12.0;   // Gaussian sigma as % of interval
    int32_t holdMinMs = 28;        // Press-to-release minimum hold duration
    int32_t holdMaxMs = 68;        // Press-to-release maximum hold duration
    bool driftEnabled = false;
    int32_t driftRadiusPx = 2;     // 1-3 px coordinate drift on fixed points
};

struct ClickerConfig {
    // Interval stored in total milliseconds (0.0 = run at maxCpsCap)
    double intervalMs = 100.0; // Default 10 CPS
    double maxCpsCap = 0.0;    // 0 = uncapped; set manually or via CPU Recommended test
    MouseButton button = MouseButton::Left;
    ClickAction action = ClickAction::Single;
    TriggerMode triggerMode = TriggerMode::Toggle;
    int32_t burstCount = 10;
    TargetMode targetMode = TargetMode::FollowCursor;
    int32_t fixedX = 500;
    int32_t fixedY = 500;
    std::vector<ClickPoint> multiPoints;
    RepeatMode repeatMode = RepeatMode::UntilStopped;
    int32_t repeatCount = 100;
    double repeatDurationSec = 10.0;
    int32_t startCountdownSec = 0;
    NaturalPacingConfig pacing;
};

enum class MacroStepType : int {
    Delay = 0,
    MouseClick = 1,
    MouseDown = 2,
    MouseUp = 3,
    MouseMove = 4,
    MouseScroll = 5,
    KeyPress = 6,
    KeyDown = 7,
    KeyUp = 8,
    TextType = 9
};

struct MacroStep {
    MacroStepType type = MacroStepType::Delay;
    int32_t delayMs = 50;
    int32_t x = 0;
    int32_t y = 0;
    bool usePosition = true;
    MouseButton button = MouseButton::Left;
    int32_t scrollDelta = 0;       // Positive = up, negative = down (multiples of 120)
    uint32_t vkCode = 0;
    uint32_t modifiers = 0;        // Bitmask: 1=Ctrl, 2=Alt, 4=Shift, 8=Win
    std::wstring text;
    std::wstring note;
};

struct MacroRecordFilters {
    bool recordClicks = true;
    bool recordScroll = true;
    bool recordKeys = true;
    bool recordMoves = false;
    bool recordDelays = true;
    int32_t moveSampleMs = 25;     // Minimum ms between recorded mouse move points
};

struct MacroPlaybackConfig {
    double speedMultiplier = 1.0;  // 0.25x to 4.0x (or custom)
    RepeatMode repeatMode = RepeatMode::Count;
    int32_t loopCount = 1;
    double repeatDurationSec = 30.0;
    NaturalPacingConfig pacing;
};

struct MacroDocument {
    std::wstring name = L"Untitled Macro";
    std::vector<MacroStep> steps;
    MacroPlaybackConfig playback;
};

struct HotkeyBinding {
    uint32_t vkCode = 0;           // Keyboard VK or VK_MBUTTON/VK_XBUTTON1/VK_XBUTTON2
    uint32_t modifiers = 0;        // 1=Ctrl, 2=Alt, 4=Shift, 8=Win
    bool isMouseButton = false;

    bool operator==(const HotkeyBinding& o) const = default;
};

struct HotkeyConfig {
    HotkeyBinding clickerToggle{ 0x75 /*VK_F6*/, 0, false };
    HotkeyBinding macroRecord{ 0x76 /*VK_F7*/, 0, false };
    HotkeyBinding macroPlay{ 0x77 /*VK_F8*/, 0, false };
    HotkeyBinding emergencyStop{ 0x1B /*VK_ESCAPE*/, 4 /*Shift+Esc*/, false };
};

enum class AntiAfkAction : int {
    KeyPress = 0,
    MouseClick = 1,
    Macro = 2
};

struct ThemeRgb {
    uint8_t r = 0, g = 0, b = 0;
};

struct ThemePalette {
    const wchar_t* name;
    ThemeRgb tint;       // DesktopAcrylic deep frosted-glass tint
    ThemeRgb fallback;   // Acrylic fallback color
    ThemeRgb accent;     // Primary button / active fill
    ThemeRgb light;      // Highlight / swatch / ring / text accent
};

inline constexpr int32_t kThemePresetCount = 10;

inline const ThemePalette& GetThemePalette(int32_t idx) {
    static constexpr ThemePalette kPalettes[kThemePresetCount] = {
        { L"Ocean Blue",    { 10, 44, 102 }, { 10, 28, 60 }, {  26, 133, 214 }, {  76, 194, 255 } },
        { L"Stock",         { 28, 32,  40 }, { 22, 25, 32 }, {  75,  88, 106 }, { 148, 163, 184 } },
        { L"Emerald",       {  8, 62,  46 }, {  8, 38, 30 }, {  16, 155, 110 }, {  52, 211, 153 } },
        { L"Yellow",        { 78, 54,   8 }, { 46, 34,  8 }, { 202, 138,   4 }, { 250, 204,  21 } },
        { L"Orange",        { 86, 36,  10 }, { 52, 24,  9 }, { 224,  94,  18 }, { 251, 146,  60 } },
        { L"Red",           { 82, 16,  22 }, { 48, 12, 16 }, { 210,  42,  48 }, { 248, 113, 113 } },
        { L"Pink",          { 82, 18,  54 }, { 48, 12, 34 }, { 214,  45, 130 }, { 244, 114, 182 } },
        { L"Purple",        { 48, 22,  92 }, { 30, 16, 56 }, { 124,  58, 237 }, { 167, 139, 250 } },
        { L"Cyan",          {  8, 58,  74 }, {  8, 36, 46 }, {   8, 145, 178 }, {  34, 211, 238 } },
        { L"Teal",          {  8, 62,  58 }, {  8, 38, 36 }, {  13, 148, 136 }, {  45, 212, 191 } },
    };
    if (idx < 0 || idx >= kThemePresetCount) return kPalettes[0];
    return kPalettes[idx];
}

struct SafetyConfig {
    bool windowLockEnabled = false;
    std::wstring lockedWindowTitle;
    std::wstring lockedWindowClass;
    std::wstring lockedProcessName;
    bool backgroundWindowMode = false; // Send via PostMessageW to target HWND without stealing mouse/focus
    uint64_t targetHwnd = 0;
    bool antiAfkEnabled = false;
    int32_t antiAfkIntervalSec = 60;
    bool antiAfkBriefFocus = false;    // Always false: background keep-alive never steals focus
    AntiAfkAction antiAfkAction = AntiAfkAction::KeyPress;
    uint32_t antiAfkKeyVk = 0x20;      // Default VK_SPACE
    MouseButton antiAfkMouseButton = MouseButton::Left;
    bool antiAfkUsePos = false;        // false = window center, true = picked screen (X, Y)
    int32_t antiAfkX = 0;
    int32_t antiAfkY = 0;
    std::wstring antiAfkMacroName;     // Empty = currently loaded macro
    bool cornerFlickFailsafe = false;
    int32_t cornerFlickSizePx = 12;
    bool minimizeToTray = false;
    bool miniHudEnabled = false;
    int32_t themeMode = 1;
    int32_t accentPreset = 0;          // 0..9 index into GetThemePalette()
    bool hudCompact = false;
    bool hudShowStatus = true;
    bool hudShowClicks = true;
    bool hudShowCps = true;
    bool hudShowStartStop = true;
    bool hudShowRecord = true;
    bool hudShowOpen = true;
};

struct AppConfig {
    ClickerConfig clicker;
    MacroRecordFilters macroFilters;
    MacroPlaybackConfig macroPlayback;
    std::wstring lastMacroName = L"Untitled Macro";
    HotkeyConfig hotkeys;
    SafetyConfig safety;
};

struct WindowInfo {
    uint64_t hwnd = 0;
    uint32_t pid = 0;
    std::wstring title;
    std::wstring className;
    std::wstring processName;
    bool isElevated = false;
};

struct LiveStats {
    EngineState state = EngineState::Idle;
    uint64_t clickCount = 0;
    double actualCps = 0.0;
    int32_t countdownRemaining = 0;
    int32_t currentMacroStep = -1;
    int32_t totalMacroSteps = 0;
    int32_t currentLoop = 0;
    bool targetElevatedWarning = false;
    std::wstring statusDetail;
};

// Utility string helpers for UI/display
inline const wchar_t* ToString(MouseButton b) {
    switch (b) {
        case MouseButton::Left: return L"Left";
        case MouseButton::Right: return L"Right";
        case MouseButton::Middle: return L"Middle";
        case MouseButton::X1: return L"X1 (Back)";
        case MouseButton::X2: return L"X2 (Forward)";
    }
    return L"Left";
}

inline const wchar_t* ToString(ClickAction a) {
    switch (a) {
        case ClickAction::Single: return L"Single";
        case ClickAction::Double: return L"Double";
        case ClickAction::Triple: return L"Triple";
        case ClickAction::PressAndHold: return L"Press & Hold";
    }
    return L"Single";
}

inline const wchar_t* ToString(EngineState s) {
    switch (s) {
        case EngineState::Idle: return L"Idle";
        case EngineState::Countdown: return L"Countdown";
        case EngineState::Clicking: return L"Running";
        case EngineState::PausedFocus: return L"Paused";
        case EngineState::Recording: return L"Recording";
        case EngineState::PlayingMacro: return L"Playing";
    }
    return L"Idle";
}

inline std::wstring FormatHotkey(const HotkeyBinding& hk) {
    if (hk.vkCode == 0) return L"Unbound";
    std::wstring out;
    if (hk.modifiers & 1) out += L"Ctrl+";
    if (hk.modifiers & 2) out += L"Alt+";
    if (hk.modifiers & 4) out += L"Shift+";
    if (hk.modifiers & 8) out += L"Win+";
    if (hk.isMouseButton) {
        switch (hk.vkCode) {
            case 0x04: out += L"Mouse Middle"; break;
            case 0x05: out += L"Mouse X1"; break;
            case 0x06: out += L"Mouse X2"; break;
            default: out += L"Mouse"; break;
        }
        return out;
    }
    if (hk.vkCode >= 0x70 && hk.vkCode <= 0x87) {
        out += L"F" + std::to_wstring(hk.vkCode - 0x70 + 1);
    } else if ((hk.vkCode >= 'A' && hk.vkCode <= 'Z') || (hk.vkCode >= '0' && hk.vkCode <= '9')) {
        out += static_cast<wchar_t>(hk.vkCode);
    } else {
        switch (hk.vkCode) {
            case 0x1B: out += L"Esc"; break;
            case 0x20: out += L"Space"; break;
            case 0x0D: out += L"Enter"; break;
            case 0x09: out += L"Tab"; break;
            case 0x08: out += L"Backspace"; break;
            case 0x2E: out += L"Delete"; break;
            case 0x2D: out += L"Insert"; break;
            case 0x24: out += L"Home"; break;
            case 0x23: out += L"End"; break;
            case 0x21: out += L"PgUp"; break;
            case 0x22: out += L"PgDn"; break;
            case 0x25: out += L"Left"; break;
            case 0x26: out += L"Up"; break;
            case 0x27: out += L"Right"; break;
            case 0x28: out += L"Down"; break;
            case 0xC0: out += L"`"; break;
            default: out += L"VK_" + std::to_wstring(hk.vkCode); break;
        }
    }
    return out;
}

} // namespace bp
