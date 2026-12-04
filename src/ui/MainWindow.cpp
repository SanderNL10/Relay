#include "pch.h"
#include "ui/MainWindow.h"
#include "core/JsonStorage.h"
#include "win32/InputSender.h"
#include "win32/PointPickerOverlay.h"
#include "win32/WindowManager.h"

#include <psapi.h>

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxcp = winrt::Microsoft::UI::Xaml::Controls::Primitives;
namespace muxm = winrt::Microsoft::UI::Xaml::Media;
namespace muw = winrt::Microsoft::UI::Windowing;
namespace mucsb = winrt::Microsoft::UI::Composition::SystemBackdrops;

namespace {

muxc::FontIcon MakeFluentIcon(const wchar_t* glyph, double size = 15.0) {
    muxc::FontIcon icon;
    icon.FontFamily(muxm::FontFamily(L"Segoe Fluent Icons"));
    icon.Glyph(glyph);
    icon.FontSize(size);
    return icon;
}

} // namespace

MainWindow::MainWindow() {
    JsonStorage::LoadSession(m_config);
    if (!m_config.lastMacroName.empty()) {
        JsonStorage::LoadMacro(m_config.lastMacroName, m_macroDoc);
    }

    m_window = mux::Window();
    m_window.Title(L"Relay");
    m_window.ExtendsContentIntoTitleBar(true);

    m_dispatcher = m_window.DispatcherQueue();

    auto nativeWindow = m_window.as<IWindowNative>();
    nativeWindow->get_WindowHandle(&m_hwnd);

    if (m_hwnd) {
        HINSTANCE hInst = GetModuleHandleW(nullptr);
        if (HICON hBig = static_cast<HICON>(LoadImageW(hInst, MAKEINTRESOURCEW(1), IMAGE_ICON, 32, 32, LR_DEFAULTCOLOR))) {
            SendMessageW(m_hwnd, WM_SETICON, ICON_BIG, reinterpret_cast<LPARAM>(hBig));
        }
        if (HICON hSmall = static_cast<HICON>(LoadImageW(hInst, MAKEINTRESOURCEW(1), IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR))) {
            SendMessageW(m_hwnd, WM_SETICON, ICON_SMALL, reinterpret_cast<LPARAM>(hSmall));
        }
    }

    auto winId = winrt::Microsoft::UI::GetWindowIdFromWindow(m_hwnd);
    m_appWindow = muw::AppWindow::GetFromWindowId(winId);
    if (m_appWindow) {
        m_appWindow.Resize({ 820, 740 });
    }

    BuildUi();
    SetupBlueAcrylicBackdrop();
    WireEnginesAndHotkeys();
    ApplyTheme(m_config.safety.themeMode);
    UpdateHotkeyBadges();
    RefreshProfileList();

    if (m_config.safety.miniHudEnabled) {
        EnsureMiniHud();
        if (m_miniHud) m_miniHud->Show();
    }

    m_window.Closed([this](auto&&, mux::WindowEventArgs const& args) {
        if (!m_closing && m_config.safety.minimizeToTray) {
            args.Handled(true);
            if (m_hwnd) ShowWindow(m_hwnd, SW_HIDE);
            return;
        }
        m_closing = true;
        if (m_antiAfkTimer) { m_antiAfkTimer.Stop(); m_antiAfkTimer = nullptr; }
        EmergencyStopAll();
        m_hotkeys.Stop();
        m_tray.Destroy();
        SaveSession();
        if (m_acrylicController) {
            m_acrylicController.Close();
            m_acrylicController = nullptr;
        }
        if (m_miniHud) {
            m_miniHud->Destroy();
            m_miniHud.reset();
        }
        mux::Application::Current().Exit();
    });
}

MainWindow::~MainWindow() {
    *m_alive = false;
    m_closing = true;
    EmergencyStopAll();
    m_hotkeys.Stop();
    m_tray.Destroy();
    if (m_acrylicController) {
        try { m_acrylicController.Close(); } catch (...) {}
        m_acrylicController = nullptr;
    }
}

void MainWindow::Activate() {
    if (m_window) {
        m_window.Activate();
        // Keep timer alive as a member so one-time XAML startup pages are trimmed after first paint
        m_trimTimer = m_dispatcher.CreateTimer();
        if (m_trimTimer) {
            m_trimTimer.Interval(std::chrono::milliseconds(1200));
            m_trimTimer.IsRepeating(false);
            m_trimTimer.Tick([this](auto&&, auto&&) {
                TrimMemory();
                m_trimTimer = nullptr;
            });
            m_trimTimer.Start();
        }
    }
}

void MainWindow::TrimMemory() {
    HeapCompact(GetProcessHeap(), 0);
    SetProcessWorkingSetSizeEx(GetCurrentProcess(), static_cast<SIZE_T>(-1), static_cast<SIZE_T>(-1), 0);
    K32EmptyWorkingSet(GetCurrentProcess());
}

void MainWindow::SetupBlueAcrylicBackdrop() {
    if (!mucsb::DesktopAcrylicController::IsSupported()) {
        try { m_window.SystemBackdrop(muxm::DesktopAcrylicBackdrop()); } catch (...) {}
        return;
    }

    m_backdropConfig = mucsb::SystemBackdropConfiguration();
    m_backdropConfig.IsInputActive(true);

    m_acrylicController = mucsb::DesktopAcrylicController();
    m_acrylicController.Kind(mucsb::DesktopAcrylicKind::Thin);

    auto target = m_window.as<winrt::Microsoft::UI::Composition::ICompositionSupportsSystemBackdrop>();
    m_acrylicController.AddSystemBackdropTarget(target);
    m_acrylicController.SetSystemBackdropConfiguration(m_backdropConfig);

    m_window.Activated([this](auto&&, mux::WindowActivatedEventArgs const& args) {
        const bool active = args.WindowActivationState() != mux::WindowActivationState::Deactivated;
        if (m_backdropConfig) {
            m_backdropConfig.IsInputActive(active);
        }
        if (!active) {
            TrimMemory();
        }
    });

    if (m_root) {
        m_root.ActualThemeChanged([this](auto&&, auto&&) {
            UpdateBackdropAndChromeForTheme();
        });
    }

    UpdateBackdropAndChromeForTheme();
}

