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

if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /Y "%~dp0app\target\release\Relay.exe" "%~dp0dist\Relay.exe" >nul
echo.
echo [OK] Built dist\Relay.exe
endlocal
