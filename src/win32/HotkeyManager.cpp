#include "win32/HotkeyManager.h"

#include "win32/DpiHelper.h"

#include <algorithm>

namespace bp {

namespace {
constexpr UINT WM_SYNC_MOUSE_HOOK = WM_APP + 101;
}

std::atomic<HotkeyManager*> HotkeyManager::s_instance{ nullptr };

HotkeyManager::HotkeyManager() = default;

HotkeyManager::~HotkeyManager() {
    Stop();
}

void HotkeyManager::Start(Callbacks cb) {
    Stop();

    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_callbacks = std::move(cb);
        m_threadReady = false;
        m_threadId = 0;
    }

    m_running.store(true, std::memory_order_release);
    m_thread = std::thread(&HotkeyManager::HookThreadProc, this);

    std::unique_lock<std::mutex> lock(m_mutex);
    m_readyCv.wait(lock, [this]() { return m_threadReady; });
}

void HotkeyManager::Stop() {
    if (!m_thread.joinable()) {
        m_running.store(false, std::memory_order_release);
        return;
    }

    m_running.store(false, std::memory_order_release);
    DWORD tid = 0;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        tid = m_threadId;
    }
    if (tid != 0) {
        PostThreadMessageW(tid, WM_QUIT, 0, 0);
    }

    m_thread.join();

    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_threadId = 0;
        m_threadReady = false;
        m_captureCallback = nullptr;
    }
    m_pressedKeys.fill(false);
    m_holdActive = false;
    m_swallowUpKeyVk = 0;
    m_swallowUpMouseVk = 0;
    m_wasInCorner = false;
}

void HotkeyManager::UpdateConfig(const HotkeyConfig& hk, const SafetyConfig& safety, TriggerMode clickerTrigger) {
    std::function<void(bool)> releaseHoldCb;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        const bool holdInvalidated = m_holdActive &&
            (clickerTrigger != TriggerMode::HoldToClick || !(hk.clickerToggle == m_hotkeys.clickerToggle));
        m_hotkeys = hk;
        m_safety = safety;
        m_clickerTrigger = clickerTrigger;
        if (holdInvalidated) {
            m_holdActive = false;
            releaseHoldCb = m_callbacks.onClickerHoldChanged;
        }
    }
    if (releaseHoldCb) {
        releaseHoldCb(false);
    }
    DWORD tid = 0;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        tid = m_threadId;
    }
    if (tid != 0) {
        PostThreadMessageW(tid, WM_SYNC_MOUSE_HOOK, 0, 0);
    }
}

void HotkeyManager::BeginCaptureHotkey(std::function<void(HotkeyBinding)> onCaptured) {
    DWORD tid = 0;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_captureCallback = std::move(onCaptured);
        tid = m_threadId;
    }
    if (tid != 0) {
        PostThreadMessageW(tid, WM_SYNC_MOUSE_HOOK, 0, 0);
    }
}

bool HotkeyManager::NeedsMouseHookLocked() const {
    return m_captureCallback != nullptr
        || m_safety.cornerFlickFailsafe
        || m_hotkeys.clickerToggle.isMouseButton
        || m_hotkeys.macroRecord.isMouseButton
        || m_hotkeys.macroPlay.isMouseButton
        || m_hotkeys.emergencyStop.isMouseButton;
}

void HotkeyManager::SyncMouseHook() {
    bool need = false;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        need = NeedsMouseHookLocked();
    }
    if (need && m_mouseHook == nullptr) {
        m_mouseHook = SetWindowsHookExW(WH_MOUSE_LL, &HotkeyManager::LowLevelMouseProc, GetModuleHandleW(nullptr), 0);
    } else if (!need && m_mouseHook != nullptr) {
        UnhookWindowsHookEx(m_mouseHook);
        m_mouseHook = nullptr;
    }
}

