@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "MODE=%~1"
if "%MODE%"=="" set "MODE=x64"
set "TARGET_X64=x86_64-pc-windows-msvc"
set "TARGET_ARM64=aarch64-pc-windows-msvc"

if /I "%MODE%"=="x64" goto :x64
if /I "%MODE%"=="arm64" goto :arm64
if /I "%MODE%"=="release" goto :release
if /I "%MODE%"=="all" goto :release
if /I "%MODE%"=="both" goto :release
if /I "%MODE%"=="clean" goto :clean
echo Usage: build.bat [x64 ^| arm64 ^| release ^| clean]
endlocal
exit /b 2

:x64
pushd "%~dp0app"
cargo test --profile release-fast
if errorlevel 1 goto :fail_build
cargo build --profile dist --target %TARGET_X64%
if errorlevel 1 goto :fail_build
popd
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0Relay.exe" >nul
if errorlevel 1 goto :fail_copy
echo.
echo [OK] Built Relay.exe (x64). Build cache kept for fast rebuilds (run "build.bat clean" to clear).
endlocal
exit /b 0

:arm64
pushd "%~dp0app"
rustup target add %TARGET_ARM64%
if errorlevel 1 goto :fail_build
cargo build --profile dist --target %TARGET_ARM64%
if errorlevel 1 goto :fail_build
popd
copy /Y "%~dp0app\target\%TARGET_ARM64%\dist\Relay.exe" "%~dp0Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
echo.
echo [OK] Built Relay-arm64.exe (ARM64). Build cache kept for fast rebuilds (run "build.bat clean" to clear).
endlocal
exit /b 0

:release
pushd "%~dp0app"
cargo test --profile release-fast
if errorlevel 1 goto :fail_build
cargo build --profile dist --target %TARGET_X64%
if errorlevel 1 goto :fail_build
rustup target add %TARGET_ARM64%
if errorlevel 1 goto :fail_build
cargo build --profile dist --target %TARGET_ARM64%
if errorlevel 1 goto :fail_build
popd
if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0dist\Relay.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0Relay.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target\%TARGET_ARM64%\dist\Relay.exe" "%~dp0dist\Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target\%TARGET_ARM64%\dist\Relay.exe" "%~dp0Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
echo.
echo [OK] Built dist\Relay.exe (x64) and dist\Relay-arm64.exe (ARM64). Build cache kept.
echo Next: .\release.ps1 vX.Y.Z
endlocal
exit /b 0

:clean
pushd "%~dp0app"
cargo clean
popd
echo.
echo [OK] Build cache removed.
endlocal
exit /b 0

:fail_build
popd
:fail_copy
echo.
echo [FAIL] Build failed. Build cache kept for fast retry (run "build.bat clean" to clear).
endlocal
exit /b 1
