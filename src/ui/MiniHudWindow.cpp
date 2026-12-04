#include "pch.h"
#include "ui/MiniHudWindow.h"
#include <winrt/Microsoft.UI.Input.h>

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxm = winrt::Microsoft::UI::Xaml::Media;
namespace muxs = winrt::Microsoft::UI::Xaml::Shapes;
namespace muw = winrt::Microsoft::UI::Windowing;

MiniHudWindow::MiniHudWindow(Callbacks cb) : m_cb(std::move(cb)) {
    BuildUi();
}

MiniHudWindow::~MiniHudWindow() {
    if (m_window) {
        try { m_window.Close(); } catch (...) {}
    }
}

void MiniHudWindow::BuildUi() {
    m_window = mux::Window();
    m_window.Title(L"Relay Floating Bar");
    m_window.ExtendsContentIntoTitleBar(true);

    auto nativeWindow = m_window.as<IWindowNative>();
    nativeWindow->get_WindowHandle(&m_hwnd);
    if (m_hwnd) {
        HINSTANCE hInst = GetModuleHandleW(nullptr);
        if (HICON hSmall = static_cast<HICON>(LoadImageW(hInst, MAKEINTRESOURCEW(1), IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR))) {
            SendMessageW(m_hwnd, WM_SETICON, ICON_SMALL, reinterpret_cast<LPARAM>(hSmall));
        }
    }

    auto winId = winrt::Microsoft::UI::GetWindowIdFromWindow(m_hwnd);
    m_appWindow = muw::AppWindow::GetFromWindowId(winId);
    if (m_appWindow) {
        m_appWindow.Resize({ 430, 54 });
        if (auto presenter = m_appWindow.Presenter().try_as<muw::OverlappedPresenter>()) {
            presenter.IsAlwaysOnTop(true);
            presenter.IsResizable(false);
            presenter.IsMaximizable(false);
            presenter.IsMinimizable(false);
            presenter.SetBorderAndTitleBar(true, false);
        }
    }

    m_root = muxc::Grid();
    m_root.Padding({ 12, 6, 12, 6 });
    // Near-transparent fill so PointerPressed hits anywhere on the bar for smooth dragging
    m_root.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(1, 0, 0, 0)));
    // Smooth hold-to-drag anywhere on non-button space (stops immediately on button release)
    m_root.PointerPressed([this](auto&&, mux::Input::PointerRoutedEventArgs const& args) {
        if (!m_hwnd) return;
        auto pt = args.GetCurrentPoint(m_root);
        if (pt.Properties().IsLeftButtonPressed()) {
            m_dragging = true;
            GetCursorPos(&m_dragStartCursor);
            GetWindowRect(m_hwnd, &m_dragStartRect);
            m_root.CapturePointer(args.Pointer());
            args.Handled(true);
        }
    });
    m_root.PointerMoved([this](auto&&, mux::Input::PointerRoutedEventArgs const& args) {
        if (!m_dragging || !m_hwnd) return;
        if ((GetAsyncKeyState(VK_LBUTTON) & 0x8000) == 0) {
            m_dragging = false;
            m_root.ReleasePointerCapture(args.Pointer());
            return;
        }
        POINT cur{};
        if (GetCursorPos(&cur)) {
            const int dx = cur.x - m_dragStartCursor.x;
            const int dy = cur.y - m_dragStartCursor.y;
            SetWindowPos(
                m_hwnd,
                nullptr,
                m_dragStartRect.left + dx,
                m_dragStartRect.top + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        args.Handled(true);
    });
    m_root.PointerReleased([this](auto&&, mux::Input::PointerRoutedEventArgs const& args) {
        if (m_dragging) {
            m_dragging = false;
            m_root.ReleasePointerCapture(args.Pointer());
            args.Handled(true);
        }
    });
    m_root.PointerCaptureLost([this](auto&&, auto&&) {
        m_dragging = false;
    });

    muxc::ColumnDefinition c0, c1, c2, c3;
    c0.Width(mux::GridLengthHelper::Auto());
    c1.Width(mux::GridLengthHelper::Auto());
    c2.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    c3.Width(mux::GridLengthHelper::Auto());
    m_root.ColumnDefinitions().Append(c0);
    m_root.ColumnDefinitions().Append(c1);
    m_root.ColumnDefinitions().Append(c2);
    m_root.ColumnDefinitions().Append(c3);

    // Subtle drag grip on the far left
    muxc::TextBlock grip;
    grip.Text(L"\u22EE\u22EE");
    grip.FontSize(11);
    grip.Opacity(0.42);
    grip.Margin({ 0, 0, 8, 0 });
    grip.VerticalAlignment(mux::VerticalAlignment::Center);
    grip.IsHitTestVisible(false);
    muxc::Grid::SetColumn(grip, 0);

    // Status dot + clean Title Case label
    m_statusGroup = muxc::StackPanel();
    m_statusGroup.Orientation(muxc::Orientation::Horizontal);
    m_statusGroup.Spacing(7);
    m_statusGroup.VerticalAlignment(mux::VerticalAlignment::Center);
    m_statusGroup.IsHitTestVisible(false);

    m_statusDot = muxs::Ellipse();
    m_statusDot.Width(9);
    m_statusDot.Height(9);
    m_statusDot.Fill(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 76, 194, 255)));

    m_stateText = muxc::TextBlock();
    m_stateText.Text(L"Idle");
    m_stateText.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    m_stateText.FontSize(13);
    m_stateText.VerticalAlignment(mux::VerticalAlignment::Center);

    m_statusGroup.Children().Append(m_statusDot);
    m_statusGroup.Children().Append(m_stateText);
    muxc::Grid::SetColumn(m_statusGroup, 1);

    m_metricText = muxc::TextBlock();
    m_metricText.Text(L"0 clicks  \u00B7  0.0 CPS");
    m_metricText.FontSize(12);
    m_metricText.Opacity(0.78);
    m_metricText.Margin({ 10, 0, 10, 0 });
    m_metricText.VerticalAlignment(mux::VerticalAlignment::Center);
    m_metricText.IsHitTestVisible(false);
    muxc::Grid::SetColumn(m_metricText, 2);

    // Quick action buttons
    muxc::StackPanel btnPanel;
    btnPanel.Orientation(muxc::Orientation::Horizontal);
    btnPanel.Spacing(6);
    btnPanel.VerticalAlignment(mux::VerticalAlignment::Center);

    m_toggleBtn = muxc::Button();
    m_toggleBtn.Content(winrt::box_value(L"Start (" + m_hotkeyLabel + L")"));
    m_toggleBtn.Padding({ 10, 4, 10, 4 });
    m_toggleBtn.FontSize(12);
    m_toggleBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    m_toggleBtn.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
    m_toggleBtn.CornerRadius({ 6, 6, 6, 6 });
    m_toggleBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onToggleClicker) m_cb.onToggleClicker();
    });

    m_recBtn = muxc::Button();
    m_recBtn.Content(winrt::box_value(L"Rec"));
    m_recBtn.Padding({ 9, 4, 9, 4 });
    m_recBtn.FontSize(12);
    m_recBtn.CornerRadius({ 6, 6, 6, 6 });
    m_recBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onToggleRecord) m_cb.onToggleRecord();
    });

    m_openBtn = muxc::Button();
    m_openBtn.Content(winrt::box_value(L"Open"));
    m_openBtn.Padding({ 9, 4, 9, 4 });
    m_openBtn.FontSize(12);
    m_openBtn.CornerRadius({ 6, 6, 6, 6 });
    m_openBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onRestoreMain) m_cb.onRestoreMain();
    });

    btnPanel.Children().Append(m_toggleBtn);
    btnPanel.Children().Append(m_recBtn);
    btnPanel.Children().Append(m_openBtn);
    muxc::Grid::SetColumn(btnPanel, 3);

    m_root.Children().Append(grip);
    m_root.Children().Append(m_statusGroup);
    m_root.Children().Append(m_metricText);
    m_root.Children().Append(btnPanel);

    m_window.Content(m_root);
    SetupBlueAcrylic();
    ApplyAccentColors();

    // Hide instead of destroying when user closes the HUD directly
    m_window.Closed([this](auto&&, mux::WindowEventArgs const& args) {
        if (!m_allowClose) {
            args.Handled(true);
            Hide();
        }
    });
}

