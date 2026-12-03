# <img src="assets/logo.svg" width="30" height="30" valign="middle" alt="" /> Relay

[![Build](https://github.com/17kShotsss/Relay/actions/workflows/build.yml/badge.svg)](https://github.com/17kShotsss/Relay/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/17kShotsss/Relay?label=latest&color=1A85D6)](https://github.com/17kShotsss/Relay/releases/latest)
[![License](https://img.shields.io/badge/license-All%20Rights%20Reserved-4b5563)](LICENSE)

Native Windows 10/11 auto clicker and macro utility written in C++20 and WinUI 3.  
Built as a fast, modern replacement for older clickers like OP Auto Clicker and TinyTask without Electron bloat, ads, or 100% CPU spin loops.

[Why Relay](#why-relay) · [Download](#download) · [Hotkeys](#hotkeys) · [Auto Clicker](#auto-clicker) · [Macro Studio](#macro-studio) · [Build](#build-from-source)

---

<p align="center">
  <img src="assets/preview.png" width="580" alt="Relay window" />
</p>

## Why Relay?

Most Windows auto clickers and macro tools are either stuck in 2008 WinForms UI, packed with ads/installers, or freeze your PC the moment you push high CPS. Relay fixes those exact problems:

- **One tool instead of two:** Full auto clicker and editable macro recorder in a single **1.4 MB** executable.
- **Doesn't freeze your PC:** Uses Windows 1 ms multimedia timers, `SendInput` batching, P-core scheduling, and a lock-free stop on a high-priority hotkey thread (plus `Shift + Esc` hardware fallback) so stopping is always instant.
- **Tuned to your actual CPU:** Click **Recommended** to benchmark your cores, clock speed, cache, live load, and timer jitter instead of guessing a CPS cap.
- **No stuck keys in macros:** Tracks every held key and mouse button during playback and releases all of them cleanly if you stop mid-macro.
- **Stays out of your way:** Trims down to ~3–5 MB active working set in the background, with a compact translucent **Mini-HUD** pill and zero ads or telemetry.
- **Verifiable builds:** Every release is compiled publicly from this source tree via GitHub Actions.

## Download

Get the single-file **`Relay.exe`** (1.4 MB) from [Releases](https://github.com/17kShotsss/Relay/releases/latest) and run it directly. No installer, loose DLLs, or VC++ Redistributable required.

- **OS:** Windows 10 (1809+) or Windows 11, x64
- **Runtime:** Windows App Runtime 1.8 (Relay opens Microsoft's one-click install prompt automatically if missing)
- **Memory:** ~3–5 MB active working set when running in the background

> [!NOTE]
> Because `Relay.exe` is currently unsigned, Windows SmartScreen may ask for confirmation on first run (*More info -> Run anyway*). Every commit is also compiled publicly in [GitHub Actions](https://github.com/17kShotsss/Relay/actions/workflows/build.yml).

## Hotkeys

Every binding can be changed inside Relay to any keyboard combo or mouse button (`Middle`, `X1`, `X2`).

| Action | Default |
| :--- | :--- |
| Start / Stop auto clicker | `F6` |
| Start / Stop macro recording | `F7` |
| Play / Stop macro | `F8` |
| Emergency stop | `Shift + Esc` |

Stopping runs lock-free on a high-priority hook thread with a `Shift + Esc` hardware fallback so high CPS never blocks stopping.

## Auto Clicker

- **Interval & CPS:** Edit Hours, Minutes, Seconds, Milliseconds, or CPS interchangeably. Uncapped by default, or set your own CPS cap.
- **CPU-tuned speed cap:** Click **Recommended** to benchmark your physical cores, logical threads, clock GHz, L1/L2/L3 cache, live CPU load, and Windows timer jitter — computes a smooth cap purely from your hardware with no hardcoded ceiling.
- **Buttons & actions:** Left, Right, Middle, X1, and X2; Single, Double, Triple, and Press-and-Hold (`Triple > Double > Single`).
- **Triggers & repeat:** Toggle, Hold-to-Click, or Burst; repeat until stopped, N times, or timed duration with optional start delay.
- **Targeting:** Follow cursor, fixed screen coordinates (with a full-desktop crosshair picker), or multi-point sequences.
- **Human-like timing:** Optional toggle for Gaussian interval variance, press-to-release hold duration, and 1–3 px drift.

## Macro Studio

- **Filtered capture:** Record clicks, scroll wheel, keyboard keys/combos, optional mouse paths, and delays while ignoring Relay's own windows.
- **Step editor:** Add, edit, duplicate, reorder, delete, or re-pick coordinates for any step.
- **Playback & library:** Speed multiplier (`0.25x–4x` or custom), loop count / duration / infinite loop, and JSON persistence in `%APPDATA%`.
- **Profiles & HUD:** Save Auto Clicker and Macro presets separately, and toggle the always-on-top **Mini-HUD** pill to see live state, CPS, and your active Start/Stop keybind.

## Build from Source

Requires Windows 10/11 (x64) and Visual Studio / Build Tools with the **Desktop development with C++** workload (MSVC, Windows SDK, CMake, Ninja). Having the .NET SDK installed lets `build.bat` auto-restore the Windows App SDK 1.8 NuGet packages on a fresh machine.

```bat
:: Release build (/O2 /LTCG + static CRT), unit tests, and standalone Relay.exe
build.bat

:: Incremental build & launch (falls back to prebuilt Relay.exe if MSVC is absent)
start.bat
```

## License

Copyright (c) 2026 17kShotsss. All rights reserved. Free for personal use; redistribution, rebranding, or commercial use is prohibited without written permission. See [LICENSE](LICENSE).
