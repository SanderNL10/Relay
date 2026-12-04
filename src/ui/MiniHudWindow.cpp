#include "pch.h"
#include "ui/MiniHudWindow.h"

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
    m_window.Title(L"Relay HUD");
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
    auto appWindow = muw::AppWindow::GetFromWindowId(winId);
    if (appWindow) {
        appWindow.Resize({ 395, 56 });
        if (auto presenter = appWindow.Presenter().try_as<muw::OverlappedPresenter>()) {
            presenter.IsAlwaysOnTop(true);
            presenter.IsResizable(false);
            presenter.IsMaximizable(false);
            presenter.IsMinimizable(false);
            presenter.SetBorderAndTitleBar(true, false);
        }
    }

    m_root = muxc::Grid();
    m_root.Padding({ 10, 6, 10, 6 });
    m_root.Background(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::Transparent()));

    muxc::ColumnDefinition c0, c1, c2;
    c0.Width(mux::GridLengthHelper::Auto());
    c1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    c2.Width(mux::GridLengthHelper::Auto());
    m_root.ColumnDefinitions().Append(c0);
    m_root.ColumnDefinitions().Append(c1);
    m_root.ColumnDefinitions().Append(c2);

    // Status dot + label (also draggable title bar region)
    muxc::StackPanel leftPanel;
    leftPanel.Orientation(muxc::Orientation::Horizontal);
    leftPanel.Spacing(8);
    leftPanel.VerticalAlignment(mux::VerticalAlignment::Center);

    m_statusDot = muxs::Ellipse();
    m_statusDot.Width(10);
    m_statusDot.Height(10);
    m_statusDot.Fill(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 130, 180, 230)));

    m_stateText = muxc::TextBlock();
    m_stateText.Text(L"IDLE");
    m_stateText.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    m_stateText.FontSize(13);
    m_stateText.VerticalAlignment(mux::VerticalAlignment::Center);

    leftPanel.Children().Append(m_statusDot);
    leftPanel.Children().Append(m_stateText);
    muxc::Grid::SetColumn(leftPanel, 0);

    m_metricText = muxc::TextBlock();
    m_metricText.Text(L"0 clicks");
    m_metricText.FontSize(12);
    m_metricText.Opacity(0.8);
    m_metricText.Margin({ 10, 0, 8, 0 });
    m_metricText.VerticalAlignment(mux::VerticalAlignment::Center);
    muxc::Grid::SetColumn(m_metricText, 1);

    // Quick action buttons
    muxc::StackPanel btnPanel;
    btnPanel.Orientation(muxc::Orientation::Horizontal);
    btnPanel.Spacing(6);
    btnPanel.VerticalAlignment(mux::VerticalAlignment::Center);

    m_toggleBtn = muxc::Button();
    m_toggleBtn.Content(winrt::box_value(L"Start (" + m_hotkeyLabel + L")"));
    m_toggleBtn.Padding({ 10, 4, 10, 4 });
    m_toggleBtn.FontSize(12);
    m_toggleBtn.CornerRadius({ 6, 6, 6, 6 });
    m_toggleBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onToggleClicker) m_cb.onToggleClicker();
    });

    m_recBtn = muxc::Button();
    m_recBtn.Content(winrt::box_value(L"Rec"));
    m_recBtn.Padding({ 8, 4, 8, 4 });
    m_recBtn.FontSize(12);
    m_recBtn.CornerRadius({ 6, 6, 6, 6 });
    m_recBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onToggleRecord) m_cb.onToggleRecord();
    });

    muxc::Button mainBtn;
    mainBtn.Content(winrt::box_value(L"Open"));
    mainBtn.Padding({ 8, 4, 8, 4 });
    mainBtn.FontSize(12);
    mainBtn.CornerRadius({ 6, 6, 6, 6 });
    mainBtn.Click([this](auto&&, auto&&) {
        if (m_cb.onRestoreMain) m_cb.onRestoreMain();
    });

    btnPanel.Children().Append(m_toggleBtn);
    btnPanel.Children().Append(m_recBtn);
    btnPanel.Children().Append(mainBtn);
    muxc::Grid::SetColumn(btnPanel, 2);

    m_root.Children().Append(leftPanel);
    m_root.Children().Append(m_metricText);
    m_root.Children().Append(btnPanel);

    m_window.Content(m_root);
    m_window.SetTitleBar(leftPanel);
    SetupBlueAcrylic();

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
    m_acrylicController.TintColor(winrt::Windows::UI::ColorHelper::FromArgb(255, 10, 44, 102));
    m_acrylicController.TintOpacity(0.28f);
    m_acrylicController.LuminosityOpacity(0.50f);
    m_acrylicController.FallbackColor(winrt::Windows::UI::ColorHelper::FromArgb(255, 10, 28, 60));
    auto target = m_window.as<winrt::Microsoft::UI::Composition::ICompositionSupportsSystemBackdrop>();
    m_acrylicController.AddSystemBackdropTarget(target);
    m_acrylicController.SetSystemBackdropConfiguration(m_backdropConfig);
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
    if (!m_stateText) return;
    m_stateText.Text(ToString(stats.state));

    winrt::Windows::UI::Color dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, 130, 180, 230);
    switch (stats.state) {
        case EngineState::Clicking:
        case EngineState::PlayingMacro:
            dotColor = winrt::Windows::UI::ColorHelper::FromArgb(255, 59, 158, 255);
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
    } else {
        swprintf_s(buf, L"%llu (%.1f CPS)", static_cast<unsigned long long>(stats.clickCount), stats.actualCps);
    }
    m_metricText.Text(buf);

    m_active = (stats.state == EngineState::Clicking || stats.state == EngineState::Countdown || stats.state == EngineState::PausedFocus);
    m_toggleBtn.Content(winrt::box_value((m_active ? L"Stop (" : L"Start (") + m_hotkeyLabel + L")"));
    m_recBtn.Content(winrt::box_value(stats.state == EngineState::Recording ? L"Stop" : L"Rec"));
}

void MiniHudWindow::SetHotkeyText(const std::wstring& hotkeyText) {
    m_hotkeyLabel = hotkeyText.empty() ? L"Unbound" : hotkeyText;
    if (m_toggleBtn) {
        m_toggleBtn.Content(winrt::box_value((m_active ? L"Stop (" : L"Start (") + m_hotkeyLabel + L")"));
    }
}

void MiniHudWindow::SetTheme(mux::ElementTheme theme) {
    if (m_root) {
        m_root.RequestedTheme(theme);
    }
}

} // namespace bp::ui
