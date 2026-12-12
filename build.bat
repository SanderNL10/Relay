@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

pushd "%~dp0app"
cargo test
if errorlevel 1 (
    popd
    exit /b 1
)
cargo build --release
if errorlevel 1 (
    popd
    exit /b 1
)
popd

copy /Y "%~dp0app\target\release\Relay.exe" "%~dp0Relay.exe" >nul
echo.
echo [OK] Built pure Rust native Relay.exe in %~dp0
endlocal
