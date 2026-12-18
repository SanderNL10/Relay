@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

pushd "%~dp0app"
cargo test --profile release-fast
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
echo [OK] Built Relay.exe
endlocal