void MainWindow::UpdateBackdropAndChromeForTheme() {
    if (m_updatingTheme) return;
    m_updatingTheme = true;
    struct Guard { bool& f; ~Guard() { f = false; } } guard{ m_updatingTheme };

    if (m_backdropConfig) {
        m_backdropConfig.Theme(mucsb::SystemBackdropTheme::Dark);
    }

    const auto& p = GetThemePalette(m_config.safety.accentPreset);

    // Push full theme palette into WinUI 3 Application Resources so ToggleSwitch, CheckBox,
    // NavigationView indicator, focus borders, ToggleButton, and ListView all match the theme.
    {
        auto res = mux::Application::Current().Resources();
        auto clampU8 = [](int v) -> uint8_t { return static_cast<uint8_t>(std::clamp(v, 0, 255)); };
        auto mixColor = [&](ThemeRgb base, int delta) {
            return winrt::Windows::UI::ColorHelper::FromArgb(
                255,
                clampU8(static_cast<int>(base.r) + delta),
                clampU8(static_cast<int>(base.g) + delta),
                clampU8(static_cast<int>(base.b) + delta));
        };

        const auto cLight  = winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b);
        const auto cLight1 = mixColor(p.light, 22);
        const auto cLight2 = mixColor(p.light, 44);
        const auto cLight3 = mixColor(p.light, 70);
        const auto cAccent = winrt::Windows::UI::ColorHelper::FromArgb(255, p.accent.r, p.accent.g, p.accent.b);
        const auto cDark1  = mixColor(p.accent, -18);
        const auto cDark2  = mixColor(p.accent, -36);

        auto setColor = [&](const wchar_t* key, winrt::Windows::UI::Color c) {
            res.Insert(winrt::box_value(key), winrt::box_value(c));
        };
        auto setBrush = [&](const wchar_t* key, winrt::Windows::UI::Color c) {
            res.Insert(winrt::box_value(key), muxm::SolidColorBrush(c));
        };

        setColor(L"SystemAccentColor", cLight);
        setColor(L"SystemAccentColorLight1", cLight1);
        setColor(L"SystemAccentColorLight2", cLight2);
        setColor(L"SystemAccentColorLight3", cLight3);
        setColor(L"SystemAccentColorDark1", cAccent);
        setColor(L"SystemAccentColorDark2", cDark1);
        setColor(L"SystemAccentColorDark3", cDark2);

        setBrush(L"AccentFillColorDefaultBrush", cLight);
        setBrush(L"AccentFillColorSecondaryBrush", winrt::Windows::UI::ColorHelper::FromArgb(230, p.light.r, p.light.g, p.light.b));
        setBrush(L"AccentFillColorTertiaryBrush", winrt::Windows::UI::ColorHelper::FromArgb(204, p.light.r, p.light.g, p.light.b));
        setBrush(L"AccentTextFillColorPrimaryBrush", cLight1);
        setBrush(L"AccentTextFillColorSecondaryBrush", cLight2);
        setBrush(L"AccentTextFillColorTertiaryBrush", cLight);

        setBrush(L"ToggleSwitchFillOn", cLight);
        setBrush(L"ToggleSwitchFillOnPointerOver", cLight1);
        setBrush(L"ToggleSwitchFillOnPressed", cAccent);
        setBrush(L"CheckBoxCheckBackgroundFillChecked", cLight);
        setBrush(L"CheckBoxCheckBackgroundFillCheckedPointerOver", cLight1);
        setBrush(L"CheckBoxCheckBackgroundFillCheckedPressed", cAccent);
        setBrush(L"CheckBoxCheckBackgroundStrokeChecked", cLight);
        setBrush(L"CheckBoxCheckBackgroundStrokeCheckedPointerOver", cLight1);
        setBrush(L"CheckBoxCheckBackgroundStrokeCheckedPressed", cAccent);
        setBrush(L"NavigationViewSelectionIndicatorForeground", cLight);
        setBrush(L"TextControlBorderBrushFocused", cLight);
        setBrush(L"ToggleButtonBackgroundChecked", cAccent);
        setBrush(L"ToggleButtonBackgroundCheckedPointerOver", cLight);
        setBrush(L"ToggleButtonBackgroundCheckedPressed", cDark1);
        setBrush(L"ToggleButtonBorderBrushChecked", cLight);
    }

    if (m_acrylicController) {
        // Deep translucent frosted-glass Acrylic tinted with the active color preset
        m_acrylicController.TintColor(winrt::Windows::UI::ColorHelper::FromArgb(255, p.tint.r, p.tint.g, p.tint.b));
        m_acrylicController.TintOpacity(0.38f);
        m_acrylicController.LuminosityOpacity(0.62f);
        m_acrylicController.FallbackColor(winrt::Windows::UI::ColorHelper::FromArgb(255, p.fallback.r, p.fallback.g, p.fallback.b));
    }

    if (m_brandOuterRing) {
        m_brandOuterRing.Stroke(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b)));
    }
    if (m_brandInnerDot) {
        m_brandInnerDot.Fill(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b)));
    }
    if (m_bgStatusBtn) {
        m_bgStatusBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(55, p.light.r, p.light.g, p.light.b)));
        m_bgStatusBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(95, p.light.r, p.light.g, p.light.b)));
    }
    for (auto& ic : m_themeIcons) {
        if (ic) {
            ic.Foreground(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b)));
        }
    }

    // Transparent Win11 titlebar caption buttons over the frosted acrylic glass
    if (m_appWindow && muw::AppWindowTitleBar::IsCustomizationSupported()) {
        auto tb = m_appWindow.TitleBar();
        tb.ExtendsContentIntoTitleBar(true);
        auto transparent = winrt::Microsoft::UI::Colors::Transparent();
        tb.ButtonBackgroundColor(transparent);
        tb.ButtonInactiveBackgroundColor(transparent);
        tb.ButtonForegroundColor(winrt::Windows::UI::ColorHelper::FromArgb(255, 225, 240, 255));
        tb.ButtonHoverBackgroundColor(winrt::Windows::UI::ColorHelper::FromArgb(60, p.light.r, p.light.g, p.light.b));
        tb.ButtonHoverForegroundColor(winrt::Microsoft::UI::Colors::White());
    }

    if (m_clickerView) m_clickerView->ApplyAccentPreset(m_config.safety.accentPreset);
    if (m_macroView) m_macroView->ApplyAccentPreset(m_config.safety.accentPreset);
    if (m_miniHud) m_miniHud->ApplyConfig(m_config.safety);
    UpdatePresetSwatchHighlights();

    // Force live WinUI 3 controls (ToggleSwitch, CheckBox, NavigationView, etc.) to rebind updated ThemeResources
    if (m_root) {
        m_root.RequestedTheme(mux::ElementTheme::Light);
        m_root.RequestedTheme(mux::ElementTheme::Dark);
    }
    // Refresh status pill with new theme color
    const EngineState curState = m_lastUiState;
    m_lastUiState = static_cast<EngineState>(-1);
    LiveStats dummy{};
    dummy.state = curState;
    UpdateTopStatus(dummy);
}

void MainWindow::ApplyAccentPreset(int32_t presetIdx) {
    m_config.safety.accentPreset = std::clamp(presetIdx, 0, kThemePresetCount - 1);
    UpdateBackdropAndChromeForTheme();
    SaveSession();
}

void MainWindow::UpdatePresetSwatchHighlights() {
    for (size_t i = 0; i < m_presetButtons.size(); ++i) {
        const bool selected = (static_cast<int32_t>(i) == m_config.safety.accentPreset);
        const auto& p = GetThemePalette(static_cast<int32_t>(i));
        auto& btn = m_presetButtons[i];
        btn.Background(muxm::SolidColorBrush(selected
            ? winrt::Windows::UI::ColorHelper::FromArgb(58, p.light.r, p.light.g, p.light.b)
            : winrt::Windows::UI::ColorHelper::FromArgb(14, 255, 255, 255)));
        btn.BorderBrush(muxm::SolidColorBrush(selected
            ? winrt::Windows::UI::ColorHelper::FromArgb(220, p.light.r, p.light.g, p.light.b)
            : winrt::Windows::UI::ColorHelper::FromArgb(24, 255, 255, 255)));
    }
}

void MainWindow::BuildUi() {
    // Transparent root so DesktopAcrylicController's blue frosted glass shines across the entire window
    m_root = muxc::Grid();
    m_root.Background(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::Transparent()));

    muxc::RowDefinition r0, r1, r2;
    r0.Height(mux::GridLengthHelper::Auto());
    r1.Height(mux::GridLengthHelper::Auto());
    r2.Height(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    m_root.RowDefinitions().Append(r0);
    m_root.RowDefinitions().Append(r1);
    m_root.RowDefinitions().Append(r2);

    BuildTitleBar(m_root);

    // Elevation warning bar (hidden unless target window runs elevated while app is unelevated)
    m_elevationWarning = muxc::InfoBar();
    m_elevationWarning.Severity(muxc::InfoBarSeverity::Warning);
    m_elevationWarning.Title(L"Run as Administrator");
    m_elevationWarning.Message(L"Target app runs as Admin. Relaunch Relay as Admin so clicks work.");
    m_elevationWarning.IsClosable(false);
    m_elevationWarning.IsOpen(false);
    m_elevationWarning.Margin({ 16, 4, 16, 0 });
    muxc::Grid::SetRow(m_elevationWarning, 1);
    m_root.Children().Append(m_elevationWarning);

    // Native WinUI 3 NavigationView (Top Fluent bar with animated selection indicator & Segoe Fluent Icons)
    m_navView = muxc::NavigationView();
    m_navView.PaneDisplayMode(muxc::NavigationViewPaneDisplayMode::Top);
    m_navView.IsBackButtonVisible(muxc::NavigationViewBackButtonVisible::Collapsed);
    m_navView.IsSettingsVisible(false);
    m_navView.Background(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::Transparent()));
    muxc::Grid::SetRow(m_navView, 2);

    muxc::NavigationViewItem clickerNav;
    clickerNav.Content(winrt::box_value(L"Auto Clicker"));
    clickerNav.Icon(MakeFluentIcon(L"\uE962", 15)); // Mouse
    clickerNav.Tag(winrt::box_value(L"clicker"));

    muxc::NavigationViewItem macroNav;
    macroNav.Content(winrt::box_value(L"Macro"));
    macroNav.Icon(MakeFluentIcon(L"\uE7C8", 15));
    macroNav.Tag(winrt::box_value(L"macro"));

    m_settingsNavItem = muxc::NavigationViewItem();
    m_settingsNavItem.Content(winrt::box_value(L"Settings"));
    m_settingsNavItem.Icon(MakeFluentIcon(L"\uE713", 15));
    m_settingsNavItem.Tag(winrt::box_value(L"settings"));

    m_navView.MenuItems().Append(clickerNav);
    m_navView.MenuItems().Append(macroNav);
    m_navView.MenuItems().Append(m_settingsNavItem);
    m_navView.SelectedItem(clickerNav);

    m_clickerView = std::make_unique<AutoClickerView>(
        m_config.clicker,
        m_dispatcher,
        [this]() {
            m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
            m_hotkeys.UpdateConfig(m_config.hotkeys, m_config.safety, m_config.clicker.triggerMode);
            SaveSession();
        },
        [this]() {
            if (m_clicker.IsRunning()) {
                m_clicker.Stop();
            } else {
                m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
                m_clicker.Start();
            }
        },
        [this](std::function<void(std::wstring)> onCapturedLabel) {
            m_hotkeys.BeginCaptureHotkey([this, onCapturedLabel](HotkeyBinding captured) {
                m_dispatcher.TryEnqueue([this, captured, onCapturedLabel]() {
                    m_config.hotkeys.clickerToggle = captured;
                    m_hotkeys.UpdateConfig(m_config.hotkeys, m_config.safety, m_config.clicker.triggerMode);
                    UpdateHotkeyBadges();
                    SaveSession();
                    if (onCapturedLabel) {
                        onCapturedLabel(FormatHotkey(captured));
                    }
                });
            });
        });

    // Lazy-construct MacroView and Settings panel only when the user opens those tabs.
    // Each view owns its own ScrollViewer so pinned action bars stay anchored at the bottom.
    m_tabHost = muxc::ContentPresenter();
    m_tabHost.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
    m_tabHost.VerticalAlignment(mux::VerticalAlignment::Stretch);
    winrt::Microsoft::UI::Xaml::Media::Animation::TransitionCollection transitions;
    winrt::Microsoft::UI::Xaml::Media::Animation::ContentThemeTransition contentTransition;
    contentTransition.VerticalOffset(10.0);
    transitions.Append(contentTransition);
    m_tabHost.ContentTransitions(transitions);
    m_tabHost.Content(m_clickerView->Root());

    m_navView.Content(m_tabHost);

    m_navView.SelectionChanged([this](auto&&, muxc::NavigationViewSelectionChangedEventArgs const& args) {
        if (auto item = args.SelectedItem().try_as<muxc::NavigationViewItem>()) {
            auto tag = winrt::unbox_value_or<winrt::hstring>(item.Tag(), L"clicker");
            if (tag == L"macro") {
                EnsureMacroView();
                m_tabHost.Content(m_macroView->Root());
            } else if (tag == L"settings") {
                EnsureSettingsPanel();
                m_tabHost.Content(m_settingsScroll);
            } else {
                m_tabHost.Content(m_clickerView->Root());
            }
        }
    });

    m_root.Children().Append(m_navView);
    m_window.Content(m_root);
}

