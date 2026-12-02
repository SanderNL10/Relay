#pragma once

#include <windows.h>
#include <shellapi.h>

#include <functional>
#include <mutex>
#include <string>

namespace bp {

class TrayIcon {
public:
    struct Callbacks {
        std::function<void()> onShowHide;
        std::function<void()> onToggleClicker;
        std::function<void()> onToggleMiniHud;
        std::function<void()> onExit;
    };

    TrayIcon();
    ~TrayIcon();

    TrayIcon(const TrayIcon&) = delete;
    TrayIcon& operator=(const TrayIcon&) = delete;

    bool Create(const std::wstring& tooltip, Callbacks cb);
    void Destroy();
    void SetTooltip(const std::wstring& tooltip);
    void SetState(bool isRunning, bool miniHudVisible);

private:
    static LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);
    LRESULT HandleMessage(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);
    void ShowContextMenu();
    void UpdateNotifyIconLocked(DWORD action);

    static HICON CreateCircleIcon(bool running);

    std::mutex m_mutex;
    Callbacks m_callbacks;
    HWND m_hwnd = nullptr;
    HICON m_idleIcon = nullptr;
    HICON m_runningIcon = nullptr;
    bool m_ownsIdleIcon = false;
    bool m_ownsRunningIcon = false;
    bool m_created = false;
    bool m_isRunning = false;
    bool m_miniHudVisible = false;
    std::wstring m_tooltip = L"BluePulse AutoClicker";
    UINT m_taskbarCreatedMsg = 0;
};

} // namespace bp
