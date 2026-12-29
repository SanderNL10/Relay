@echo off
setlocal EnableDelayedExpansion
chcp 65001 >nul
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
rem Started from PowerShell 7, its module path would hide Get-FileHash from the older powershell used below.
set "PSModulePath="

set "HOST_ARCH=%PROCESSOR_ARCHITECTURE%"
if defined PROCESSOR_ARCHITEW6432 set "HOST_ARCH=%PROCESSOR_ARCHITEW6432%"

set "MODE=%~1"
if /I "%MODE%"=="clean" goto :banner_clean
if /I "%MODE%"=="release" set "MODE=both"
if /I "%MODE%"=="all" set "MODE=both"
if /I "%MODE%"=="x64" goto :banner_only
if /I "%MODE%"=="arm64" goto :banner_only
if /I "%MODE%"=="both" goto :banner_only
if not "%MODE%"=="" (
    echo [FAIL] Unknown option "%MODE%". Use: Build.bat [x64 ^| arm64 ^| both ^| clean]
    endlocal
    exit /b 2
)

powershell -NoProfile -Command ^
  "$e = [char]27; $w = try { [Math]::Max(72, $Host.UI.RawUI.WindowSize.Width) } catch { 100 };" ^
  "function C([string]$plain, [string]$styled) { $pad = [Math]::Max(0, [int](($w - $plain.Length) / 2)); Write-Host ((' ' * $pad) + $styled) };" ^
  "$lines = @(" ^
  "  '██████╗ ███████╗██╗      █████╗ ██╗   ██╗    ██╗   ██╗██████╗ '," ^
  "  '██╔══██╗██╔════╝██║     ██╔══██╗╚██╗ ██╔╝    ██║   ██║╚════██╗'," ^
  "  '██████╔╝█████╗  ██║     ███████║ ╚████╔╝     ██║   ██║ █████╔╝'," ^
  "  '██╔══██╗██╔══╝  ██║     ██╔══██║  ╚██╔╝      ╚██╗ ██╔╝ ╚═══██╗'," ^
  "  '██║  ██║███████╗███████╗██║  ██║   ██║        ╚████╔╝ ██████╔╝'," ^
  "  '╚═╝  ╚═╝╚══════╝╚══════╝╚═╝  ╚═╝   ╚═╝         ╚═══╝  ╚═════╝ '" ^
  ");" ^
  "$cols = @('38;2;139;92;246','38;2;99;102;241','38;2;59;130;246','38;2;14;165;233','38;2;34;211;238','38;2;52;211;153');" ^
  "Write-Host '';" ^
  "$rule = '═' * 62;" ^
  "C $rule \"$e[1;38;2;100;116;139m$rule$e[0m\";" ^
  "Write-Host '';" ^
  "for ($i = 0; $i -lt $lines.Length; $i++) { C $lines[$i] \"$e[1;$($cols[$i])m$($lines[$i])$e[0m\" };" ^
  "Write-Host '';" ^
  "$sub = 'Portable Release Builder  •  Windows 10/11  •  x64 + ARM64';" ^
  "C $sub \"$e[1;97m$sub$e[0m\";" ^
  "C $rule \"$e[1;38;2;100;116;139m$rule$e[0m\";" ^
  "Write-Host '';" ^
  "$arch = $env:HOST_ARCH;" ^
  "$rx = if ($arch -ne 'ARM64') { ' (Recommended for your PC)' } else { '' };" ^
  "$ra = if ($arch -eq 'ARM64') { ' (Recommended for your PC)' } else { '' };" ^
  "C \"Detected host CPU: $arch\" \"$e[90mDetected host CPU: $e[1;97m$arch$e[0m\";" ^
  "Write-Host '';" ^
  "$l1p = \"1) x64$rx\"; $l1s = \"$e[1;96m1)$e[0;97m x64$e[1;38;2;52;211;153m$rx$e[0m\";" ^
  "$l2p = \"2) ARM64$ra\"; $l2s = \"$e[1;96m2)$e[0;97m ARM64$e[1;38;2;52;211;153m$ra$e[0m\";" ^
  "$l3p = '3) Both (x64 + ARM64)'; $l3s = \"$e[1;96m3)$e[0;97m Both (x64 + ARM64)$e[0m\";" ^
  "C $l1p $l1s; C $l2p $l2s; C $l3p $l3s;" ^
  "Write-Host ''"

set /p "CHOICE=Select build target [1-3]: "
if "%CHOICE%"=="1" set "MODE=x64"
if "%CHOICE%"=="2" set "MODE=arm64"
if "%CHOICE%"=="3" set "MODE=both"
if not defined MODE (
    echo [FAIL] Invalid selection.
    endlocal
    exit /b 2
)
goto :start

