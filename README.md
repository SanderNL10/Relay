<div align="center">

# Relay

**Native C++20 auto clicker and macro utility for Windows 10 & 11.**

[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0F6CBD?style=flat-square)](https://github.com/17kShotsss/Relay/releases/latest)
[![C++20](https://img.shields.io/badge/C%2B%2B-20%20%2F%20WinUI%203-1A85D6?style=flat-square)](#building-from-source)
[![License: MIT](https://img.shields.io/badge/License-MIT-2B2D31?style=flat-square)](LICENSE)

[Download Latest Release (`Relay.exe`)](https://github.com/17kShotsss/Relay/releases/latest)

</div>

---

## Overview

Relay combines a precision auto clicker and a full macro recorder/editor inside a single lightweight WinUI 3 desktop application with a translucent dark-blue Acrylic interface.

It is written in modern C++20 with zero third-party dependencies, statically linked against the C++ runtime, and ships as a single **1.4 MB** executable.

## Features

### Auto Clicker
- **Synchronized timing**: edit Hours, Minutes, Seconds, Milliseconds, or CPS interchangeably, or pick from quick presets (`1` to `120 CPS`).
- **Custom speed cap & CPU profiler**: set your own CPS cap or click **Recommended** to benchmark your CPU (cores/threads, clock GHz, L1/L2/L3 cache, live load, and OS timer jitter) for a smooth, zero-drop cap.
- **Click modes**: Left, Right, Middle, X1, and X2 buttons; Single, Double, Triple, and Press-and-Hold actions (`Triple > Double > Single` throughput).
- **Trigger & repeat modes**: Toggle, Hold-to-Click, or Burst of N clicks; repeat until stopped, N times, or for a timed duration, with optional start delay.
- **Cursor targeting**: Follow current cursor, pick a fixed physical screen coordinate with the full-desktop crosshair overlay, or run a multi-point sequence.
- **Human-like timing**: optional toggle that varies click cadence (Gaussian jitter), press-to-release hold duration, and 1–3 px position drift.

### Macro Recorder & Editor
- **Filtered capture**: record clicks, scroll wheel, keyboard keys/combos, optional mouse paths, and delays while automatically ignoring Relay's own windows.
- **Step timeline editor**: insert, duplicate, reorder, delete, or inline-edit any step (including re-picking screen coordinates).
- **Playback**: adjustable speed multiplier (`0.25x`–`4x` or custom), loop count / duration / infinite repeat, and JSON macro library persistence in `%APPDATA%\BluePulseAutoClicker`.

### Interface & Safety
- **Fluent 2 translucent Acrylic UI** with a toggleable always-on-top **Mini-HUD** pill displaying live state, CPS, and active Start/Stop keybind.
- **Customizable global hotkeys**: bind any keyboard combo or mouse button (Middle, X1, X2) for Start/Stop, Macro Record, Macro Play/Stop, and Emergency Stop.
- **Scoped profiles**: save and load **Auto Clicker** or **Macro** presets independently in `%APPDATA%`.
- **Responsive under load**: lock-free `RequestStopFast()` on a high-priority hotkey thread, `Shift+Esc` hardware kill-switch, Windows `timeBeginPeriod(1)` + `steady_clock` drift-free scheduling, `SendInput` batching, and automatic working-set memory trimming (~3–5 MB active working set when idle).

---

## Download

Grab the standalone executable from [Releases](https://github.com/17kShotsss/Relay/releases/latest):

1. Download **`Relay.exe`**.
2. Run it directly — no installation, no extra DLLs, and no VC++ Redistributable required.

> **Note:** Relay uses the Windows App SDK 1.8 runtime. If it is not already installed on your PC, Relay will automatically show Microsoft's one-click install prompt on first launch. Because the binary is currently unsigned, Windows SmartScreen may ask for confirmation (*More info → Run anyway*).

---

## Default Hotkeys

| Action | Default | Customizable |
| :--- | :--- | :--- |
| Start / Stop Auto Clicker | `F6` | Yes (keyboard or mouse X1/X2/Middle) |
| Macro Record / Stop | `F7` | Yes |
| Macro Play / Stop | `F8` | Yes |
| Emergency Stop | `Shift + Esc` | Yes (plus hardware fallback) |

---

## Building from Source

### Prerequisites
- Windows 10 (1809+) or Windows 11 (x64)
- Visual Studio 2022 / Build Tools with the **Desktop development with C++** workload (MSVC + Windows 10/11 SDK + CMake + Ninja)
- .NET SDK (only needed once on a fresh machine so `build.bat` can restore Windows App SDK 1.8 NuGet packages automatically)

### Build & Run
```bat
:: Configure, build Release (LTCG + static CRT), run unit tests, and output Relay.exe
build.bat

:: Incremental build & launch from source (falls back to prebuilt Relay.exe if MSVC is absent)
start.bat
```

---

## Project Layout

```text
├── CMakeLists.txt           # CMake + C++/WinRT projection & LTCG release build
├── app.manifest             # Per-Monitor V2 DPI awareness manifest
├── app.rc.in                # Version metadata & embedded runtime bootstrapper
├── build.bat                # Universal CLI build, test & package script
├── start.bat                # Fast incremental source launcher
├── src/
│   ├── main.cpp             # Entry point & Windows App Runtime initialization
│   ├── core/                # Shared types, high-res timer/CPU profiler, pacing, JSON storage
│   ├── engine/              # AutoClickerEngine & MacroEngine worker threads
│   ├── win32/               # SendInput batching, DPI, LL hotkeys, tray, screen picker
│   └── ui/                  # WinUI 3 Acrylic MainWindow, AutoClickerView, MacroView, MiniHud
└── tests/
    └── EngineTests.cpp      # Timer precision, CPU benchmark, pacing, JSON & DPI verification
```

---

## License

Released under the [MIT License](LICENSE).