uint32_t HotkeyManager::QueryCurrentModifiers() {
    uint32_t mods = 0;
    if ((GetAsyncKeyState(VK_CONTROL) & 0x8000) != 0) {
        mods |= 1u;
    }
    if ((GetAsyncKeyState(VK_MENU) & 0x8000) != 0) {
        mods |= 2u;
    }
    if ((GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0) {
        mods |= 4u;
    }
    if (((GetAsyncKeyState(VK_LWIN) & 0x8000) != 0) ||
        ((GetAsyncKeyState(VK_RWIN) & 0x8000) != 0)) {
        mods |= 8u;
    }
    return mods;
}

bool HotkeyManager::IsModifierVk(uint32_t vk) {
    switch (vk) {
        case VK_SHIFT:
        case VK_LSHIFT:
        case VK_RSHIFT:
        case VK_CONTROL:
        case VK_LCONTROL:
        case VK_RCONTROL:
        case VK_MENU:
        case VK_LMENU:
        case VK_RMENU:
        case VK_LWIN:
        case VK_RWIN:
            return true;
        default:
            return false;
    }
}

void HotkeyManager::HookThreadProc() {
    // High priority + disable EcoQoS so F6 / Emergency Stop always preempts everything immediately.
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    THREAD_POWER_THROTTLING_STATE powerState{};
    powerState.Version = THREAD_POWER_THROTTLING_CURRENT_VERSION;
    powerState.ControlMask = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    powerState.StateMask = 0;
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &powerState, sizeof(powerState));

    // Ensure message queue exists before signaling ready so PostThreadMessageW never fails.
    MSG msg{};
    PeekMessageW(&msg, nullptr, WM_USER, WM_USER, PM_NOREMOVE);

    s_instance.store(this, std::memory_order_release);

    const HINSTANCE hInst = GetModuleHandleW(nullptr);
    HHOOK kbHook = SetWindowsHookExW(WH_KEYBOARD_LL, &HotkeyManager::LowLevelKeyboardProc, hInst, 0);
    SyncMouseHook();

    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_threadId = GetCurrentThreadId();
        m_threadReady = true;
    }
    m_readyCv.notify_all();

    while (m_running.load(std::memory_order_acquire)) {
        const BOOL res = GetMessageW(&msg, nullptr, 0, 0);
        if (res <= 0) {
            break;
        }
        if (msg.message == WM_SYNC_MOUSE_HOOK) {
            SyncMouseHook();
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    if (kbHook != nullptr) {
        UnhookWindowsHookEx(kbHook);
    }
    if (m_mouseHook != nullptr) {
        UnhookWindowsHookEx(m_mouseHook);
        m_mouseHook = nullptr;
    }

    HotkeyManager* expected = this;
    s_instance.compare_exchange_strong(expected, nullptr, std::memory_order_acq_rel);
}

LRESULT CALLBACK HotkeyManager::LowLevelKeyboardProc(int nCode, WPARAM wParam, LPARAM lParam) {
    HotkeyManager* self = s_instance.load(std::memory_order_acquire);
    if (self != nullptr && nCode == HC_ACTION) {
        const LRESULT handled = self->HandleKeyboardEvent(nCode, wParam, lParam);
        if (handled != 0) {
            return handled;
        }
    }
    return CallNextHookEx(nullptr, nCode, wParam, lParam);
}

LRESULT CALLBACK HotkeyManager::LowLevelMouseProc(int nCode, WPARAM wParam, LPARAM lParam) {
    HotkeyManager* self = s_instance.load(std::memory_order_acquire);
    if (self != nullptr && nCode == HC_ACTION) {
        const LRESULT handled = self->HandleMouseEvent(nCode, wParam, lParam);
        if (handled != 0) {
            return handled;
        }
    }
    return CallNextHookEx(nullptr, nCode, wParam, lParam);
}

LRESULT HotkeyManager::HandleKeyboardEvent(int /*nCode*/, WPARAM wParam, LPARAM lParam) {
    const auto* kb = reinterpret_cast<const KBDLLHOOKSTRUCT*>(lParam);
    if (kb == nullptr) {
        return 0;
    }
    if (kb->dwExtraInfo == static_cast<ULONG_PTR>(kInjectedExtraInfo)) {
        return 0;
    }

    const uint32_t vk = static_cast<uint32_t>(kb->vkCode);
    const bool isDown = (wParam == WM_KEYDOWN || wParam == WM_SYSKEYDOWN);
    const bool isUp = (wParam == WM_KEYUP || wParam == WM_SYSKEYUP);

    if (isUp && m_swallowUpKeyVk != 0 && vk == m_swallowUpKeyVk) {
        m_swallowUpKeyVk = 0;
        if (vk < m_pressedKeys.size()) {
            m_pressedKeys[vk] = false;
        }
        return 1;
    }

    if (isDown) {
        std::function<void(HotkeyBinding)> captureCb;
        if (!IsModifierVk(vk)) {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (m_captureCallback) {
                captureCb = std::move(m_captureCallback);
                m_captureCallback = nullptr;
            }
        }
        if (captureCb) {
            HotkeyBinding binding{};
            binding.vkCode = vk;
            binding.modifiers = QueryCurrentModifiers();
            binding.isMouseButton = false;
            m_swallowUpKeyVk = vk;
            captureCb(binding);
            return 1;
        }

        const bool wasDown = (vk < m_pressedKeys.size()) ? m_pressedKeys[vk] : false;
        if (vk < m_pressedKeys.size()) {
            m_pressedKeys[vk] = true;
        }
        if (wasDown) {
            return 0; // Ignore OS key auto-repeat
        }

        const uint32_t mods = QueryCurrentModifiers();
        HotkeyConfig hk{};
        TriggerMode trigger = TriggerMode::Toggle;
        Callbacks cbs{};
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            hk = m_hotkeys;
            trigger = m_clickerTrigger;
            cbs = m_callbacks;
        }

        auto matches = [vk, mods](const HotkeyBinding& b) {
            return b.vkCode != 0 && !b.isMouseButton && b.vkCode == vk && b.modifiers == mods;
        };

        if (matches(hk.emergencyStop)) {
            if (cbs.onEmergencyStop) {
                cbs.onEmergencyStop();
            }
            return 0;
        }
        if (matches(hk.clickerToggle)) {
            if (trigger == TriggerMode::HoldToClick) {
                bool fireHold = false;
                {
                    std::lock_guard<std::mutex> lock(m_mutex);
                    if (!m_holdActive) {
                        m_holdActive = true;
                        fireHold = true;
                    }
                }
                if (fireHold && cbs.onClickerHoldChanged) {
                    cbs.onClickerHoldChanged(true);
                }
            } else {
                if (cbs.onClickerToggle) {
                    cbs.onClickerToggle();
                }
            }
            return 0;
        }
        if (matches(hk.macroRecord)) {
            if (cbs.onMacroRecord) {
                cbs.onMacroRecord();
            }
            return 0;
        }
        if (matches(hk.macroPlay)) {
            if (cbs.onMacroPlay) {
                cbs.onMacroPlay();
            }
            return 0;
        }
    } else if (isUp) {
        if (vk < m_pressedKeys.size()) {
            m_pressedKeys[vk] = false;
        }

        std::function<void(bool)> holdCb;
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (m_holdActive &&
                !m_hotkeys.clickerToggle.isMouseButton &&
                m_hotkeys.clickerToggle.vkCode == vk) {
                m_holdActive = false;
                holdCb = m_callbacks.onClickerHoldChanged;
            }
        }
        if (holdCb) {
            holdCb(false);
        }
    }

    return 0;
}