:banner_clean
call :draw_banner
goto :clean

:banner_only
call :draw_banner
goto :start

:draw_banner
powershell -NoProfile -Command ^
  "$e = [char]27; $w = try { [Math]::Max(72, $Host.UI.RawUI.WindowSize.Width) } catch { 100 };" ^
  "function C([string]$plain, [string]$styled) { $pad = [Math]::Max(0, [int](($w - $plain.Length) / 2)); Write-Host ((' ' * $pad) + $styled) };" ^
  "$lines = @(" ^
  "  '██████╗ ███████╗██╗      █████╗ ██╗   ██╗    ██╗   ██╗██████╗ '," ^
  "  '██╔══██╗██╔════╝██║     ██╔══██╗╚██╗ ██╔╝    ██║   ██║╚════██╗'," ^
  "  '██████╔╝█████╗  ██║     ███████║ ╚████╔╝     ██║   ██║ █████╔╝'," ^
  "  '██╔══██╗██╔══╝  ██║     ██╔══██║  ╚██╔╝      ╚██╗ ██╔╝ ╚═══██╗'," ^
  "  '██║  ██║███████╗███████╗██║  ██║   ██║        ╚████╔╝ ██████╔╝'," ^
  "  '╚═╝  ╚═╝╚══════╝╚══════╝╚═╝  ╚═╝   ╚═╝         ╚═══╝  ╚═════╝ '" ^
  ");" ^
  "$cols = @('38;2;139;92;246','38;2;99;102;241','38;2;59;130;246','38;2;14;165;233','38;2;34;211;238','38;2;52;211;153');" ^
  "Write-Host '';" ^
  "$rule = '═' * 62;" ^
  "C $rule \"$e[1;38;2;100;116;139m$rule$e[0m\";" ^
  "Write-Host '';" ^
  "for ($i = 0; $i -lt $lines.Length; $i++) { C $lines[$i] \"$e[1;$($cols[$i])m$($lines[$i])$e[0m\" };" ^
  "Write-Host '';" ^
  "$sub = 'Portable Release Builder  •  Windows 10/11  •  x64 + ARM64';" ^
  "C $sub \"$e[1;97m$sub$e[0m\";" ^
  "C $rule \"$e[1;38;2;100;116;139m$rule$e[0m\";" ^
  "Write-Host ''"
exit /b 0

:start
set "TARGET_X64=x86_64-pc-windows-msvc"
set "TARGET_ARM64=aarch64-pc-windows-msvc"
for /f %%a in ('echo prompt $E ^| cmd') do set "ESC=%%a"
set "GREEN=%ESC%[1;92m"
set "YELLOW=%ESC%[1;93m"
set "RED=%ESC%[1;91m"
set "DIM=%ESC%[90m"
set "RESET=%ESC%[0m"
for /f %%t in ('powershell -NoProfile -Command "[DateTimeOffset]::UtcNow.ToUnixTimeSeconds()"') do set "T_START=%%t"

pushd "%~dp0app"
if not "%RELAY_SKIP_TESTS%"=="1" (
    echo %YELLOW%[STEP]%RESET% Running release-fast tests...
    cargo build --release --manifest-path "%~dp0plugins\Cargo.toml" --target-dir "%~dp0plugins\target"
    if errorlevel 1 goto :fail_build
    cargo test --profile release-fast
    if errorlevel 1 goto :fail_build
) else (
    echo %DIM%[SKIP]%RESET% Skipping tests ^(RELAY_SKIP_TESTS=1^)
)

rem Keep private build paths out of the released exes. Cargo adds these to the flags in app\.cargo\config.toml.
rem shortcut: Cargo splits on spaces, so a user folder with a space needs another way.
set "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~"
set "CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~"

if /I "%MODE%"=="x64" goto :build_x64
if /I "%MODE%"=="arm64" goto :build_arm64
if /I "%MODE%"=="both" goto :build_both
goto :fail_build

:build_x64
echo %YELLOW%[STEP]%RESET% Building Relay.exe (x64, full LTO)...
cargo build --profile dist --target %TARGET_X64%
if errorlevel 1 goto :fail_build
popd
if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0dist\Relay.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0Relay.exe" >nul
if errorlevel 1 goto :fail_copy
goto :finalize