void MiniHudWindow::SetupBlueAcrylic() {
    namespace mucsb = winrt::Microsoft::UI::Composition::SystemBackdrops;
    if (!mucsb::DesktopAcrylicController::IsSupported()) return;
    m_backdropConfig = mucsb::SystemBackdropConfiguration();
    m_backdropConfig.IsInputActive(true);
    m_backdropConfig.Theme(mucsb::SystemBackdropTheme::Dark);
    m_acrylicController = mucsb::DesktopAcrylicController();
    m_acrylicController.Kind(mucsb::DesktopAcrylicKind::Thin);
    auto target = m_window.as<winrt::Microsoft::UI::Composition::ICompositionSupportsSystemBackdrop>();
    m_acrylicController.AddSystemBackdropTarget(target);
    m_acrylicController.SetSystemBackdropConfiguration(m_backdropConfig);
    ApplyAccentColors();
}

void MiniHudWindow::ApplyAccentColors() {
    const auto& p = GetThemePalette(m_safety.accentPreset);
    if (m_acrylicController) {
        m_acrylicController.TintColor(winrt::Windows::UI::ColorHelper::FromArgb(255, p.tint.r, p.tint.g, p.tint.b));
        m_acrylicController.TintOpacity(0.40f);
        m_acrylicController.LuminosityOpacity(0.64f);
        m_acrylicController.FallbackColor(winrt::Windows::UI::ColorHelper::FromArgb(255, p.fallback.r, p.fallback.g, p.fallback.b));
    }
    if (m_toggleBtn) {
        m_toggleBtn.Background(muxm::SolidColorBrush(m_active
            ? winrt::Windows::UI::ColorHelper::FromArgb(230, 210, 45, 45)
            : winrt::Windows::UI::ColorHelper::FromArgb(255, p.accent.r, p.accent.g, p.accent.b)));
    }
}