void MainWindow::EnsureMacroView() {
    if (m_macroView) return;
    m_macroView = std::make_unique<MacroView>(
        m_macroDoc,
        m_config.macroFilters,
        m_dispatcher,
        [this]() {
            m_config.macroPlayback = m_macroDoc.playback;
            m_config.lastMacroName = m_macroDoc.name;
            SaveSession();
        },
        [this]() {
            if (m_macro.IsRecording()) {
                auto steps = m_macro.StopRecording();
                if (!steps.empty()) {
                    m_macroDoc.steps = std::move(steps);
                    if (m_macroView) m_macroView->SyncFromDocument();
                }
            } else {
                m_clicker.Stop();
                m_macro.StopPlayback();
                m_macroDoc.steps.clear();
                if (m_macroView) m_macroView->SyncFromDocument();
                m_macro.StartRecording(m_config.macroFilters);
            }
        },
        [this]() {
            if (m_macro.IsPlaying()) {
                m_macro.StopPlayback();
            } else {
                m_macro.StartPlayback(m_macroDoc, m_config.safety);
            }
        });
    m_macroView->SetHotkeyTexts(FormatHotkey(m_config.hotkeys.macroRecord), FormatHotkey(m_config.hotkeys.macroPlay));
    m_macroView->ApplyAccentPreset(m_config.safety.accentPreset);
}

void MainWindow::EnsureSettingsPanel() {
    if (m_settingsScroll) return;
    m_settingsPanel = muxc::StackPanel();
    m_settingsPanel.Spacing(14);
    BuildSharedSafetyExpanders(m_settingsPanel);
    m_settingsScroll = muxc::ScrollViewer();
    m_settingsScroll.Padding({ 20, 8, 20, 20 });
    m_settingsScroll.Content(m_settingsPanel);
    UpdateHotkeyBadges();
    RefreshProfileList();
    RefreshAfkWindowList();
    RefreshAfkMacroList();
    UpdateAfkActionControls();
}

void MainWindow::RefreshAfkMacroList() {
    if (!m_antiAfkMacroCombo) return;
    m_antiAfkMacroCombo.Items().Clear();
    m_antiAfkMacroCombo.Items().Append(winrt::box_value(L"Current Macro"));
    int selIdx = 0;
    const auto names = JsonStorage::ListMacros();
    for (size_t i = 0; i < names.size(); ++i) {
        m_antiAfkMacroCombo.Items().Append(winrt::box_value(names[i]));
        if (!m_config.safety.antiAfkMacroName.empty() && names[i] == m_config.safety.antiAfkMacroName) {
            selIdx = static_cast<int>(i) + 1;
        }
    }
    m_antiAfkMacroCombo.SelectedIndex(selIdx);
}

