#include "pch.h"
#include "ui/App.h"

#include <shlobj.h>
#include <filesystem>
#include <fstream>

namespace {

constexpr WORD kBootstrapDllResourceId = 101;

using PfnMddBootstrapInitialize2 = HRESULT(WINAPI*)(UINT32, PCWSTR, PACKAGE_VERSION, MddBootstrapInitializeOptions);
using PfnMddBootstrapShutdown = void(WINAPI*)();

std::filesystem::path ExtractEmbeddedBootstrapDll() {
    HRSRC res = FindResourceW(nullptr, MAKEINTRESOURCEW(kBootstrapDllResourceId), RT_RCDATA);
    if (!res) return {};
    HGLOBAL loaded = LoadResource(nullptr, res);
    if (!loaded) return {};
    const void* data = LockResource(loaded);
    const DWORD size = SizeofResource(nullptr, res);
    if (!data || size == 0) return {};

    PWSTR localAppData = nullptr;
    std::filesystem::path dir;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_CREATE, nullptr, &localAppData)) && localAppData) {
        dir = std::filesystem::path(localAppData) / L"Relay" / L"runtime";
        CoTaskMemFree(localAppData);
    } else {
        dir = std::filesystem::temp_directory_path() / L"RelayRuntime";
    }

    std::error_code ec;
    std::filesystem::create_directories(dir, ec);
    const auto dllPath = dir / L"Microsoft.WindowsAppRuntime.Bootstrap.dll";

    if (std::filesystem::exists(dllPath, ec) && std::filesystem::file_size(dllPath, ec) == size) {
        return dllPath;
    }

    std::ofstream out(dllPath, std::ios::binary | std::ios::trunc);
    if (!out) return {};
    out.write(static_cast<const char*>(data), static_cast<std::streamsize>(size));
    out.close();
    return dllPath;
}

} // namespace

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    winrt::init_apartment(winrt::apartment_type::single_threaded);

    const auto bootstrapPath = ExtractEmbeddedBootstrapDll();
    HMODULE hBootstrap = bootstrapPath.empty()
        ? LoadLibraryW(L"Microsoft.WindowsAppRuntime.Bootstrap.dll")
        : LoadLibraryW(bootstrapPath.c_str());

    auto pInit = hBootstrap
        ? reinterpret_cast<PfnMddBootstrapInitialize2>(GetProcAddress(hBootstrap, "MddBootstrapInitialize2"))
        : nullptr;
    auto pShutdown = hBootstrap
        ? reinterpret_cast<PfnMddBootstrapShutdown>(GetProcAddress(hBootstrap, "MddBootstrapShutdown"))
        : nullptr;

    if (!pInit || !pShutdown) {
        MessageBoxW(nullptr, L"Failed to load embedded Windows App Runtime bootstrapper.", L"Relay", MB_ICONERROR | MB_OK);
        return -1;
    }

    const UINT32 majorMinorVersion = WINDOWSAPPSDK_RELEASE_MAJORMINOR;
    PCWSTR versionTag = WINDOWSAPPSDK_RELEASE_VERSION_TAG_W;
    PACKAGE_VERSION minVersion{};

    HRESULT hr = pInit(
        majorMinorVersion,
        versionTag,
        minVersion,
        MddBootstrapInitializeOptions_OnNoMatch_ShowUI);

    if (FAILED(hr)) {
        wchar_t msg[256]{};
        swprintf_s(msg, L"Failed to initialize Windows App Runtime 1.8 (HRESULT 0x%08X).", static_cast<unsigned>(hr));
        MessageBoxW(nullptr, msg, L"Relay", MB_ICONERROR | MB_OK);
        FreeLibrary(hBootstrap);
        return static_cast<int>(hr);
    }

    int exitCode = 0;
    try {
        winrt::Microsoft::UI::Xaml::Application::Start([](auto&&) {
            winrt::make<bp::ui::App>();
        });
    } catch (winrt::hresult_error const& e) {
        MessageBoxW(nullptr, e.message().c_str(), L"Relay Runtime Error", MB_ICONERROR | MB_OK);
        exitCode = static_cast<int>(e.code());
    }

    pShutdown();
    FreeLibrary(hBootstrap);
    return exitCode;
}
