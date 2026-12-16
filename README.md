<div align="center">
  <h1>Relay</h1>
  <p><strong>Fast, lightweight native Rust auto clicker &amp; macro studio for Windows 10 &amp; 11.</strong><br />
  Standalone Windows app · ~7 MB RAM · Zero setup wizard · Safe in-app updates</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-18181B?style=flat-square&logo=github&logoColor=white" alt="Download GitHub Releases" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-18181B?style=flat-square&logo=sourceforge&logoColor=white" alt="Download SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/SanderNL10/Relay/build.yml?style=flat-square&label=Build" alt="Build Status" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&label=Version" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-18181B?style=flat-square" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Rust-Native-18181B?style=flat-square&logo=rust&logoColor=white" alt="Rust Native" />
  </p>

  <br />
  <a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">
    <img src="app/assets/trailer-poster.jpg" width="760" alt="Watch Relay v2.3.3 trailer (13s, 1080p)" />
  </a>
  <p><sub><a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">▶ Watch 13s Trailer (1080p MP4)</a> · <a href="app/assets/demo-overview.gif">Interactive walkthrough GIF</a></sub></p>
</div>

---

## Why Relay?

| | |
| :--- | :--- |
| **Ultra-low memory** | Native Rust + Slint software renderer with automatic working-set trimming (~7 MB in Task Manager). |
| **Zero setup wizard** | Single standalone `Relay.exe` (~9 MB) — no installer wizard, no Electron, no .NET, no WebView2. |
| **Clutter-free navigation** | Clean sub-tabs in **Auto Clicker** (`Clicker` · `Options & Bar`), **Macro** (`Steps` · `Speed & Repeat` · `Saved` · `Controls & Bar`), and **Settings** (`General` · `Updates`), with per-macro saved hotkeys & Floating Bar layouts. |
| **Safe, in-app updates** | Optional `+1` badge, **Simple / Advanced** changelogs, live download progress bar, two-click confirmation, SHA-256 verification, and auto-restart. |
| **Real Windows app** | Automatically registers in **Windows Search**, **Start Menu**, and **Installed Apps** (per-user, no admin required, clean uninstall, toggleable in Settings). |

---

## Quick Start

1. Download `Relay.exe` from [GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/).
2. Run `Relay.exe` — no installation required.
3. Pick a speed preset (or run **CPU test**) and press `F6` to start/stop. Press `Shift + Esc` or flick your cursor to the top-left corner anytime for an instant emergency stop.

---

## Features

### Auto Clicker
- **Precision CPS & Presets:** Quick presets (`1`, `10`, `20`, `50`, `100` CPS), decimal CPS or millisecond interval input, live cadence scope, and optional CPS cap.
- **Live CPU Speed Test:** Measures live system CPU load, OS 1 ms timer wake jitter, and click-path overhead to calculate a safe, non-freezing max CPS for your machine.
- **Buttons, Actions & Targets:** Left / Right / Middle · Single / Double / Hold · Current cursor, Fixed coordinate (`Pick` minimizes Relay so you click your real target), or ordered Multi-point sequences.
- **Modes & Timing:** Infinite, Times, or Timed repeat · Toggle, While held, or Burst triggers · Start delay · Optional randomization (±12% timing / ±2 px).

### Macro Studio
- **Live Recording with Real Hold Times:** Press `F7` to record keyboard and mouse input. Automatically captures real key/click hold durations (≥40 ms) and ignores clicks on Relay's own windows.
- **Dedicated Steps, Playback & Presets Views:** Spacious step list with per-step timing inspector (`Hold for`, `Next delay`, quick chips, `Repeat`, `Dup`), clean Playback & Timing settings with anti-freeze floor and timeline preview, and a dedicated Presets manager stored in `%APPDATA%\Relay\macros\` (with automatic legacy v1 macro migration).

### Customizable Floating Bar & Background Mode
<p align="center">
  <img src="app/assets/demo-floating-bar.gif" alt="Relay customizable floating bar" />
</p>

- **Floating Bar HUD:** Always-on-top draggable mini bar that remembers its screen position. Customize widgets (`Status`, `Clicks`, `Speed`, `Click`, `Play`, `Rec`, `Main`) directly inside **Auto Clicker → Options & Bar** or **Macro → Controls & Bar** (saved per macro preset).
- **Background Window Targeting:** Select any open window under **Settings → General** to send clicks and macros without stealing focus (`PostMessageW`).
- **Built-in Safety:** Corner-flick failsafe enabled by default, global `Shift + Esc` emergency stop, duplicate-hotkey protection, two-click destructive confirmations, and optional minimize-to-tray.

---

## Default Hotkeys

Every hotkey can be rebound directly in **Auto Clicker → Options & Bar**, **Macro → Controls & Bar** (saved per macro), or **Settings → General** (`Esc` cancels).

| Action | Default |
| :--- | :--- |
| Auto Clicker start / stop | `F6` |
| Macro record start / stop | `F7` |
| Macro play / stop | `F8` |
| Emergency stop (stops everything) | `Shift + Esc` |

---

## Privacy, Security & Manual Updates

- **Zero telemetry, zero ads:** All settings and macros stay locally in `%APPDATA%\Relay\`.
- **Manual, opt-in updates (`Settings → Updates`):**
  - When **Update notifications** is ON, Relay performs a single read-only check against GitHub Releases on startup and displays a `+1` badge on **Settings** if a newer version exists.
  - Turn **Update notifications** OFF for **100% offline** operation (zero network requests).
  - Relay **never** auto-downloads or auto-installs. Updating requires explicit two-click confirmation, restricts downloads strictly to `https://github.com/SanderNL10/Relay/releases/download/.../Relay.exe`, validates the Windows PE header, and verifies the release's **SHA-256** checksum using native Windows Cryptography (`BCrypt`).
- **Reproducible CI builds:** Every GitHub Release is built directly from this repository on GitHub Actions with its SHA-256 hash published in the release notes.

> Windows SmartScreen may warn on unsigned binaries (*More info → Run anyway*). You can audit the source or build `Relay.exe` yourself in one step below.

---

## Project Layout & Building

```text
├── Relay.exe        # Portable standalone binary
├── Build.bat        # Runs unit + headless UI tests and builds Relay.exe
├── README.txt       # Plain-text quick start
├── README.md        # Documentation
├── LICENSE          # License
└── app/             # Rust crate, Slint UI, and assets
```

Requires Windows 10/11 (`x64`) and stable [Rust](https://rustup.rs/) (MSVC toolchain):

```bat
Build.bat
```

## License

Copyright © 2026 SanderNL10. Personal, non-commercial use only; commercial use, resale, rebranding, or redistribution requires written permission. See [LICENSE](LICENSE).
