#pragma once

#include "pch.h"
#include "core/Types.h"
#include "engine/AutoClickerEngine.h"
#include "engine/MacroEngine.h"
#include "win32/HotkeyManager.h"
#include "win32/TrayIcon.h"
#include "ui/AutoClickerView.h"
#include "ui/MacroView.h"
#include "ui/MiniHudWindow.h"

namespace bp::ui {

class MainWindow {
public:
    MainWindow();
    ~MainWindow();

    void Activate();
    HWND GetHwnd() const { return m_hwnd; }

private:
    void SetupBlueAcrylicBackdrop();
    void UpdateBackdropAndChromeForTheme();
    void BuildUi();
    void BuildTitleBar(winrt::Microsoft::UI::Xaml::Controls::Grid& parent);
    void BuildSharedSafetyExpanders(winrt::Microsoft::UI::Xaml::Controls::StackPanel& parent);
    void WireEnginesAndHotkeys();
    void ApplyTheme(int32_t themeMode);
    void ApplyAccentPreset(int32_t presetIdx);
    void UpdatePresetSwatchHighlights();
    void RefreshProfileList();
    void UpdateTopStatus(const LiveStats& stats);
    void UpdateHotkeyBadges();
    void SaveSession();
    void EmergencyStopAll();
    void EnsureMiniHud();
    void EnsureMacroView();
    void EnsureSettingsPanel();
    void RefreshAfkWindowList();
    void RefreshAfkMacroList();
    void UpdateAfkActionControls();
    void SyncAntiAfkTimer();
    void UpdateBgStatusBadge();
    void TrimMemory();

    winrt::Microsoft::UI::Xaml::Window m_window{ nullptr };
    winrt::Microsoft::UI::Dispatching::DispatcherQueue m_dispatcher{ nullptr };
    winrt::Microsoft::UI::Dispatching::DispatcherQueueTimer m_trimTimer{ nullptr };
    winrt::Microsoft::UI::Dispatching::DispatcherQueueTimer m_antiAfkTimer{ nullptr };
    HWND m_hwnd = nullptr;
    bool m_closing = false;

    // Coalesced UI stats state (prevents DispatcherQueue backlog & redundant Explorer IPC)
    std::mutex m_pendingStatsMutex;
    LiveStats m_pendingStats{};
    std::atomic<bool> m_statsUiPending{ false };
    EngineState m_lastUiState = EngineState::Idle;
    bool m_lastTrayRunning = false;
    bool m_lastTrayHudVisible = false;

    // Real WinUI 3 DesktopAcrylicController with custom translucent blue tint
    winrt::Microsoft::UI::Composition::SystemBackdrops::DesktopAcrylicController m_acrylicController{ nullptr };
    winrt::Microsoft::UI::Composition::SystemBackdrops::SystemBackdropConfiguration m_backdropConfig{ nullptr };
    winrt::Microsoft::UI::Windowing::AppWindow m_appWindow{ nullptr };

    AppConfig m_config;
    MacroDocument m_macroDoc;
    std::vector<WindowInfo> m_targetWindows;

    AutoClickerEngine m_clicker;
    MacroEngine m_macro;
    HotkeyManager m_hotkeys;
    TrayIcon m_tray;
    std::unique_ptr<MiniHudWindow> m_miniHud;
    std::unique_ptr<AutoClickerView> m_clickerView;
    std::unique_ptr<MacroView> m_macroView;

    // UI references
    winrt::Microsoft::UI::Xaml::Controls::Grid m_root{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_statusPill{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_statusText{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_bgStatusBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Primitives::ToggleButton m_miniHudToggle{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NavigationView m_navView{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NavigationViewItem m_settingsNavItem{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ContentPresenter m_tabHost{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ScrollViewer m_settingsScroll{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_settingsPanel{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::InfoBar m_elevationWarning{ nullptr };

    // Hotkey / Profile controls
    winrt::Microsoft::UI::Xaml::Controls::Button m_hkClickerBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_hkRecordBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_hkPlayBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_hkStopBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBox m_profileNameBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_profileCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_profileStatus{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_targetWinCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_bgModeToggle{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_antiAfkToggle{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_afkTimingRow{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_antiAfkSecBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_antiAfkActionCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_antiAfkKeyBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_antiAfkMouseRow{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_antiAfkMouseBtnCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_antiAfkPickPosBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_antiAfkCenterBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_antiAfkMacroCombo{ nullptr };
    std::vector<winrt::Microsoft::UI::Xaml::Controls::Button> m_presetButtons;
    std::vector<winrt::Microsoft::UI::Xaml::Controls::FontIcon> m_themeIcons;
    winrt::Microsoft::UI::Xaml::Shapes::Ellipse m_brandOuterRing{ nullptr };
    winrt::Microsoft::UI::Xaml::Shapes::Ellipse m_brandInnerDot{ nullptr };
    bool m_capturingAfkKey = false;
    bool m_updatingTheme = false;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
};

} // namespace bp::ui