void MainWindow::UpdateAfkActionControls() {
    const auto act = m_config.safety.antiAfkAction;
    if (m_antiAfkKeyBtn) {
        m_antiAfkKeyBtn.Visibility(act == AntiAfkAction::KeyPress ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        if (!m_capturingAfkKey) {
            m_antiAfkKeyBtn.Content(winrt::box_value(
                L"Key: " + FormatHotkey(HotkeyBinding{ m_config.safety.antiAfkKeyVk, 0, false })));
        }
    }
    if (m_antiAfkMouseRow) {
        m_antiAfkMouseRow.Visibility(act == AntiAfkAction::MouseClick ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
    if (m_antiAfkPickPosBtn) {
        if (m_config.safety.antiAfkUsePos) {
            m_antiAfkPickPosBtn.Content(winrt::box_value(
                L"(" + std::to_wstring(m_config.safety.antiAfkX) + L", " + std::to_wstring(m_config.safety.antiAfkY) + L")"));
        } else {
            m_antiAfkPickPosBtn.Content(winrt::box_value(L"Pick position (center)"));
        }
    }
    if (m_antiAfkCenterBtn) {
        m_antiAfkCenterBtn.Visibility(m_config.safety.antiAfkUsePos ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
    if (m_antiAfkMacroCombo) {
        m_antiAfkMacroCombo.Visibility(act == AntiAfkAction::Macro ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
}

void MainWindow::RefreshAfkWindowList() {
    if (!m_targetWinCombo) return;
    m_targetWindows = WindowManager::EnumerateVisibleWindows(m_hwnd);
    m_targetWinCombo.Items().Clear();
    int matchIdx = -1;
    for (size_t i = 0; i < m_targetWindows.size(); ++i) {
        const auto& w = m_targetWindows[i];
        std::wstring label = w.title;
        if (!w.processName.empty()) label += L" [" + w.processName + L"]";
        m_targetWinCombo.Items().Append(winrt::box_value(label));
        if (w.hwnd == m_config.safety.targetHwnd ||
            (!m_config.safety.lockedWindowTitle.empty() && w.title == m_config.safety.lockedWindowTitle)) {
            matchIdx = static_cast<int>(i);
        }
    }
    if (matchIdx >= 0) m_targetWinCombo.SelectedIndex(matchIdx);
}

void MainWindow::SyncAntiAfkTimer() {
    if (m_antiAfkTimer) {
        m_antiAfkTimer.Stop();
        m_antiAfkTimer = nullptr;
    }
    if (!m_config.safety.antiAfkEnabled || m_config.safety.targetHwnd == 0) return;

    const int32_t sec = std::clamp(m_config.safety.antiAfkIntervalSec, 1, 3600);
    m_antiAfkTimer = m_dispatcher.CreateTimer();
    if (!m_antiAfkTimer) return;
    m_antiAfkTimer.Interval(std::chrono::seconds(sec));
    m_antiAfkTimer.IsRepeating(true);
    m_antiAfkTimer.Tick([this](auto&&, auto&&) {
        const SafetyConfig sc = m_config.safety;
        if (sc.targetHwnd == 0) return;
        void* rawHwnd = reinterpret_cast<void*>(static_cast<uintptr_t>(sc.targetHwnd));

        if (sc.antiAfkAction == AntiAfkAction::Macro) {
            if (m_macro.IsPlaying() || m_macro.IsRecording()) return;
            MacroDocument docToRun = m_macroDoc;
            if (!sc.antiAfkMacroName.empty()) {
                MacroDocument loaded;
                if (JsonStorage::LoadMacro(sc.antiAfkMacroName, loaded)) {
                    docToRun = std::move(loaded);
                }
            }
            if (docToRun.steps.empty()) return;
            docToRun.playback.repeatMode = RepeatMode::Count;
            docToRun.playback.loopCount = 1;
            SafetyConfig bgSafety = sc;
            bgSafety.backgroundWindowMode = true;
            bgSafety.windowLockEnabled = false;
            m_macro.StartPlayback(docToRun, bgSafety);
            return;
        }

        if (sc.antiAfkAction == AntiAfkAction::MouseClick) {
            std::thread([rawHwnd, sc]() {
                InputSender::PostMouseClick(rawHwnd, sc.antiAfkMouseButton, sc.antiAfkX, sc.antiAfkY, sc.antiAfkUsePos);
            }).detach();
            return;
        }

        // Default: KeyPress (zero-focus background pulse)
        const uint32_t vk = sc.antiAfkKeyVk != 0 ? sc.antiAfkKeyVk : VK_SPACE;
        std::thread([rawHwnd, vk]() {
            InputSender::SendAntiAfkPulse(rawHwnd, vk, false);
        }).detach();
    });
    m_antiAfkTimer.Start();
}

void MainWindow::BuildTitleBar(muxc::Grid& parent) {
    muxc::Grid topGrid;
    topGrid.Padding({ 18, 10, 148, 6 }); // Right padding reserves Win11 caption buttons
    topGrid.Background(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::Transparent()));
    muxc::Grid::SetRow(topGrid, 0);

    muxc::ColumnDefinition c0, c1, c2;
    c0.Width(mux::GridLengthHelper::Auto());
    c1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    c2.Width(mux::GridLengthHelper::Auto());
    topGrid.ColumnDefinitions().Append(c0);
    topGrid.ColumnDefinitions().Append(c1);
    topGrid.ColumnDefinitions().Append(c2);

    // Brand + Status Pill
    muxc::StackPanel left;
    left.Orientation(muxc::Orientation::Horizontal);
    left.Spacing(10);
    left.VerticalAlignment(mux::VerticalAlignment::Center);

    // Minimal geometric Relay ring mark (concentric ring + center dot)
    muxc::Grid brandMark;
    brandMark.Width(16);
    brandMark.Height(16);
    brandMark.VerticalAlignment(mux::VerticalAlignment::Center);

    m_brandOuterRing = winrt::Microsoft::UI::Xaml::Shapes::Ellipse();
    m_brandOuterRing.Width(16);
    m_brandOuterRing.Height(16);
    m_brandOuterRing.Stroke(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 76, 194, 255)));
    m_brandOuterRing.StrokeThickness(2.0);

    m_brandInnerDot = winrt::Microsoft::UI::Xaml::Shapes::Ellipse();
    m_brandInnerDot.Width(5);
    m_brandInnerDot.Height(5);
    m_brandInnerDot.Fill(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 155, 224, 255)));
    m_brandInnerDot.HorizontalAlignment(mux::HorizontalAlignment::Center);
    m_brandInnerDot.VerticalAlignment(mux::VerticalAlignment::Center);

    brandMark.Children().Append(m_brandOuterRing);
    brandMark.Children().Append(m_brandInnerDot);
    left.Children().Append(brandMark);

    muxc::TextBlock brand;
    brand.Text(L"Relay");
    brand.FontSize(15);
    brand.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    brand.VerticalAlignment(mux::VerticalAlignment::Center);
    left.Children().Append(brand);

    m_statusPill = muxc::Border();
    m_statusPill.CornerRadius({ 6, 6, 6, 6 });
    m_statusPill.Padding({ 8, 2, 8, 2 });
    m_statusPill.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(24, 255, 255, 255)));
    m_statusPill.VerticalAlignment(mux::VerticalAlignment::Center);

    m_statusText = muxc::TextBlock();
    m_statusText.Text(L"Idle");
    m_statusText.FontSize(11);
    m_statusText.Opacity(0.8);
    m_statusPill.Child(m_statusText);
    left.Children().Append(m_statusPill);

    // Clickable badge when Background Window or Keep-Active is armed
    m_bgStatusBtn = muxc::Button();
    m_bgStatusBtn.FontSize(11);
    m_bgStatusBtn.Padding({ 8, 2, 8, 2 });
    m_bgStatusBtn.CornerRadius({ 10, 10, 10, 10 });
    m_bgStatusBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(55, 56, 189, 248)));
    m_bgStatusBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(90, 56, 189, 248)));
    m_bgStatusBtn.Visibility(mux::Visibility::Collapsed);
    m_bgStatusBtn.Click([this](auto&&, auto&&) {
        if (m_navView && m_settingsNavItem) {
            m_navView.SelectedItem(m_settingsNavItem);
        }
    });
    left.Children().Append(m_bgStatusBtn);
    UpdateBgStatusBadge();
    muxc::Grid::SetColumn(left, 0);

    muxc::Grid dragArea;
    dragArea.Background(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::Transparent()));
    dragArea.VerticalAlignment(mux::VerticalAlignment::Stretch);
    muxc::Grid::SetColumn(dragArea, 1);

    // Right controls: Floating bar pill toggle
    muxc::StackPanel right;
    right.Orientation(muxc::Orientation::Horizontal);
    right.Spacing(8);
    right.VerticalAlignment(mux::VerticalAlignment::Center);

    m_miniHudToggle = muxcp::ToggleButton();
    muxc::StackPanel hudContent;
    hudContent.Orientation(muxc::Orientation::Horizontal);
    hudContent.Spacing(6);
    hudContent.Children().Append(MakeFluentIcon(L"\uE718", 12));
    muxc::TextBlock hudLbl;
    hudLbl.Text(L"Floating bar");
    hudLbl.FontSize(12);
    hudContent.Children().Append(hudLbl);
    m_miniHudToggle.Content(hudContent);
    m_miniHudToggle.CornerRadius({ 8, 8, 8, 8 });
    m_miniHudToggle.Padding({ 10, 4, 10, 4 });
    m_miniHudToggle.IsChecked(m_config.safety.miniHudEnabled);
    m_miniHudToggle.Click([this](auto&&, auto&&) {
        bool on = m_miniHudToggle.IsChecked().Value();
        m_config.safety.miniHudEnabled = on;
        if (on) {
            EnsureMiniHud();
            if (m_miniHud) m_miniHud->Show();
        } else if (m_miniHud) {
            m_miniHud->Hide();
        }
        m_tray.SetState(m_clicker.IsRunning(), on);
        SaveSession();
    });

    right.Children().Append(m_miniHudToggle);
    muxc::Grid::SetColumn(right, 2);

    topGrid.Children().Append(left);
    topGrid.Children().Append(dragArea);
    topGrid.Children().Append(right);

    parent.Children().Append(topGrid);
    m_window.SetTitleBar(dragArea);
}

