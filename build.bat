@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

pushd "%~dp0app"
cargo test --profile release-fast
if errorlevel 1 goto :fail_build
cargo build --release
if errorlevel 1 goto :fail_build
popd

copy /Y "%~dp0app\target\release\Relay.exe" "%~dp0Relay.exe" >nul
if errorlevel 1 goto :fail_copy

call :cleanbuild
echo.
echo [OK] Built Relay.exe. Build files removed.
endlocal
exit /b 0

:fail_build
popd
:fail_copy
call :cleanbuild
echo.
echo [FAIL] Build failed. Build files removed.
endlocal
exit /b 1

:cleanbuild
pushd "%~dp0app"
cargo clean
popd
exit /b 0
