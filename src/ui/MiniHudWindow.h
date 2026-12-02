#pragma once

#include "pch.h"
#include "core/Types.h"

namespace bp::ui {

class MiniHudWindow {
public:
    struct Callbacks {
        std::function<void()> onToggleClicker;
        std::function<void()> onToggleRecord;
        std::function<void()> onEmergencyStop;
        std::function<void()> onRestoreMain;
    };

    explicit MiniHudWindow(Callbacks cb);
    ~MiniHudWindow();

    void Show();
    void Hide();
    void Destroy();
    bool IsVisible() const { return m_visible; }
    HWND GetHwnd() const { return m_hwnd; }

    void UpdateStats(const LiveStats& stats);
    void SetHotkeyText(const std::wstring& hotkeyText);
    void SetTheme(winrt::Microsoft::UI::Xaml::ElementTheme theme);

private:
    void BuildUi();
    void SetupBlueAcrylic();

    Callbacks m_cb;
    winrt::Microsoft::UI::Xaml::Window m_window{ nullptr };
    winrt::Microsoft::UI::Composition::SystemBackdrops::DesktopAcrylicController m_acrylicController{ nullptr };
    winrt::Microsoft::UI::Composition::SystemBackdrops::SystemBackdropConfiguration m_backdropConfig{ nullptr };
    HWND m_hwnd = nullptr;
    bool m_visible = false;
    bool m_allowClose = false;
    bool m_active = false;
    std::wstring m_hotkeyLabel = L"F6";

    winrt::Microsoft::UI::Xaml::Controls::Grid m_root{ nullptr };
    winrt::Microsoft::UI::Xaml::Shapes::Ellipse m_statusDot{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_stateText{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_metricText{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_toggleBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_recBtn{ nullptr };
};

} // namespace bp::ui