void MainWindow::BuildSharedSafetyExpanders(muxc::StackPanel& parent) {
    m_themeIcons.clear();
    const auto& curPal = GetThemePalette(m_config.safety.accentPreset);
    auto makeExpHeader = [this, curPal](const wchar_t* glyph, const wchar_t* title) {
        muxc::StackPanel sp;
        sp.Orientation(muxc::Orientation::Horizontal);
        sp.Spacing(10);
        auto ic = MakeFluentIcon(glyph, 16);
        ic.Foreground(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, curPal.light.r, curPal.light.g, curPal.light.b)));
        m_themeIcons.push_back(ic);
        muxc::TextBlock tb;
        tb.Text(title);
        tb.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        sp.Children().Append(ic);
        sp.Children().Append(tb);
        return sp;
    };

    // 0. Appearance & Floating Bar (10 frosted-glass theme presets + HUD customization)
    {
        muxc::Expander appExp;
        appExp.Header(makeExpHeader(L"\uE790", L"Appearance & Floating Bar"));
        appExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        appExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
        appExp.CornerRadius({ 10, 10, 10, 10 });
        appExp.IsExpanded(true);

        muxc::StackPanel appBody;
        appBody.Spacing(12);

        muxc::TextBlock colorHdr;
        colorHdr.Text(L"Glass color theme");
        colorHdr.FontSize(12.5);
        colorHdr.Opacity(0.75);
        appBody.Children().Append(colorHdr);

        m_presetButtons.clear();
        m_presetButtons.reserve(kThemePresetCount);

        muxc::Grid swatchGrid;
        swatchGrid.ColumnSpacing(8);
        swatchGrid.RowSpacing(8);
        for (int c = 0; c < 5; ++c) {
            muxc::ColumnDefinition cd;
            cd.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
            swatchGrid.ColumnDefinitions().Append(cd);
        }
        muxc::RowDefinition sr0, sr1;
        sr0.Height(mux::GridLengthHelper::Auto());
        sr1.Height(mux::GridLengthHelper::Auto());
        swatchGrid.RowDefinitions().Append(sr0);
        swatchGrid.RowDefinitions().Append(sr1);

        for (int32_t i = 0; i < kThemePresetCount; ++i) {
            const auto& p = GetThemePalette(i);
            muxc::Button btn;
            btn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
            btn.Padding({ 8, 6, 8, 6 });
            btn.CornerRadius({ 8, 8, 8, 8 });
            btn.BorderThickness({ 1.5, 1.5, 1.5, 1.5 });

            muxc::StackPanel sp;
            sp.Orientation(muxc::Orientation::Horizontal);
            sp.Spacing(7);
            sp.VerticalAlignment(mux::VerticalAlignment::Center);

            winrt::Microsoft::UI::Xaml::Shapes::Ellipse dot;
            dot.Width(12);
            dot.Height(12);
            dot.Fill(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b)));
            dot.Stroke(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(90, 255, 255, 255)));
            dot.StrokeThickness(1.0);

            muxc::TextBlock lbl;
            lbl.Text(p.name);
            lbl.FontSize(12);
            lbl.VerticalAlignment(mux::VerticalAlignment::Center);

            sp.Children().Append(dot);
            sp.Children().Append(lbl);
            btn.Content(sp);
            btn.Click([this, i](auto&&, auto&&) { ApplyAccentPreset(i); });

            muxc::Grid::SetRow(btn, i / 5);
            muxc::Grid::SetColumn(btn, i % 5);
            swatchGrid.Children().Append(btn);
            m_presetButtons.push_back(btn);
        }
        appBody.Children().Append(swatchGrid);
        UpdatePresetSwatchHighlights();

        // Floating Bar customization row (Compact mode + item visibility)
        muxc::Border hudCard;
        hudCard.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(14, 255, 255, 255)));
        hudCard.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(20, 255, 255, 255)));
        hudCard.BorderThickness({ 1, 1, 1, 1 });
        hudCard.CornerRadius({ 8, 8, 8, 8 });
        hudCard.Padding({ 14, 10, 14, 10 });

        muxc::StackPanel hudStack;
        hudStack.Spacing(8);

        muxc::Grid compactGrid;
        muxc::ColumnDefinition hc0, hc1;
        hc0.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        hc1.Width(mux::GridLengthHelper::Auto());
        compactGrid.ColumnDefinitions().Append(hc0);
        compactGrid.ColumnDefinitions().Append(hc1);

        muxc::StackPanel compactText;
        compactText.VerticalAlignment(mux::VerticalAlignment::Center);
        muxc::TextBlock ct;
        ct.Text(L"Compact floating bar");
        ct.FontSize(13.5);
        muxc::TextBlock csub;
        csub.Text(L"Slimmer pill bar (drag anywhere on the bar to move it)");
        csub.FontSize(11.5);
        csub.Opacity(0.62);
        compactText.Children().Append(ct);
        compactText.Children().Append(csub);
        muxc::Grid::SetColumn(compactText, 0);

        muxc::ToggleSwitch compactToggle;
        compactToggle.OnContent(winrt::box_value(L"On"));
        compactToggle.OffContent(winrt::box_value(L"Off"));
        compactToggle.MinWidth(0);
        compactToggle.IsOn(m_config.safety.hudCompact);
        compactToggle.Toggled([this, compactToggle](auto&&, auto&&) {
            m_config.safety.hudCompact = compactToggle.IsOn();
            if (m_miniHud) m_miniHud->ApplyConfig(m_config.safety);
            SaveSession();
        });
        muxc::Grid::SetColumn(compactToggle, 1);
        compactGrid.Children().Append(compactText);
        compactGrid.Children().Append(compactToggle);
        hudStack.Children().Append(compactGrid);

        muxc::StackPanel itemsRow;
        itemsRow.Orientation(muxc::Orientation::Horizontal);
        itemsRow.Spacing(10);

        muxc::TextBlock itemsLbl;
        itemsLbl.Text(L"Show:");
        itemsLbl.FontSize(12);
        itemsLbl.Opacity(0.7);
        itemsLbl.VerticalAlignment(mux::VerticalAlignment::Center);
        itemsRow.Children().Append(itemsLbl);

        auto addHudCheck = [this](const wchar_t* label, bool& field) {
            muxc::CheckBox cb;
            cb.Content(winrt::box_value(label));
            cb.MinWidth(0);
            cb.Padding({ 4, 0, 4, 0 });
            cb.IsChecked(field);
            auto handler = [this, &field, cb](auto&&, auto&&) {
                field = cb.IsChecked() && cb.IsChecked().Value();
                if (m_miniHud) m_miniHud->ApplyConfig(m_config.safety);
                SaveSession();
            };
            cb.Checked(handler);
            cb.Unchecked(handler);
            return cb;
        };

        itemsRow.Children().Append(addHudCheck(L"Status", m_config.safety.hudShowStatus));
        itemsRow.Children().Append(addHudCheck(L"Clicks", m_config.safety.hudShowClicks));
        itemsRow.Children().Append(addHudCheck(L"CPS", m_config.safety.hudShowCps));
        itemsRow.Children().Append(addHudCheck(L"Start/Stop", m_config.safety.hudShowStartStop));
        itemsRow.Children().Append(addHudCheck(L"Rec", m_config.safety.hudShowRecord));
        itemsRow.Children().Append(addHudCheck(L"Open", m_config.safety.hudShowOpen));
        hudStack.Children().Append(itemsRow);

        hudCard.Child(hudStack);
        appBody.Children().Append(hudCard);

        appExp.Content(appBody);
        parent.Children().Append(appExp);
    }

    // 1. Global Hotkeys (collapsed by default so Appearance & Background fit cleanly)
    muxc::Expander hkExp;
    hkExp.Header(makeExpHeader(L"\uE765", L"Global Hotkeys"));
    hkExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
    hkExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
    hkExp.CornerRadius({ 10, 10, 10, 10 });
    hkExp.IsExpanded(false);

    // 2x2 grid so all 4 hotkey buttons fit cleanly without clipping
    muxc::Grid hkGrid;
    hkGrid.ColumnSpacing(12);
    hkGrid.RowSpacing(10);
    muxc::ColumnDefinition hc0, hc1;
    hc0.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    hc1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    hkGrid.ColumnDefinitions().Append(hc0);
    hkGrid.ColumnDefinitions().Append(hc1);
    muxc::RowDefinition hr0, hr1;
    hr0.Height(mux::GridLengthHelper::Auto());
    hr1.Height(mux::GridLengthHelper::Auto());
    hkGrid.RowDefinitions().Append(hr0);
    hkGrid.RowDefinitions().Append(hr1);

    auto makeHkBtn = [this](const wchar_t* label, HotkeyBinding& target, muxc::Button& outBtn) {
        muxc::StackPanel col;
        col.Spacing(4);
        muxc::TextBlock lbl;
        lbl.Text(label);
        lbl.FontSize(12);
        lbl.Opacity(0.75);

        outBtn = muxc::Button();
        outBtn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        outBtn.Click([this, &target, &outBtn](auto&&, auto&&) {
            outBtn.Content(winrt::box_value(L"Press key/mouse..."));
            m_hotkeys.BeginCaptureHotkey([this, &target](HotkeyBinding captured) {
                m_dispatcher.TryEnqueue([this, &target, captured]() {
                    target = captured;
                    m_hotkeys.UpdateConfig(m_config.hotkeys, m_config.safety, m_config.clicker.triggerMode);
                    UpdateHotkeyBadges();
                    SaveSession();
                });
            });
        });

        col.Children().Append(lbl);
        col.Children().Append(outBtn);
        return col;
    };

    auto hk0 = makeHkBtn(L"Start / Stop Clicker", m_config.hotkeys.clickerToggle, m_hkClickerBtn);
    muxc::Grid::SetRow(hk0, 0); muxc::Grid::SetColumn(hk0, 0);
    auto hk1 = makeHkBtn(L"Macro Record", m_config.hotkeys.macroRecord, m_hkRecordBtn);
    muxc::Grid::SetRow(hk1, 0); muxc::Grid::SetColumn(hk1, 1);
    auto hk2 = makeHkBtn(L"Macro Play / Stop", m_config.hotkeys.macroPlay, m_hkPlayBtn);
    muxc::Grid::SetRow(hk2, 1); muxc::Grid::SetColumn(hk2, 0);
    auto hk3 = makeHkBtn(L"Emergency Stop", m_config.hotkeys.emergencyStop, m_hkStopBtn);
    muxc::Grid::SetRow(hk3, 1); muxc::Grid::SetColumn(hk3, 1);

    hkGrid.Children().Append(hk0);
    hkGrid.Children().Append(hk1);
    hkGrid.Children().Append(hk2);
    hkGrid.Children().Append(hk3);

    hkExp.Content(hkGrid);
    parent.Children().Append(hkExp);

    // 2. Auto Clicker Profiles (collapsed by default; Macro has its own library)
    muxc::Expander profExp;
    profExp.Header(makeExpHeader(L"\uE74E", L"Auto Clicker Profiles"));
    profExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
    profExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
    profExp.CornerRadius({ 10, 10, 10, 10 });
    profExp.IsExpanded(false);

    muxc::StackPanel profBody;
    profBody.Spacing(10);

    muxc::TextBlock profScope;
    profScope.Text(L"Saves Auto Clicker speed, button, repeat, target & hotkeys. Macros are saved separately in the Macro tab.");
    profScope.FontSize(11.5);
    profScope.Opacity(0.65);
    profScope.TextWrapping(mux::TextWrapping::Wrap);
    profBody.Children().Append(profScope);

    // Row 1: Name + Save
    muxc::StackPanel saveRow;
    saveRow.Orientation(muxc::Orientation::Horizontal);
    saveRow.Spacing(8);

    m_profileNameBox = muxc::TextBox();
    m_profileNameBox.PlaceholderText(L"Profile name...");
    m_profileNameBox.Width(340);

    muxc::Button saveProfBtn;
    saveProfBtn.Content(winrt::box_value(L"Save"));
    saveProfBtn.Click([this](auto&&, auto&&) {
        std::wstring name = m_profileNameBox.Text().c_str();
        if (name.empty()) return;
        bool ok = JsonStorage::SaveProfile(name, m_config);
        RefreshProfileList();
        if (m_profileStatus) {
            m_profileStatus.Text(ok ? (L"Saved \"" + name + L"\".") : L"Save failed.");
        }
    });

    saveRow.Children().Append(m_profileNameBox);
    saveRow.Children().Append(saveProfBtn);
    profBody.Children().Append(saveRow);

    // Row 2: Saved list + Load + Delete
    muxc::StackPanel loadRow;
    loadRow.Orientation(muxc::Orientation::Horizontal);
    loadRow.Spacing(8);

    m_profileCombo = muxc::ComboBox();
    m_profileCombo.PlaceholderText(L"Select saved profile...");
    m_profileCombo.Width(340);

    muxc::Button loadProfBtn;
    loadProfBtn.Content(winrt::box_value(L"Load"));
    loadProfBtn.Click([this](auto&&, auto&&) {
        auto sel = m_profileCombo.SelectedItem().try_as<winrt::hstring>();
        if (!sel) return;
        std::wstring name = sel->c_str();
        AppConfig loaded;
        if (JsonStorage::LoadProfile(name, loaded)) {
            m_config.clicker = loaded.clicker;
            m_config.hotkeys = loaded.hotkeys;
            m_clickerView->SyncFromConfig();
            m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
            m_hotkeys.UpdateConfig(m_config.hotkeys, m_config.safety, m_config.clicker.triggerMode);
            UpdateHotkeyBadges();
            SaveSession();
            if (m_profileStatus) m_profileStatus.Text(L"Loaded \"" + name + L"\".");
        } else if (m_profileStatus) {
            m_profileStatus.Text(L"Nothing found for \"" + name + L"\".");
        }
    });

    muxc::Button delProfBtn;
    delProfBtn.Content(winrt::box_value(L"Delete"));
    delProfBtn.Click([this](auto&&, auto&&) {
        auto sel = m_profileCombo.SelectedItem().try_as<winrt::hstring>();
        if (!sel) return;
        std::wstring name = sel->c_str();
        JsonStorage::DeleteProfile(name);
        RefreshProfileList();
        if (m_profileStatus) m_profileStatus.Text(L"Deleted \"" + name + L"\".");
    });

    loadRow.Children().Append(m_profileCombo);
    loadRow.Children().Append(loadProfBtn);
    loadRow.Children().Append(delProfBtn);
    profBody.Children().Append(loadRow);

    m_profileStatus = muxc::TextBlock();
    m_profileStatus.FontSize(12);
    m_profileStatus.Opacity(0.65);
    profBody.Children().Append(m_profileStatus);

    profExp.Content(profBody);
    parent.Children().Append(profExp);

    // 3. Background Window & Keep-Active
    muxc::Expander afkExp;
    afkExp.Header(makeExpHeader(L"\uE7FC", L"Background Window & Keep-Active"));
    afkExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
    afkExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
    afkExp.CornerRadius({ 10, 10, 10, 10 });
    afkExp.IsExpanded(m_config.safety.backgroundWindowMode || m_config.safety.antiAfkEnabled);

    muxc::StackPanel afkBody;
    afkBody.Spacing(10);

    muxc::StackPanel winRow;
    winRow.Orientation(muxc::Orientation::Horizontal);
    winRow.Spacing(8);

    m_targetWinCombo = muxc::ComboBox();
    m_targetWinCombo.PlaceholderText(L"Choose a window...");
    m_targetWinCombo.Width(460);
    m_targetWinCombo.SelectionChanged([this](auto&&, auto&&) {
        int idx = m_targetWinCombo.SelectedIndex();
        if (idx >= 0 && idx < static_cast<int>(m_targetWindows.size())) {
            const auto& w = m_targetWindows[static_cast<size_t>(idx)];
            m_config.safety.targetHwnd = w.hwnd;
            m_config.safety.lockedWindowTitle = w.title;
            m_config.safety.lockedProcessName = w.processName;
            m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
            SyncAntiAfkTimer();
            UpdateBgStatusBadge();
            SaveSession();
        }
    });

    muxc::Button refWinBtn;
    refWinBtn.Content(winrt::box_value(L"Refresh"));
    refWinBtn.Click([this](auto&&, auto&&) { RefreshAfkWindowList(); });

    winRow.Children().Append(m_targetWinCombo);
    winRow.Children().Append(refWinBtn);
    afkBody.Children().Append(winRow);

    // Consistent right-aligned toggle rows (matches Human-like timing in Auto Clicker & Macro)
    auto makeToggleRow = [](const wchar_t* title, const wchar_t* subtitle, muxc::ToggleSwitch& toggle) {
        muxc::Border card;
        card.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(14, 255, 255, 255)));
        card.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(20, 255, 255, 255)));
        card.BorderThickness({ 1, 1, 1, 1 });
        card.CornerRadius({ 8, 8, 8, 8 });
        card.Padding({ 14, 10, 14, 10 });

        muxc::Grid g;
        muxc::ColumnDefinition c0, c1;
        c0.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        c1.Width(mux::GridLengthHelper::Auto());
        g.ColumnDefinitions().Append(c0);
        g.ColumnDefinitions().Append(c1);

        muxc::StackPanel textCol;
        textCol.VerticalAlignment(mux::VerticalAlignment::Center);
        textCol.Spacing(1);
        muxc::TextBlock t;
        t.Text(title);
        t.FontSize(13.5);
        muxc::TextBlock sub;
        sub.Text(subtitle);
        sub.FontSize(11.5);
        sub.Opacity(0.62);
        textCol.Children().Append(t);
        textCol.Children().Append(sub);
        muxc::Grid::SetColumn(textCol, 0);

        toggle.OnContent(winrt::box_value(L"On"));
        toggle.OffContent(winrt::box_value(L"Off"));
        toggle.MinWidth(0);
        toggle.VerticalAlignment(mux::VerticalAlignment::Center);
        toggle.Margin({ 12, 0, 0, 0 });
        muxc::Grid::SetColumn(toggle, 1);

        g.Children().Append(textCol);
        g.Children().Append(toggle);
        card.Child(g);
        return card;
    };

    m_bgModeToggle = muxc::ToggleSwitch();
    m_bgModeToggle.IsOn(m_config.safety.backgroundWindowMode);
    m_bgModeToggle.Toggled([this](auto&&, auto&&) {
        m_config.safety.backgroundWindowMode = m_bgModeToggle.IsOn();
        m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
        UpdateBgStatusBadge();
        SaveSession();
    });
    afkBody.Children().Append(makeToggleRow(
        L"Click in background",
        L"Posts clicks directly to the target window without moving your mouse or stealing focus",
        m_bgModeToggle));

    m_antiAfkToggle = muxc::ToggleSwitch();
    m_antiAfkToggle.IsOn(m_config.safety.antiAfkEnabled);
    m_antiAfkToggle.Toggled([this](auto&&, auto&&) {
        bool on = m_antiAfkToggle.IsOn();
        m_config.safety.antiAfkEnabled = on;
        if (m_afkTimingRow) {
            m_afkTimingRow.Visibility(on ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        }
        SyncAntiAfkTimer();
        UpdateBgStatusBadge();
        SaveSession();
    });
    afkBody.Children().Append(makeToggleRow(
        L"Keep window active",
        L"Sends zero-focus activity pulses to prevent idle timeouts while you use other apps",
        m_antiAfkToggle));

    m_afkTimingRow = muxc::StackPanel();
    m_afkTimingRow.Spacing(10);
    m_afkTimingRow.Visibility(m_config.safety.antiAfkEnabled ? mux::Visibility::Visible : mux::Visibility::Collapsed);

    muxc::StackPanel afkControlsRow;
    afkControlsRow.Orientation(muxc::Orientation::Horizontal);
    afkControlsRow.Spacing(12);
    afkControlsRow.VerticalAlignment(mux::VerticalAlignment::Bottom);

    m_antiAfkSecBox = muxc::NumberBox();
    m_antiAfkSecBox.Header(winrt::box_value(L"Every (seconds)"));
    m_antiAfkSecBox.Minimum(1);
    m_antiAfkSecBox.Maximum(3600);
    m_antiAfkSecBox.Width(120);
    m_antiAfkSecBox.NumberFormatter(MakeDotDecimalFormatter());
    m_antiAfkSecBox.Value(std::clamp(static_cast<double>(m_config.safety.antiAfkIntervalSec), 1.0, 3600.0));
    m_antiAfkSecBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (std::isnan(args.NewValue())) return;
        m_config.safety.antiAfkIntervalSec = std::clamp(static_cast<int32_t>(std::llround(args.NewValue())), 1, 3600);
        SyncAntiAfkTimer();
        SaveSession();
    });

    m_antiAfkActionCombo = muxc::ComboBox();
    m_antiAfkActionCombo.Header(winrt::box_value(L"Action"));
    m_antiAfkActionCombo.Width(136);
    m_antiAfkActionCombo.Items().Append(winrt::box_value(L"Key press"));
    m_antiAfkActionCombo.Items().Append(winrt::box_value(L"Mouse click"));
    m_antiAfkActionCombo.Items().Append(winrt::box_value(L"Run macro"));
    m_antiAfkActionCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.safety.antiAfkAction), 0, 2));
    m_antiAfkActionCombo.SelectionChanged([this](auto&&, auto&&) {
        int idx = m_antiAfkActionCombo.SelectedIndex();
        if (idx < 0 || idx > 2) return;
        m_config.safety.antiAfkAction = static_cast<AntiAfkAction>(idx);
        if (m_config.safety.antiAfkAction == AntiAfkAction::Macro) {
            RefreshAfkMacroList();
        }
        UpdateAfkActionControls();
        SaveSession();
    });

    // Key press picker button
    m_antiAfkKeyBtn = muxc::Button();
    m_antiAfkKeyBtn.VerticalAlignment(mux::VerticalAlignment::Bottom);
    m_antiAfkKeyBtn.Padding({ 12, 6, 12, 6 });
    m_antiAfkKeyBtn.CornerRadius({ 6, 6, 6, 6 });
    m_antiAfkKeyBtn.Click([this](auto&&, auto&&) {
        m_capturingAfkKey = true;
        m_antiAfkKeyBtn.Content(winrt::box_value(L"Press any key..."));
        m_antiAfkKeyBtn.Focus(mux::FocusState::Programmatic);
    });
    m_antiAfkKeyBtn.PreviewKeyDown([this](auto&&, mux::Input::KeyRoutedEventArgs const& args) {
        if (!m_capturingAfkKey) return;
        args.Handled(true);
        uint32_t vk = static_cast<uint32_t>(args.Key());
        m_capturingAfkKey = false;
        if (vk != VK_ESCAPE && vk != 0) {
            m_config.safety.antiAfkKeyVk = vk;
            SaveSession();
        }
        UpdateAfkActionControls();
    });
    m_antiAfkKeyBtn.LostFocus([this](auto&&, auto&&) {
        if (m_capturingAfkKey) {
            m_capturingAfkKey = false;
            UpdateAfkActionControls();
        }
    });

    // Mouse click controls (button + optional picked position)
    m_antiAfkMouseRow = muxc::StackPanel();
    m_antiAfkMouseRow.Orientation(muxc::Orientation::Horizontal);
    m_antiAfkMouseRow.Spacing(8);
    m_antiAfkMouseRow.VerticalAlignment(mux::VerticalAlignment::Bottom);

    m_antiAfkMouseBtnCombo = muxc::ComboBox();
    m_antiAfkMouseBtnCombo.Header(winrt::box_value(L"Button"));
    m_antiAfkMouseBtnCombo.Width(116);
    for (auto s : { L"Left", L"Right", L"Middle", L"Side Back", L"Side Forward" }) {
        m_antiAfkMouseBtnCombo.Items().Append(winrt::box_value(s));
    }
    m_antiAfkMouseBtnCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.safety.antiAfkMouseButton), 0, 4));
    m_antiAfkMouseBtnCombo.SelectionChanged([this](auto&&, auto&&) {
        int idx = m_antiAfkMouseBtnCombo.SelectedIndex();
        if (idx < 0 || idx > 4) return;
        m_config.safety.antiAfkMouseButton = static_cast<MouseButton>(idx);
        SaveSession();
    });

    m_antiAfkPickPosBtn = muxc::Button();
    m_antiAfkPickPosBtn.VerticalAlignment(mux::VerticalAlignment::Bottom);
    m_antiAfkPickPosBtn.Padding({ 10, 6, 10, 6 });
    m_antiAfkPickPosBtn.CornerRadius({ 6, 6, 6, 6 });
    m_antiAfkPickPosBtn.Click([this](auto&&, auto&&) {
        auto alive = m_alive;
        PointPickerOverlay::PickPointAsync([this, alive](std::optional<std::pair<int32_t, int32_t>> pt) {
            if (!pt) return;
            m_dispatcher.TryEnqueue([this, alive, pt]() {
                if (!*alive) return;
                m_config.safety.antiAfkUsePos = true;
                m_config.safety.antiAfkX = pt->first;
                m_config.safety.antiAfkY = pt->second;
                UpdateAfkActionControls();
                SaveSession();
            });
        });
    });

    m_antiAfkCenterBtn = muxc::Button();
    m_antiAfkCenterBtn.Content(winrt::box_value(L"Center"));
    m_antiAfkCenterBtn.VerticalAlignment(mux::VerticalAlignment::Bottom);
    m_antiAfkCenterBtn.Padding({ 8, 6, 8, 6 });
    m_antiAfkCenterBtn.CornerRadius({ 6, 6, 6, 6 });
    m_antiAfkCenterBtn.Click([this](auto&&, auto&&) {
        m_config.safety.antiAfkUsePos = false;
        UpdateAfkActionControls();
        SaveSession();
    });

    m_antiAfkMouseRow.Children().Append(m_antiAfkMouseBtnCombo);
    m_antiAfkMouseRow.Children().Append(m_antiAfkPickPosBtn);
    m_antiAfkMouseRow.Children().Append(m_antiAfkCenterBtn);

    // Macro selector combo
    m_antiAfkMacroCombo = muxc::ComboBox();
    m_antiAfkMacroCombo.Header(winrt::box_value(L"Macro to run"));
    m_antiAfkMacroCombo.Width(200);
    m_antiAfkMacroCombo.SelectionChanged([this](auto&&, auto&&) {
        int idx = m_antiAfkMacroCombo.SelectedIndex();
        if (idx <= 0) {
            m_config.safety.antiAfkMacroName.clear();
        } else if (auto sel = m_antiAfkMacroCombo.SelectedItem().try_as<winrt::hstring>()) {
            m_config.safety.antiAfkMacroName = sel->c_str();
        }
        SaveSession();
    });

    afkControlsRow.Children().Append(m_antiAfkSecBox);
    afkControlsRow.Children().Append(m_antiAfkActionCombo);
    afkControlsRow.Children().Append(m_antiAfkKeyBtn);
    afkControlsRow.Children().Append(m_antiAfkMouseRow);
    afkControlsRow.Children().Append(m_antiAfkMacroCombo);
    m_afkTimingRow.Children().Append(afkControlsRow);

    muxc::TextBlock zeroFocusBadge;
    zeroFocusBadge.Text(L"Zero-focus mode: sends your chosen key, click, or macro directly to the target window without stealing focus.");
    zeroFocusBadge.FontSize(11.5);
    zeroFocusBadge.Opacity(0.72);
    zeroFocusBadge.TextWrapping(mux::TextWrapping::Wrap);
    m_afkTimingRow.Children().Append(zeroFocusBadge);

    afkBody.Children().Append(m_afkTimingRow);

    muxc::TextBlock afkNote;
    afkNote.Text(L"Click in background posts high-speed clicks directly to the target window without moving your mouse or stealing focus. Keep window active sends zero-focus activity pulses while you watch videos or use other apps.");
    afkNote.FontSize(11);
    afkNote.Opacity(0.65);
    afkNote.TextWrapping(mux::TextWrapping::Wrap);
    afkBody.Children().Append(afkNote);

    afkExp.Content(afkBody);
    parent.Children().Append(afkExp);
}

