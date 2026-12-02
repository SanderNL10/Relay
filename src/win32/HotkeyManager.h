#pragma once

#include "core/Types.h"

#include <windows.h>

#include <array>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <functional>
#include <mutex>
#include <thread>

namespace bp {

class HotkeyManager {
public:
    struct Callbacks {
        std::function<void()> onClickerToggle;
        std::function<void(bool)> onClickerHoldChanged;
        std::function<void()> onMacroRecord;
        std::function<void()> onMacroPlay;
        std::function<void()> onEmergencyStop;
        std::function<void()> onCornerFlick;
    };

    HotkeyManager();
    ~HotkeyManager();

    HotkeyManager(const HotkeyManager&) = delete;
    HotkeyManager& operator=(const HotkeyManager&) = delete;

    void Start(Callbacks cb);
    void Stop();
    void UpdateConfig(const HotkeyConfig& hk, const SafetyConfig& safety, TriggerMode clickerTrigger);
    void BeginCaptureHotkey(std::function<void(HotkeyBinding)> onCaptured);

private:
    void HookThreadProc();
    LRESULT HandleKeyboardEvent(int nCode, WPARAM wParam, LPARAM lParam);
    LRESULT HandleMouseEvent(int nCode, WPARAM wParam, LPARAM lParam);

    static LRESULT CALLBACK LowLevelKeyboardProc(int nCode, WPARAM wParam, LPARAM lParam);
    static LRESULT CALLBACK LowLevelMouseProc(int nCode, WPARAM wParam, LPARAM lParam);

    static uint32_t QueryCurrentModifiers();
    static bool IsModifierVk(uint32_t vk);
    bool NeedsMouseHookLocked() const;
    void SyncMouseHook();

    static std::atomic<HotkeyManager*> s_instance;

    std::mutex m_mutex;
    std::condition_variable m_readyCv;
    bool m_threadReady = false;

    Callbacks m_callbacks;
    HotkeyConfig m_hotkeys;
    SafetyConfig m_safety;
    TriggerMode m_clickerTrigger = TriggerMode::Toggle;
    std::function<void(HotkeyBinding)> m_captureCallback;

    std::thread m_thread;
    std::atomic<bool> m_running{ false };
    DWORD m_threadId = 0;

    // Hook-thread-only state
    HHOOK m_mouseHook = nullptr;
    std::array<bool, 256> m_pressedKeys{};
    bool m_holdActive = false;
    uint32_t m_swallowUpKeyVk = 0;
    uint32_t m_swallowUpMouseVk = 0;
    bool m_wasInCorner = false;
    std::chrono::steady_clock::time_point m_lastCornerTrigger{};
};

} // namespace bp
