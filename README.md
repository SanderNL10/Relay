# Relay

Minimal, native Rust auto clicker and macro studio for Windows 10 & 11. Single portable `.exe`, zero runtime dependencies, 100% offline.

[![Download GitHub](https://img.shields.io/badge/Download-GitHub_Releases-18181B?style=flat-square&logo=github&logoColor=white)](https://github.com/SanderNL10/Relay/releases/latest)
[![Download SourceForge](https://img.shields.io/badge/Download-SourceForge-18181B?style=flat-square&logo=sourceforge&logoColor=white)](https://sourceforge.net/projects/relay/)
[![Build](https://img.shields.io/github/actions/workflow/status/SanderNL10/Relay/build.yml?style=flat-square&label=Build)](https://github.com/SanderNL10/Relay/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&label=Version)](https://github.com/SanderNL10/Relay/releases/latest)
![Windows 10/11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-18181B?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-Native-18181B?style=flat-square&logo=rust&logoColor=white)

<p align="center">
  <img src="app/assets/preview.png" width="680" alt="Relay v2.2.0 interface" />
</p>

## Quick Start

1. Download `Relay.exe` from [GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/).
2. Run `Relay.exe` — no installer, no .NET, no WebView2.
3. Set your speed (or run **CPU test**) and press `F6` to start/stop. Press `Shift + Esc` or flick your cursor to the top-left corner anytime for an instant emergency stop.

## Features

### Auto Clicker
- **Precision CPS & Presets:** Quick presets (`1`, `10`, `20`, `50`, `100` CPS), decimal CPS or millisecond interval input, live cadence preview, and optional CPS cap.
- **Live CPU Speed Test:** Measures real-time system CPU load, OS 1 ms timer wake jitter, and click-path overhead to calculate a safe, non-freezing max CPS for your machine.
- **Buttons, Actions & Targets:** Left / Right / Middle · Single / Double / Hold · Current cursor, Fixed coordinate (`Pick` minimizes Relay so you click your actual target), or ordered Multi-point sequences.
- **Modes & Timing:** Infinite, Times, or Timed repeat · Toggle, While held, or Burst triggers · Start delay · Optional randomization (±12% timing / ±2 px).

### Macro Studio
- **Live Recording with Real Hold Times:** Press `F7` to record keyboard and mouse input. Automatically captures real key/click hold durations (≥40 ms) and ignores clicks on Relay's own windows.
- **Per-Step Timing Editor:** Click any step to edit its key, `Hold for` duration (up to 60s, with `25 / 100 / 500 / 1s / 2s` quick chips), `Next delay` before the following step (`0 / 50 / 250 / 1s` chips), Repeat count, or duplicate it with `Dup`.
- **Clean Playback & Anti-Freeze:** Loops infinitely by default (`Infinite`, `Times`, or `Timed`), speed multiplier, `Humanize` jitter across waits/holds/gaps, and an anti-freeze floor so tight loops never lock up Windows input.
- **Presets:** Starts on a clean default slot; save, load, and manage local presets in `%APPDATA%\Relay\macros\` (with automatic migration for legacy v1 macros).

### Floating Bar & Background Mode
- **Customizable Floating Bar:** Always-on-top draggable mini HUD that remembers its screen position. Toggle individual widgets (`Status`, `Clicks`, `CPS`, `Click`, `Play`, `Rec`, `Open`) with a live preview in Settings.
- **Background Window Targeting:** Pick any open window from the dropdown to send clicks, macros, and periodic anti-AFK keys without stealing focus (`PostMessageW`).
- **Safety & Tray:** Corner-flick failsafe enabled by default, global `Shift + Esc` emergency stop, duplicate-hotkey protection, two-click destructive confirmations, and optional minimize-to-tray.

## Default Hotkeys

All hotkeys can be rebound in **Settings** (`Esc` or re-click cancels).

| Action | Default |
| :--- | :--- |
| Auto Clicker start / stop | `F6` |
| Macro record start / stop | `F7` |
| Macro play / stop | `F8` |
| Emergency stop (stops everything) | `Shift + Esc` |

## Privacy & Verification

- **100% local & offline:** Zero network calls, zero telemetry, zero ads. Settings and macros live in `%APPDATA%\Relay\`.
- **Reproducible CI builds:** Every GitHub Release is compiled from this repository on GitHub Actions with a SHA-256 checksum.

> Windows SmartScreen may warn on unsigned binaries (*More info -> Run anyway*). You can audit the source or build `Relay.exe` yourself in one step below.

## Project Layout & Building

```text
├── Relay.exe        # Portable standalone binary
├── build.bat        # Runs unit + headless UI tests and builds Relay.exe
├── README.txt       # Plain-text quick start
├── README.md        # Documentation
├── LICENSE          # License
└── app/             # Rust crate, Slint UI, and assets
```

Requires Windows 10/11 (`x64`) and stable [Rust](https://rustup.rs/) (MSVC toolchain):

```bat
build.bat
```

## License

Copyright © 2026 SanderNL10. Personal, non-commercial use only; commercial use, resale, rebranding, or redistribution requires written permission. See [LICENSE](LICENSE).