void MainWindow::EnsureMiniHud() {
    if (m_miniHud) return;
    m_miniHud = std::make_unique<MiniHudWindow>(MiniHudWindow::Callbacks{
        [this]() {
            if (m_clicker.IsRunning()) m_clicker.Stop();
            else {
                m_macro.StopPlayback();
                m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
                m_clicker.Start();
            }
        },
        [this]() {
            if (m_macro.IsRecording()) {
                auto steps = m_macro.StopRecording();
                if (!steps.empty()) {
                    m_macroDoc.steps = std::move(steps);
                    if (m_macroView) m_macroView->SyncFromDocument();
                }
            } else {
                m_clicker.Stop();
                m_macro.StopPlayback();
                m_macroDoc.steps.clear();
                if (m_macroView) m_macroView->SyncFromDocument();
                m_macro.StartRecording(m_config.macroFilters);
            }
        },
        [this]() { EmergencyStopAll(); },
        [this]() {
            if (m_hwnd) {
                ShowWindow(m_hwnd, SW_SHOW);
                ShowWindow(m_hwnd, SW_RESTORE);
                SetForegroundWindow(m_hwnd);
            }
        }
    });
    m_macro.SetSelfWindows(m_hwnd, m_miniHud->GetHwnd());
    m_miniHud->SetHotkeyText(FormatHotkey(m_config.hotkeys.clickerToggle));
    m_miniHud->ApplyConfig(m_config.safety);
    ApplyTheme(m_config.safety.themeMode);
}

