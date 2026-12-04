cmake_minimum_required(VERSION 3.25)
project(BluePulseAutoClicker LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
# Static C++ runtime so Relay.exe needs no VC++ Redistributable on other PCs
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

if(NOT MSVC)
    message(FATAL_ERROR "BluePulse requires MSVC x64 with Windows SDK and Windows App SDK.")
endif()

# Locate NuGet package cache
file(TO_CMAKE_PATH "$ENV{USERPROFILE}/.nuget/packages" NUGET_CACHE_DEFAULT)
set(NUGET_CACHE "${NUGET_CACHE_DEFAULT}" CACHE PATH "Path to NuGet global packages cache")

function(find_nuget_pkg OUT_VAR PKG_NAME VERSION_PREFIX)
    file(GLOB _candidates "${NUGET_CACHE}/${PKG_NAME}/${VERSION_PREFIX}*")
    list(SORT _candidates ORDER DESCENDING)
    if(NOT _candidates)
        message(FATAL_ERROR "Missing NuGet package ${PKG_NAME} (${VERSION_PREFIX}*) in ${NUGET_CACHE}")
    endif()
    list(GET _candidates 0 _best)
    set(${OUT_VAR} "${_best}" PARENT_SCOPE)
endfunction()

find_nuget_pkg(PKG_CPPWINRT "microsoft.windows.cppwinrt" "2.")
find_nuget_pkg(PKG_WASDK_WINUI "microsoft.windowsappsdk.winui" "1.8.")
find_nuget_pkg(PKG_WASDK_IXP "microsoft.windowsappsdk.interactiveexperiences" "1.8.")
find_nuget_pkg(PKG_WASDK_FOUNDATION "microsoft.windowsappsdk.foundation" "1.8.")
find_nuget_pkg(PKG_WASDK_RUNTIME "microsoft.windowsappsdk.runtime" "1.8.")
find_nuget_pkg(PKG_WEBVIEW2 "microsoft.web.webview2" "1.")

set(CPPWINRT_EXE "${PKG_CPPWINRT}/bin/cppwinrt.exe")
if(NOT EXISTS "${CPPWINRT_EXE}")
    message(FATAL_ERROR "cppwinrt.exe not found at ${CPPWINRT_EXE}")
endif()

# Locate Windows SDK UnionMetadata winmd (uses WindowsSdkDir from vcvars64 on any drive)
if(DEFINED ENV{WindowsSdkDir})
    file(TO_CMAKE_PATH "$ENV{WindowsSdkDir}" WINSDK_ROOT)
else()
    set(WINSDK_ROOT "C:/Program Files (x86)/Windows Kits/10")
endif()
file(GLOB _winsdk_union "${WINSDK_ROOT}/UnionMetadata/10.0.*/Windows.winmd")
list(SORT _winsdk_union ORDER DESCENDING)
if(NOT _winsdk_union)
    message(FATAL_ERROR "Windows.winmd not found in Windows Kits/10/UnionMetadata")
endif()
list(GET _winsdk_union 0 WINSDK_WINMD)

# Generate C++/WinRT projections for Windows SDK + Windows App SDK 1.8
set(GENERATED_WINRT_DIR "${CMAKE_BINARY_DIR}/generated")
set(WINRT_STAMP "${GENERATED_WINRT_DIR}/winrt_generated.stamp")

set(WASDK_WINMDS
    "${PKG_WASDK_WINUI}/metadata/Microsoft.UI.Xaml.winmd"
    "${PKG_WASDK_WINUI}/metadata/Microsoft.UI.Text.winmd"
    "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.Foundation.winmd"
    "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.Graphics.winmd"
    "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.UI.winmd"
    "${PKG_WASDK_FOUNDATION}/metadata/Microsoft.Windows.ApplicationModel.Resources.winmd"
    "${PKG_WEBVIEW2}/lib/Microsoft.Web.WebView2.Core.winmd"
)

add_custom_command(
    OUTPUT "${WINRT_STAMP}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${GENERATED_WINRT_DIR}"
    COMMAND "${CPPWINRT_EXE}"
        -input "${WINSDK_WINMD}"
        -input "${PKG_WASDK_WINUI}/metadata/Microsoft.UI.Xaml.winmd"
        -input "${PKG_WASDK_WINUI}/metadata/Microsoft.UI.Text.winmd"
        -input "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.Foundation.winmd"
        -input "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.Graphics.winmd"
        -input "${PKG_WASDK_IXP}/metadata/10.0.18362.0/Microsoft.UI.winmd"
        -input "${PKG_WASDK_FOUNDATION}/metadata/Microsoft.Windows.ApplicationModel.Resources.winmd"
        -input "${PKG_WEBVIEW2}/lib/Microsoft.Web.WebView2.Core.winmd"
        -output "${GENERATED_WINRT_DIR}"
        -optimize
    COMMAND ${CMAKE_COMMAND} -E touch "${WINRT_STAMP}"
    DEPENDS ${WASDK_WINMDS}
    COMMENT "Generating C++/WinRT projection headers for Windows App SDK 1.8..."
    VERBATIM
)

add_custom_target(GenerateWinRTHeaders DEPENDS "${WINRT_STAMP}")

# Common compile definitions & flags
add_compile_definitions(
    UNICODE
    _UNICODE
    NOMINMAX
    WIN32_LEAN_AND_MEAN
    WINRT_LEAN_AND_MEAN
    _WIN32_WINNT=0x0A00
)

# 1. Core + Win32 + Engine static library (shared by App and Tests)
add_library(BluePulseCore STATIC
    src/core/HighResTimer.cpp
    src/core/NaturalPacing.cpp
    src/core/JsonStorage.cpp
    src/win32/DpiHelper.cpp
    src/win32/InputSender.cpp
    src/win32/WindowManager.cpp
    src/win32/HotkeyManager.cpp
    src/win32/TrayIcon.cpp
    src/win32/PointPickerOverlay.cpp
    src/engine/AutoClickerEngine.cpp
    src/engine/MacroEngine.cpp
)

target_include_directories(BluePulseCore PUBLIC
    "${CMAKE_SOURCE_DIR}/src"
)

target_compile_options(BluePulseCore PRIVATE /W4 /EHsc /permissive- /utf-8 /MP $<$<CONFIG:Release>:/O2 /Oi /GL>)

target_link_libraries(BluePulseCore PUBLIC
    user32
    gdi32
    shell32
    advapi32
    dwmapi
    winmm
    ole32
    powrprof
)

# Generate app.rc with embedded Icon + PerMonitorV2 manifest + embedded Bootstrap DLL
set(APP_ICON_PATH "${CMAKE_SOURCE_DIR}/assets/relay.ico")
set(APP_MANIFEST_PATH "${CMAKE_SOURCE_DIR}/app.manifest")
set(WASDK_BOOTSTRAP_DLL_PATH "${PKG_WASDK_FOUNDATION}/runtimes/win-x64/native/Microsoft.WindowsAppRuntime.Bootstrap.dll")
set(GENERATED_APP_RC "${CMAKE_BINARY_DIR}/generated_app.rc")
configure_file("${CMAKE_SOURCE_DIR}/app.rc.in" "${GENERATED_APP_RC}" @ONLY)

# 2. Main WinUI 3 Desktop Executable (single-file standalone)
add_executable(BluePulse WIN32
    src/main.cpp
    src/ui/App.cpp
    src/ui/MainWindow.cpp
    src/ui/AutoClickerView.cpp
    src/ui/MacroView.cpp
    src/ui/MiniHudWindow.cpp
    "${GENERATED_APP_RC}"
)

add_dependencies(BluePulse GenerateWinRTHeaders)

target_precompile_headers(BluePulse PRIVATE src/pch.h)

target_include_directories(BluePulse PRIVATE
    "${CMAKE_SOURCE_DIR}/src"
    "${GENERATED_WINRT_DIR}"
    "${PKG_WASDK_WINUI}/include"
    "${PKG_WASDK_IXP}/include"
    "${PKG_WASDK_FOUNDATION}/include"
    "${PKG_WASDK_RUNTIME}/include"
)

target_compile_options(BluePulse PRIVATE
    /W4
    /wd4100
    /EHsc
    /await:strict
    /bigobj
    /permissive-
    /utf-8
    /MP
    $<$<CONFIG:Release>:/O2 /Oi /GL>
)

# Disable MSVC auto-manifest since generated_app.rc embeds app.manifest with PerMonitorV2
target_link_options(BluePulse PRIVATE /MANIFEST:NO /STACK:1048576 $<$<CONFIG:Release>:/LTCG /OPT:REF /OPT:ICF>)

target_link_libraries(BluePulse PRIVATE
    BluePulseCore
    WindowsApp
    "${PKG_WASDK_FOUNDATION}/lib/native/x64/Microsoft.WindowsAppRuntime.lib"
    "${PKG_WASDK_IXP}/lib/native/win10-x64/Microsoft.UI.Dispatching.lib"
)

set_target_properties(BluePulse PROPERTIES OUTPUT_NAME "Relay")

add_custom_command(TARGET BluePulse POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "${CMAKE_SOURCE_DIR}/src/ui/BlueGlassTheme.xaml"
        "$<TARGET_FILE_DIR:BluePulse>/BlueGlassTheme.xaml"
    COMMENT "Updating BlueGlassTheme.xaml in build/..."
)

# 3. Unit & Engine Verification Test Suite
add_executable(BluePulseTests
    tests/EngineTests.cpp
)

target_compile_options(BluePulseTests PRIVATE /W4 /EHsc /permissive- /utf-8)
target_link_options(BluePulseTests PRIVATE $<$<CONFIG:Release>:/LTCG /OPT:REF /OPT:ICF>)
target_link_libraries(BluePulseTests PRIVATE BluePulseCore)

enable_testing()
add_test(NAME EngineVerification COMMAND BluePulseTests)
