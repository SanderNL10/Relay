@echo off
setlocal

set "VS_ROOT="
if exist "%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" (
    for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_ROOT=%%i"
)

if not defined VS_ROOT (
    echo [ERROR] Visual Studio / Build Tools with C++ x64 workload not found.
    exit /b 1
)

if not exist "%VS_ROOT%\VC\Auxiliary\Build\vcvars64.bat" (
    echo [ERROR] Could not find vcvars64.bat in "%VS_ROOT%".
    exit /b 1
)

REM Auto-restore Windows App SDK 1.8 + CppWinRT NuGet packages on fresh developer PCs if dotnet is available
if not exist "%USERPROFILE%\.nuget\packages\microsoft.windowsappsdk.winui\1.8*" (
    where dotnet > nul 2>&1
    if not errorlevel 1 (
        echo Restoring Windows App SDK 1.8 NuGet packages...
        set "RESTORE_DIR=%TEMP%\RelayNuGetRestore"
        if not exist "%RESTORE_DIR%" mkdir "%RESTORE_DIR%"
        (
            echo ^<Project Sdk="Microsoft.NET.Sdk"^>
            echo   ^<PropertyGroup^>^<TargetFramework^>net8.0-windows10.0.19041.0^</TargetFramework^>^</PropertyGroup^>
            echo   ^<ItemGroup^>
            echo     ^<PackageReference Include="Microsoft.WindowsAppSDK" Version="1.8.*" /^>
            echo     ^<PackageReference Include="Microsoft.Windows.CppWinRT" Version="2.0.*" /^>
            echo     ^<PackageReference Include="Microsoft.Web.WebView2" Version="1.0.*" /^>
            echo   ^</ItemGroup^>
            echo ^</Project^>
        ) > "%RESTORE_DIR%\restore.csproj"
        dotnet restore "%RESTORE_DIR%\restore.csproj"
        rmdir /S /Q "%RESTORE_DIR%" > nul 2>&1
    )
)

set "PATH=%VS_ROOT%\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;%VS_ROOT%\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;%PATH%"
call "%VS_ROOT%\VC\Auxiliary\Build\vcvars64.bat" > nul

cmake -S "%~dp0." -B "%~dp0build" -G Ninja -DCMAKE_BUILD_TYPE=Release
if errorlevel 1 exit /b %errorlevel%

cmake --build "%~dp0build" --parallel
if errorlevel 1 exit /b %errorlevel%

ctest --test-dir "%~dp0build" --output-on-failure
if errorlevel 1 exit /b %errorlevel%

if exist "%~dp0build\Testing" rmdir /S /Q "%~dp0build\Testing"

copy /Y "%~dp0build\Relay.exe" "%~dp0Relay.exe" > nul

echo.
echo [OK] Built single-file Relay.exe in %~dp0
endlocal