void MainWindow::WireEnginesAndHotkeys() {
    m_macro.SetSelfWindows(m_hwnd, nullptr);
    m_clicker.UpdateConfig(m_config.clicker, m_config.safety);

    m_clicker.SetStatsCallback([this](LiveStats stats) {
        {
            std::lock_guard<std::mutex> lock(m_pendingStatsMutex);
            m_pendingStats = stats;
        }
        // Coalesce: never queue more than 1 pending UI update on the DispatcherQueue
        if (m_statsUiPending.exchange(true, std::memory_order_acq_rel)) {
            return;
        }
        m_dispatcher.TryEnqueue([this]() {
            m_statsUiPending.store(false, std::memory_order_release);
            LiveStats latest{};
            {
                std::lock_guard<std::mutex> lock(m_pendingStatsMutex);
                latest = m_pendingStats;
            }
            UpdateTopStatus(latest);
            if (m_clickerView && m_hwnd && IsWindowVisible(m_hwnd)) {
                m_clickerView->UpdateLiveStats(latest);
            }
            if (m_miniHud && m_miniHud->IsVisible()) {
                m_miniHud->UpdateStats(latest);
            }
            const bool running = (latest.state == EngineState::Clicking);
            const bool hudVis = (m_miniHud && m_miniHud->IsVisible());
            if (running != m_lastTrayRunning || hudVis != m_lastTrayHudVisible) {
                m_lastTrayRunning = running;
                m_lastTrayHudVisible = hudVis;
                m_tray.SetState(running, hudVis);
            }
        });
    });

    m_macro.SetStatsCallback([this](LiveStats stats) {
        m_dispatcher.TryEnqueue([this, stats]() {
            UpdateTopStatus(stats);
            if (m_macroView) m_macroView->UpdateLiveStats(stats);
            if (m_miniHud) m_miniHud->UpdateStats(stats);
        });
    });

    m_macro.SetStepRecordedCallback([this](const MacroStep& step) {
        m_dispatcher.TryEnqueue([this, step]() {
            m_macroDoc.steps.push_back(step);
            if (m_macroView) m_macroView->AppendRecordedStep(step);
        });
    });

    m_hotkeys.UpdateConfig(m_config.hotkeys, m_config.safety, m_config.clicker.triggerMode);
    m_hotkeys.Start(HotkeyManager::Callbacks{
        [this]() {
            // Instant lock-free stop directly on the high-priority hook thread (never waits for UI queue!)
            if (m_clicker.IsRunning()) {
                m_clicker.RequestStopFast();
                m_dispatcher.TryEnqueue([this]() { m_clicker.Stop(); });
                return;
            }
            m_dispatcher.TryEnqueue([this]() {
                if (m_clicker.IsRunning()) m_clicker.Stop();
                else {
                    m_macro.StopPlayback();
                    m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
                    m_clicker.Start();
                }
            });
        },
        [this](bool down) {
            if (!down) m_clicker.RequestStopFast();
            m_clicker.SetHoldActive(down);
        },
        [this]() {
            m_dispatcher.TryEnqueue([this]() {
                if (m_macro.IsRecording()) {
                    auto steps = m_macro.StopRecording();
                    if (!steps.empty()) {
                        m_macroDoc.steps = std::move(steps);
                        if (m_macroView) m_macroView->SyncFromDocument();
                    }
                } else {
                    m_clicker.Stop();
                    m_macro.StopPlayback();
                    m_macroDoc.steps.clear();
                    if (m_macroView) m_macroView->SyncFromDocument();
                    m_macro.StartRecording(m_config.macroFilters);
                }
            });
        },
        [this]() {
            if (m_macro.IsPlaying()) {
                m_macro.RequestStopFast();
                m_dispatcher.TryEnqueue([this]() { m_macro.StopPlayback(); });
                return;
            }
            m_dispatcher.TryEnqueue([this]() {
                if (m_macro.IsPlaying()) m_macro.StopPlayback();
                else {
                    m_macro.StartPlayback(m_macroDoc, m_config.safety);
                }
            });
        },
        [this]() {
            m_clicker.RequestStopFast();
            m_macro.RequestStopFast();
            m_dispatcher.TryEnqueue([this]() { EmergencyStopAll(); });
        },
        [this]() {
            m_clicker.RequestStopFast();
            m_macro.RequestStopFast();
            m_dispatcher.TryEnqueue([this]() { EmergencyStopAll(); });
        }
    });

    m_tray.Create(L"Relay", TrayIcon::Callbacks{
        [this]() {
            m_dispatcher.TryEnqueue([this]() {
                if (!m_hwnd) return;
                if (IsWindowVisible(m_hwnd)) {
                    ShowWindow(m_hwnd, SW_HIDE);
                } else {
                    ShowWindow(m_hwnd, SW_SHOW);
                    ShowWindow(m_hwnd, SW_RESTORE);
                    SetForegroundWindow(m_hwnd);
                }
            });
        },
        [this]() {
            m_dispatcher.TryEnqueue([this]() {
                if (m_clicker.IsRunning()) m_clicker.Stop();
                else {
                    m_clicker.UpdateConfig(m_config.clicker, m_config.safety);
                    m_clicker.Start();
                }
            });
        },
        [this]() {
            m_dispatcher.TryEnqueue([this]() {
                bool next = !(m_miniHud && m_miniHud->IsVisible());
                if (next) {
                    EnsureMiniHud();
                    if (m_miniHud) m_miniHud->Show();
                } else if (m_miniHud) {
                    m_miniHud->Hide();
                }
                m_miniHudToggle.IsChecked(next);
                m_config.safety.miniHudEnabled = next;
                SaveSession();
            });
        },
        [this]() {
            m_dispatcher.TryEnqueue([this]() {
                m_closing = true;
                m_window.Close();
            });
        }
    });
}