LRESULT HotkeyManager::HandleMouseEvent(int /*nCode*/, WPARAM wParam, LPARAM lParam) {
    const auto* ms = reinterpret_cast<const MSLLHOOKSTRUCT*>(lParam);
    if (ms == nullptr) {
        return 0;
    }
    if (ms->dwExtraInfo == static_cast<ULONG_PTR>(kInjectedExtraInfo)) {
        return 0;
    }

    if (wParam == WM_MOUSEMOVE) {
        SafetyConfig safety{};
        std::function<void()> cornerCb;
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            safety = m_safety;
            cornerCb = m_callbacks.onCornerFlick;
        }

        if (safety.cornerFlickFailsafe && cornerCb) {
            const int32_t size = std::max<int32_t>(1, safety.cornerFlickSizePx);
            const ScreenRect vRect = DpiHelper::GetVirtualScreenRect();
            const int32_t px = static_cast<int32_t>(ms->pt.x);
            const int32_t py = static_cast<int32_t>(ms->pt.y);

            const bool inVirtualCorner =
                (px >= vRect.left && px < vRect.left + size &&
                 py >= vRect.top && py < vRect.top + size);
            const bool inPrimaryCorner =
                (px >= 0 && px < size && py >= 0 && py < size);
            const bool inCorner = inVirtualCorner || inPrimaryCorner;

            if (inCorner && !m_wasInCorner) {
                const auto now = std::chrono::steady_clock::now();
                const auto elapsedMs = std::chrono::duration_cast<std::chrono::milliseconds>(
                    now - m_lastCornerTrigger).count();
                if (m_lastCornerTrigger == std::chrono::steady_clock::time_point{} || elapsedMs >= 500) {
                    m_lastCornerTrigger = now;
                    m_wasInCorner = true;
                    cornerCb();
                    return 0;
                }
            }
            m_wasInCorner = inCorner;
        } else {
            m_wasInCorner = false;
        }
        return 0;
    }

    uint32_t mouseVk = 0;
    bool isDown = false;
    bool isUp = false;

    switch (wParam) {
        case WM_MBUTTONDOWN:
            mouseVk = VK_MBUTTON;
            isDown = true;
            break;
        case WM_MBUTTONUP:
            mouseVk = VK_MBUTTON;
            isUp = true;
            break;
        case WM_XBUTTONDOWN:
            mouseVk = (HIWORD(ms->mouseData) == XBUTTON1) ? VK_XBUTTON1 : VK_XBUTTON2;
            isDown = true;
            break;
        case WM_XBUTTONUP:
            mouseVk = (HIWORD(ms->mouseData) == XBUTTON1) ? VK_XBUTTON1 : VK_XBUTTON2;
            isUp = true;
            break;
        default:
            return 0;
    }

    if (isUp && m_swallowUpMouseVk != 0 && mouseVk == m_swallowUpMouseVk) {
        m_swallowUpMouseVk = 0;
        return 1;
    }

    if (isDown) {
        std::function<void(HotkeyBinding)> captureCb;
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (m_captureCallback) {
                captureCb = std::move(m_captureCallback);
                m_captureCallback = nullptr;
            }
        }
        if (captureCb) {
            HotkeyBinding binding{};
            binding.vkCode = mouseVk;
            binding.modifiers = QueryCurrentModifiers();
            binding.isMouseButton = true;
            m_swallowUpMouseVk = mouseVk;
            captureCb(binding);
            return 1;
        }

        const uint32_t mods = QueryCurrentModifiers();
        HotkeyConfig hk{};
        TriggerMode trigger = TriggerMode::Toggle;
        Callbacks cbs{};
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            hk = m_hotkeys;
            trigger = m_clickerTrigger;
            cbs = m_callbacks;
        }

        auto matches = [mouseVk, mods](const HotkeyBinding& b) {
            return b.vkCode != 0 && b.isMouseButton && b.vkCode == mouseVk && b.modifiers == mods;
        };

        if (matches(hk.emergencyStop)) {
            if (cbs.onEmergencyStop) {
                cbs.onEmergencyStop();
            }
            return 0;
        }
        if (matches(hk.clickerToggle)) {
            if (trigger == TriggerMode::HoldToClick) {
                bool fireHold = false;
                {
                    std::lock_guard<std::mutex> lock(m_mutex);
                    if (!m_holdActive) {
                        m_holdActive = true;
                        fireHold = true;
                    }
                }
                if (fireHold && cbs.onClickerHoldChanged) {
                    cbs.onClickerHoldChanged(true);
                }
            } else {
                if (cbs.onClickerToggle) {
                    cbs.onClickerToggle();
                }
            }
            return 0;
        }
        if (matches(hk.macroRecord)) {
            if (cbs.onMacroRecord) {
                cbs.onMacroRecord();
            }
            return 0;
        }
        if (matches(hk.macroPlay)) {
            if (cbs.onMacroPlay) {
                cbs.onMacroPlay();
            }
            return 0;
        }
    } else if (isUp) {
        std::function<void(bool)> holdCb;
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (m_holdActive &&
                m_hotkeys.clickerToggle.isMouseButton &&
                m_hotkeys.clickerToggle.vkCode == mouseVk) {
                m_holdActive = false;
                holdCb = m_callbacks.onClickerHoldChanged;
            }
        }
        if (holdCb) {
            holdCb(false);
        }
    }

    return 0;
}

} // namespace bp
