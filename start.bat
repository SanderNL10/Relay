@echo off
setlocal

REM Locate Visual Studio / Build Tools (any installed version)
set "VS_ROOT="
if exist "%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" (
    for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_ROOT=%%i"
)

REM If no C++ toolchain is installed on this PC, launch the prebuilt standalone Relay.exe directly
if not defined VS_ROOT (
    if exist "%~dp0Relay.exe" (
        start "" /D "%~dp0" "%~dp0Relay.exe"
        exit /b 0
    )
    echo [ERROR] Relay.exe not found and no Visual Studio C++ toolchain installed.
    pause
    exit /b 1
)

if not exist "%VS_ROOT%\VC\Auxiliary\Build\vcvars64.bat" (
    if exist "%~dp0Relay.exe" (
        start "" /D "%~dp0" "%~dp0Relay.exe"
        exit /b 0
    )
    echo [ERROR] Could not find vcvars64.bat.
    pause
    exit /b 1
)

REM If Windows App SDK NuGet packages are not cached on this PC, run prebuilt Relay.exe directly
if not exist "%USERPROFILE%\.nuget\packages\microsoft.windowsappsdk.winui\1.8*" (
    if exist "%~dp0Relay.exe" (
        start "" /D "%~dp0" "%~dp0Relay.exe"
        exit /b 0
    )
)

set "PATH=%VS_ROOT%\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;%VS_ROOT%\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;%PATH%"
call "%VS_ROOT%\VC\Auxiliary\Build\vcvars64.bat" > nul

if not exist "%~dp0build\build.ninja" (
    cmake -S "%~dp0." -B "%~dp0build" -G Ninja -DCMAKE_BUILD_TYPE=Release
    if errorlevel 1 (
        if exist "%~dp0Relay.exe" (
            start "" /D "%~dp0" "%~dp0Relay.exe"
            exit /b 0
        )
        pause
        exit /b %errorlevel%
    )
)

cmake --build "%~dp0build" --target BluePulse --parallel
if errorlevel 1 (
    pause
    exit /b %errorlevel%
)

copy /Y "%~dp0build\Relay.exe" "%~dp0Relay.exe" > nul
start "" /D "%~dp0build" "%~dp0build\Relay.exe"
endlocal