void MainWindow::ApplyTheme(int32_t) {
    m_config.safety.themeMode = 1;
    if (m_root) m_root.RequestedTheme(mux::ElementTheme::Dark);
    if (m_miniHud) m_miniHud->SetTheme(mux::ElementTheme::Dark);
    UpdateBackdropAndChromeForTheme();
}

void MainWindow::RefreshProfileList() {
    if (!m_profileCombo) return;
    m_profileCombo.Items().Clear();
    for (const auto& name : JsonStorage::ListProfiles()) {
        m_profileCombo.Items().Append(winrt::box_value(name));
    }
}

void MainWindow::UpdateBgStatusBadge() {
    if (!m_bgStatusBtn) return;
    const bool bg = m_config.safety.backgroundWindowMode;
    const bool ka = m_config.safety.antiAfkEnabled;
    if (!bg && !ka) {
        m_bgStatusBtn.Visibility(mux::Visibility::Collapsed);
        return;
    }
    std::wstring label;
    if (bg && ka) label = L"Bg + Active";
    else if (bg) label = L"Background";
    else label = L"Keep-Active";

    if (!m_config.safety.lockedProcessName.empty()) {
        std::wstring proc = m_config.safety.lockedProcessName;
        if (proc.size() > 14) proc = proc.substr(0, 13) + L"\u2026";
        label += L": " + proc;
    }
    m_bgStatusBtn.Content(winrt::box_value(label));
    m_bgStatusBtn.Visibility(mux::Visibility::Visible);
}

void MainWindow::UpdateTopStatus(const LiveStats& stats) {
    if (stats.state == m_lastUiState) {
        return; // Avoid reallocating WinRT brushes every frame when state is unchanged
    }
    m_lastUiState = stats.state;
    m_statusText.Text(ToString(stats.state));
    const auto& p = GetThemePalette(m_config.safety.accentPreset);
    switch (stats.state) {
        case EngineState::Clicking:
        case EngineState::PlayingMacro:
            m_statusPill.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(145, p.accent.r, p.accent.g, p.accent.b)));
            m_statusText.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
            break;
        case EngineState::Recording:
            m_statusPill.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(125, 220, 38, 38)));
            m_statusText.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
            break;
        case EngineState::PausedFocus:
        case EngineState::Countdown:
            m_statusPill.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(120, 217, 119, 6)));
            m_statusText.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
            break;
        default:
            m_statusPill.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(52, p.light.r, p.light.g, p.light.b)));
            m_statusText.ClearValue(muxc::TextBlock::ForegroundProperty());
            break;
    }

    if (stats.targetElevatedWarning) {
        m_elevationWarning.IsOpen(true);
    } else if (!m_config.safety.windowLockEnabled) {
        m_elevationWarning.IsOpen(false);
    }
}

void MainWindow::UpdateHotkeyBadges() {
    const std::wstring clickerKey = FormatHotkey(m_config.hotkeys.clickerToggle);
    m_macro.SetRecordHotkeyVk(m_config.hotkeys.macroRecord.isMouseButton ? 0u : m_config.hotkeys.macroRecord.vkCode);
    if (m_clickerView) m_clickerView->SetStartStopHotkeyText(clickerKey);
    if (m_macroView) {
        m_macroView->SetHotkeyTexts(FormatHotkey(m_config.hotkeys.macroRecord), FormatHotkey(m_config.hotkeys.macroPlay));
    }
    if (m_miniHud) m_miniHud->SetHotkeyText(clickerKey);
    if (m_hkClickerBtn) m_hkClickerBtn.Content(winrt::box_value(clickerKey));
    if (m_hkRecordBtn) m_hkRecordBtn.Content(winrt::box_value(FormatHotkey(m_config.hotkeys.macroRecord)));
    if (m_hkPlayBtn) m_hkPlayBtn.Content(winrt::box_value(FormatHotkey(m_config.hotkeys.macroPlay)));
    if (m_hkStopBtn) m_hkStopBtn.Content(winrt::box_value(FormatHotkey(m_config.hotkeys.emergencyStop)));
}

void MainWindow::SaveSession() {
    JsonStorage::SaveSession(m_config);
}

void MainWindow::EmergencyStopAll() {
    m_clicker.Stop();
    m_macro.StopPlayback();
    if (m_macro.IsRecording()) {
        auto steps = m_macro.StopRecording();
        if (!steps.empty() && m_macroView) {
            m_macroDoc.steps = std::move(steps);
            m_macroView->SyncFromDocument();
        }
    }
}

} // namespace bp::ui
