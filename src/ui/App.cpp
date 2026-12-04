#include "pch.h"
#include "ui/App.h"
#include "ui/MainWindow.h"

#include <filesystem>
#include <fstream>
#include <sstream>

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxm = winrt::Microsoft::UI::Xaml::Markup;

namespace {

// Embedded fallback theme so standalone Relay.exe needs no external .xaml file.
constexpr wchar_t kEmbeddedBlueGlassTheme[] = LR"XAML(
<ResourceDictionary
    xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
    xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
    <Color x:Key="SystemAccentColor">#4CC2FF</Color>
    <Color x:Key="SystemAccentColorLight1">#74D1FF</Color>
    <Color x:Key="SystemAccentColorLight2">#9BE0FF</Color>
    <Color x:Key="SystemAccentColorLight3">#C8EEFF</Color>
    <Color x:Key="SystemAccentColorDark1">#1A85D6</Color>
    <Color x:Key="SystemAccentColorDark2">#0F6CBD</Color>
    <Color x:Key="SystemAccentColorDark3">#0B4E8A</Color>
    <CornerRadius x:Key="ControlCornerRadius">6</CornerRadius>
    <CornerRadius x:Key="OverlayCornerRadius">10</CornerRadius>
    <SolidColorBrush x:Key="CardBackgroundFillColorDefaultBrush" Color="#10FFFFFF"/>
    <SolidColorBrush x:Key="CardStrokeColorDefaultBrush" Color="#16FFFFFF"/>
    <SolidColorBrush x:Key="ExpanderHeaderBackground" Color="#10FFFFFF"/>
    <SolidColorBrush x:Key="ExpanderContentBackground" Color="#0AFFFFFF"/>
    <SolidColorBrush x:Key="ExpanderHeaderBorderBrush" Color="#16FFFFFF"/>
    <SolidColorBrush x:Key="ExpanderContentBorderBrush" Color="#12FFFFFF"/>
    <SolidColorBrush x:Key="NavigationViewContentBackground" Color="Transparent"/>
    <SolidColorBrush x:Key="NavigationViewTopPaneBackground" Color="Transparent"/>
    <SolidColorBrush x:Key="NavigationViewContentGridBorderBrush" Color="Transparent"/>
    <Style TargetType="ToggleSwitch">
        <Setter Property="OnContent" Value="On"/>
        <Setter Property="OffContent" Value="Off"/>
    </Style>
</ResourceDictionary>
)XAML";

std::wstring TryReadExternalTheme() {
    wchar_t exePath[MAX_PATH]{};
    GetModuleFileNameW(nullptr, exePath, MAX_PATH);
    auto themePath = std::filesystem::path(exePath).parent_path() / L"BlueGlassTheme.xaml";
    std::ifstream file(themePath, std::ios::binary);
    if (!file) return {};
    std::ostringstream ss;
    ss << file.rdbuf();
    std::string utf8 = ss.str();
    if (utf8.empty()) return {};
    int wlen = MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), nullptr, 0);
    if (wlen <= 0) return {};
    std::wstring wxaml(static_cast<size_t>(wlen), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), wxaml.data(), wlen);
    return wxaml;
}

} // namespace

App::App() = default;
App::~App() = default;

void App::OnLaunched(mux::LaunchActivatedEventArgs const&) {
    auto resources = mux::Application::Current().Resources();
    muxc::XamlControlsResources xamlControlsResources;
    resources.MergedDictionaries().Append(xamlControlsResources);

    LoadBlueGlassTheme();

    m_mainWindow = std::make_unique<MainWindow>();
    m_mainWindow->Activate();
}

void App::LoadBlueGlassTheme() {
    std::wstring wxaml = TryReadExternalTheme();
    if (wxaml.empty()) {
        wxaml = kEmbeddedBlueGlassTheme;
    }

    try {
        auto obj = muxm::XamlReader::Load(wxaml);
        if (auto dict = obj.try_as<mux::ResourceDictionary>()) {
            mux::Application::Current().Resources().MergedDictionaries().Append(dict);
        }
    } catch (...) {
    }
}

muxm::IXamlType App::GetXamlType(winrt::Windows::UI::Xaml::Interop::TypeName const& type) {
    return m_provider.GetXamlType(type);
}

muxm::IXamlType App::GetXamlType(winrt::hstring const& fullName) {
    return m_provider.GetXamlType(fullName);
}

winrt::com_array<muxm::XmlnsDefinition> App::GetXmlnsDefinitions() {
    return m_provider.GetXmlnsDefinitions();
}

} // namespace bp::ui
