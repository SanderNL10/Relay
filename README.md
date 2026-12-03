# <img src="assets/logo.svg" width="28" height="28" valign="middle" alt="" /> Relay

[![Build](https://github.com/17kShotsss/Relay/actions/workflows/build.yml/badge.svg)](https://github.com/17kShotsss/Relay/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/17kShotsss/Relay?label=download&color=1A85D6)](https://github.com/17kShotsss/Relay/releases/latest)

A native Windows 10/11 auto clicker and macro recorder written in C++20 and WinUI 3.

Built as a cleaner, faster replacement for older clickers like OP Auto Clicker, without Electron overhead or 100% CPU spin loops. Ships as a single 1.4 MB executable and trims down to ~3-5 MB active working set when running in the background.

<img src="assets/preview.png" width="560" alt="Relay main window" />

## Download

Get the standalone `Relay.exe` from [Releases](https://github.com/17kShotsss/Relay/releases/latest). No installer, loose DLLs, or VC++ Redistributable needed.

If your PC does not have Microsoft's Windows App Runtime 1.8 installed yet, Relay prompts you to install it on first launch. Because the binary is unsigned, Windows SmartScreen may ask you to confirm (*More info -> Run anyway*).

## What it does

**Auto Clicker**
- Synced Hours / Minutes / Seconds / Milliseconds / CPS inputs. Uncapped by default, or set a custom CPS limit.
- **Recommended** CPU benchmark: measures your physical cores, threads, clock speed, L1/L2/L3 cache, live CPU load, and Windows timer jitter, then picks a smooth cap (40-400 CPS) so clicks don't drop or lag your PC.
- Left, Right, Middle, X1, and X2 mouse buttons.
- Single, Double, Triple, and Press-and-Hold actions (Triple runs faster than Double, Double faster than Single).
- Toggle, Hold-to-Click, and Burst triggers; repeat until stopped, N times, or for a set duration.
- Follow cursor, fixed screen coordinates (with a full-desktop crosshair picker), or multi-point sequences.
- Optional **Human-like timing** toggle (slight timing variance, hold duration, and 1-3 px drift).

**Macro Recorder & Editor**
- Records clicks, scroll wheel, keyboard keys/combos, optional mouse movement paths, and delays while ignoring Relay's own windows.
- Editable step list: add, edit, duplicate, reorder, delete, or re-pick coordinates.
- Speed multiplier (0.25x-4x or custom), loop count / duration / infinite repeat, and saved macros in `%APPDATA%`.

**UI & Controls**
- Dark translucent blue Acrylic window with a toggleable always-on-top **Mini-HUD** showing live state, CPS, and your Start/Stop keybind.
- Separate **Auto Clicker** and **Macro** profiles saved in `%APPDATA%`.
- Lock-free stop directly on the high-priority hotkey thread plus a hardware `Shift+Esc` kill-switch so high CPS never locks out stopping.

## Default hotkeys

All bindings can be changed in Relay to any keyboard combo or mouse button (`Middle`, `X1`, `X2`).

- `F6` : Start / Stop auto clicker
- `F7` : Start / Stop macro recording
- `F8` : Play / Stop macro
- `Shift + Esc` : Emergency stop

## Building from source

Needs Windows 10/11 (x64) and Visual Studio / Build Tools with the **Desktop development with C++** workload (MSVC, Windows SDK, CMake, Ninja). On a fresh machine, having the .NET SDK installed lets `build.bat` auto-restore the Windows App SDK 1.8 NuGet packages.

```bat
build.bat
```

`build.bat` configures CMake with Ninja, compiles Release with `/O2 /LTCG` and static CRT (`/MT`), runs the unit tests (`tests/EngineTests.cpp`), and outputs `Relay.exe`.

`start.bat` does an incremental build and launches directly (or falls back to the prebuilt `Relay.exe` if Visual Studio isn't installed).

## License

[MIT](LICENSE)