:build_arm64
echo %YELLOW%[STEP]%RESET% Ensuring ARM64 target and building Relay-arm64.exe (full LTO, dedicated target-arm64)...
rustup target add %TARGET_ARM64%
if errorlevel 1 goto :fail_build
cargo build --profile dist --target %TARGET_ARM64% --target-dir "%~dp0app\target-arm64"
if errorlevel 1 goto :fail_build
popd
if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /Y "%~dp0app\target-arm64\%TARGET_ARM64%\dist\Relay.exe" "%~dp0dist\Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target-arm64\%TARGET_ARM64%\dist\Relay.exe" "%~dp0Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
goto :finalize

:build_both
echo %YELLOW%[STEP]%RESET% Ensuring ARM64 target...
rustup target add %TARGET_ARM64%
if errorlevel 1 goto :fail_build
echo %YELLOW%[STEP]%RESET% Building Relay.exe (x64) and Relay-arm64.exe (ARM64) in parallel...
powershell -NoProfile -Command ^
  "$ErrorActionPreference = 'Stop';" ^
  "$dir = (Get-Location).Path;" ^
  "$armDir = Join-Path $dir 'target-arm64';" ^
  "$x64 = Start-Job -ScriptBlock { param($d,$t) Set-Location $d; $o = & cargo build --profile dist --target $t 2>&1; [pscustomobject]@{ Code = $LASTEXITCODE; Out = ($o -join [Environment]::NewLine) } } -ArgumentList $dir, '%TARGET_X64%';" ^
  "$arm = Start-Job -ScriptBlock { param($d,$t,$td) Set-Location $d; $o = & cargo build --profile dist --target $t --target-dir $td 2>&1; [pscustomobject]@{ Code = $LASTEXITCODE; Out = ($o -join [Environment]::NewLine) } } -ArgumentList $dir, '%TARGET_ARM64%', $armDir;" ^
  "$null = Wait-Job $x64, $arm;" ^
  "$rx = Receive-Job $x64; $ra = Receive-Job $arm;" ^
  "Remove-Job $x64, $arm -Force;" ^
  "Write-Host '--- x64 ---'; if ($rx.Out) { Write-Host $rx.Out };" ^
  "Write-Host '--- ARM64 ---'; if ($ra.Out) { Write-Host $ra.Out };" ^
  "if ($rx.Code -ne 0 -or $ra.Code -ne 0) { exit 1 }"
if errorlevel 1 goto :fail_build
popd
if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0dist\Relay.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target\%TARGET_X64%\dist\Relay.exe" "%~dp0Relay.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target-arm64\%TARGET_ARM64%\dist\Relay.exe" "%~dp0dist\Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
copy /Y "%~dp0app\target-arm64\%TARGET_ARM64%\dist\Relay.exe" "%~dp0Relay-arm64.exe" >nul
if errorlevel 1 goto :fail_copy
goto :finalize

:finalize
for /f %%t in ('powershell -NoProfile -Command "[DateTimeOffset]::UtcNow.ToUnixTimeSeconds()"') do set "T_END=%%t"
set /a ELAPSED=T_END-T_START

powershell -NoProfile -Command ^
  "$dist = Join-Path '%~dp0' 'dist';" ^
  "$files = Get-ChildItem $dist -Filter '*.exe' | Sort-Object Name;" ^
  "$lines = foreach ($f in $files) { $h = (Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower(); '{0}  {1}' -f $h, $f.Name; Write-Host ('[SIZE] {0}: {1:N2} MB ({2:N0} bytes)' -f $f.Name, ($f.Length/1MB), $f.Length) };" ^
  "[System.IO.File]::WriteAllLines((Join-Path $dist 'SHA256SUMS.txt'), [string[]]$lines, [System.Text.Encoding]::ASCII);" ^
  "$pdir = Join-Path $env:APPDATA 'Relay\plugins';" ^
  "if (Test-Path $pdir) { $ps = (Get-ChildItem $pdir -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum; Write-Host ('[SIZE] Plugins cache: {0:N2} MB' -f ($ps/1MB)) }"
if errorlevel 1 goto :fail_copy

echo.
echo %GREEN%[OK]%RESET% Build finished in %ELAPSED%s. Checksums written to dist\SHA256SUMS.txt
echo %DIM%Cache kept for fast rebuilds (run "Build.bat clean" to clear).%RESET%
endlocal
exit /b 0

:clean
pushd "%~dp0app"
cargo clean
if exist "%~dp0app\target-arm64" rmdir /s /q "%~dp0app\target-arm64"
popd
echo [OK] Build cache removed.
endlocal
exit /b 0

:fail_build
popd
:fail_copy
echo.
echo %RED%[FAIL]%RESET% Build failed. Cache kept for fast retry.
endlocal
exit /b 1