void MiniHudWindow::UpdateWindowSize() {
    if (!m_appWindow) return;
    const bool compact = m_safety.hudCompact;
    const int32_t height = compact ? 42 : 54;
    int32_t width = 36; // grip + horizontal margins
    if (m_safety.hudShowStatus) width += compact ? 64 : 78;
    if (m_safety.hudShowClicks && m_safety.hudShowCps) width += compact ? 116 : 138;
    else if (m_safety.hudShowClicks || m_safety.hudShowCps) width += compact ? 74 : 88;
    if (m_safety.hudShowStartStop) width += compact ? 66 : 96;
    if (m_safety.hudShowRecord) width += compact ? 48 : 54;
    if (m_safety.hudShowOpen) width += compact ? 54 : 60;
    width = std::clamp(width, 150, 520);
    m_appWindow.Resize({ width, height });
}

void MiniHudWindow::ApplyConfig(const SafetyConfig& safety) {
    m_safety = safety;
    const bool compact = m_safety.hudCompact;

    if (m_root) {
        m_root.Padding(compact ? mux::Thickness{ 10, 4, 10, 4 } : mux::Thickness{ 12, 6, 12, 6 });
    }
    if (m_statusGroup) {
        m_statusGroup.Visibility(m_safety.hudShowStatus ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
    if (m_stateText) {
        m_stateText.FontSize(compact ? 12.0 : 13.0);
    }
    if (m_metricText) {
        const bool showMetrics = m_safety.hudShowClicks || m_safety.hudShowCps;
        m_metricText.Visibility(showMetrics ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        m_metricText.FontSize(compact ? 11.0 : 12.0);
    }
    if (m_toggleBtn) {
        m_toggleBtn.Visibility(m_safety.hudShowStartStop ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        m_toggleBtn.Padding(compact ? mux::Thickness{ 8, 2, 8, 2 } : mux::Thickness{ 10, 4, 10, 4 });
        m_toggleBtn.FontSize(compact ? 11.5 : 12.0);
    }
    if (m_recBtn) {
        m_recBtn.Visibility(m_safety.hudShowRecord ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        m_recBtn.Padding(compact ? mux::Thickness{ 7, 2, 7, 2 } : mux::Thickness{ 9, 4, 9, 4 });
        m_recBtn.FontSize(compact ? 11.5 : 12.0);
    }
    if (m_openBtn) {
        m_openBtn.Visibility(m_safety.hudShowOpen ? mux::Visibility::Visible : mux::Visibility::Collapsed);
        m_openBtn.Padding(compact ? mux::Thickness{ 7, 2, 7, 2 } : mux::Thickness{ 9, 4, 9, 4 });
        m_openBtn.FontSize(compact ? 11.5 : 12.0);
    }

    ApplyAccentColors();
    UpdateStats(m_lastStats);
    UpdateWindowSize();
}

void MiniHudWindow::Destroy() {
    m_allowClose = true;
    m_visible = false;
    if (m_acrylicController) {
        try { m_acrylicController.Close(); } catch (...) {}
        m_acrylicController = nullptr;
    }
    if (m_window) {
        try { m_window.Close(); } catch (...) {}
        m_window = nullptr;
        m_appWindow = nullptr;
        m_hwnd = nullptr;
    }
}

void MiniHudWindow::Show() {
    if (!m_window) return;
    m_window.Activate();
    if (m_hwnd) {
        ShowWindow(m_hwnd, SW_SHOWNOACTIVATE);
    }
    m_visible = true;
}

void MiniHudWindow::Hide() {
    if (m_hwnd) {
        ShowWindow(m_hwnd, SW_HIDE);
    }
    m_visible = false;
}

void MiniHudWindow::UpdateStats(const LiveStats& stats) {
    m_lastStats = stats;
    if (!m_stateText) return;
    m_stateText.Text(ToString(stats.state));

    const auto& p = GetThemePalette(m_safety.accentPreset);
    winrt::Windows::UI::Color dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b);
    switch (stats.state) {
        case EngineState::Clicking:
        case EngineState::PlayingMacro:
            dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, 74, 222, 128);
            break;
        case EngineState::Recording:
            dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, 248, 113, 113);
            break;
        case EngineState::PausedFocus:
        case EngineState::Countdown:
            dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, 251, 191, 36);
            break;
        default:
            break;
    }
    m_statusDot.Fill(muxm::SolidColorBrush(dotColor));

    wchar_t buf[96]{};
    if (stats.state == EngineState::PlayingMacro) {
        swprintf_s(buf, L"Step %d/%d", stats.currentMacroStep + 1, stats.totalMacroSteps);
    } else if (stats.state == EngineState::Countdown) {
        swprintf_s(buf, L"In %ds...", stats.countdownRemaining);
    } else if (stats.state == EngineState::Recording) {
        swprintf_s(buf, L"%d steps", stats.totalMacroSteps);
    } else if (m_safety.hudShowClicks && m_safety.hudShowCps) {
        swprintf_s(buf, L"%llu clicks  \u00B7  %.1f CPS", static_cast<unsigned long long>(stats.clickCount), stats.actualCps);
    } else if (m_safety.hudShowClicks) {
        swprintf_s(buf, L"%llu clicks", static_cast<unsigned long long>(stats.clickCount));
    } else if (m_safety.hudShowCps) {
        swprintf_s(buf, L"%.1f CPS", stats.actualCps);
    }
    m_metricText.Text(buf);

    m_active = (stats.state == EngineState::Clicking || stats.state == EngineState::Countdown || stats.state == EngineState::PausedFocus);
    if (m_safety.hudCompact) {
        m_toggleBtn.Content(winrt::box_value(m_active ? L"Stop" : L"Start"));
    } else {
        m_toggleBtn.Content(winrt::box_value((m_active ? L"Stop (" : L"Start (") + m_hotkeyLabel + L")"));
    }
    m_toggleBtn.Background(muxm::SolidColorBrush(m_active
        ? winrt::Windows::UI::ColorHelper::FromArgb(230, 210, 45, 45)
        : winrt::Windows::UI::ColorHelper::FromArgb(255, p.accent.r, p.accent.g, p.accent.b)));
    m_recBtn.Content(winrt::box_value(stats.state == EngineState::Recording ? L"Stop" : L"Rec"));
}

void MiniHudWindow::SetHotkeyText(const std::wstring& hotkeyText) {
    m_hotkeyLabel = hotkeyText.empty() ? L"Unbound" : hotkeyText;
    if (m_toggleBtn) {
        if (m_safety.hudCompact) {
            m_toggleBtn.Content(winrt::box_value(m_active ? L"Stop" : L"Start"));
        } else {
            m_toggleBtn.Content(winrt::box_value((m_active ? L"Stop (" : L"Start (") + m_hotkeyLabel + L")"));
        }
    }
}

void MiniHudWindow::SetTheme(mux::ElementTheme theme) {
    if (m_root) {
        m_root.RequestedTheme(theme);
    }
}

} // namespace bp::ui
