<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay</h1>
  <p><strong>Portable auto clicker and macro recorder for Windows 10 &amp; 11 on x64 and ARM64. Freeze your screen, pick any button or object, and Relay clicks it when it appears.</strong><br />
  One portable executable, no installer: <code>Relay.exe</code> for x64 and <code>Relay-arm64.exe</code> for Windows 11 on ARM64.</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="Download Relay from GitHub Releases" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download Relay from SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64%20%2B%20ARM64-222222?style=flat-square" alt="Windows 10/11 x64 + ARM64" />
    <img src="https://img.shields.io/badge/Rust%20%2B%20Slint-Native-222222?style=flat-square&logo=rust&logoColor=white" alt="Rust + Slint" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">
    <img src="app/assets/trailer.gif" width="840" alt="Relay auto clicker and macro recorder demo" />
  </a>
  <p><sub><a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">Watch with sound (15 s, 1080p 60fps MP4)</a></sub></p>
</div>

---

## Download for your PC

Relay is available for both **Windows x64** (Intel/AMD) and **Windows ARM64** (Snapdragon and other ARM PCs). Pick the file that matches your PC:

| Your PC | File | GitHub Releases | SourceForge |
| :--- | :--- | :--- | :--- |
| Windows 10/11 x64 | `Relay.exe` | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) | [Download](https://sourceforge.net/projects/relay/files/latest/download) (default) |
| Windows 11 on ARM64 | `Relay-arm64.exe` | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) | [Files → latest version](https://sourceforge.net/projects/relay/files/) |

On SourceForge, the main **Download** button gives the x64 file. ARM64 users: open **Files**, enter the latest version folder, and download `Relay-arm64.exe`. Both builds are also attached to every GitHub release.

---

## Why people pick Relay

Relay ships as one portable Rust executable for Windows 10 and 11 (x64, plus a native ARM64 build for Windows 11 on ARM). Click at high speed, record keyboard and mouse macros with real hold times, or freeze your screen to pick any button, popup, or object. Relay cuts it out from the background, then finds and clicks it or runs a macro whenever it appears.

- **One portable file (~14.9 MB x64):** Run it from any folder or USB drive. Nothing installs, nothing lingers after you close it.
- **Zero telemetry or ads:** No accounts, no tracking, no bundled offers. Only optional `SHA-256`-verified update checks against GitHub Releases.
- **Built for real tasks:** Fast enough for gaming, UI testing, and repetitive Windows desktop workflows.

---

## Features

| Feature | What it does |
| :--- | :--- |
| **Auto Clicker** | Any click speed with **no CPS cap**: type a custom rate or pick a `1`, `10`, `20`, `50`, or `100` preset. Optional Speed cap. Left, right, or middle button. Single, double, or hold clicks. On/Off, Hold-key, or Burst triggers; infinite, count, or timed repeat; humanize jitter and start delay. |
| **Smooth Speed Test** | Runs a 2.4 s test of live CPU load, Windows timer latency, and click-path cost, then finds the fastest click speed your PC can hold without stutter and applies it in one click (15-300 clicks/s). |
| **Multi-Spot Overlay** | Click at your cursor, lock one coordinate, or chain multiple spots on a dimmed overlay. Right-click any spot to remove it. |
| **On-Screen Object Picker** | Freeze your screen like a screenshot, click any button or popup to auto-select it (or drag a box), and Relay cuts it out from solid or 3D backgrounds to find and click it—or run a macro—whenever it appears on screen or in a picked area. |
| **Macro Recorder &amp; Editor** | Record mouse and keyboard input (keeps real key hold durations). Edit steps in plain language (`Press E`, `Click "Buy"`, `Wait 150 ms`, `Type text`) with random wait ranges. |
| **JSON Macro Export / Import** | Save macros as presets, or export and import them as clean `.json` files to share or back up. |
| **Background Window Mode** | Target any open window in **Settings → General** to send clicks and macros without stealing focus. |
| **Floating Mini Bar** | Always-on-top draggable bar with toggleable widgets (`Status`, `Clicks`, `Speed`, `Click`, `Play`, `Rec`, `Open`). |
| **Optional Safety Controls** | Emergency stop, corner-flick failsafe, and Sounds / Effects toggles you can turn on or off anytime. |
| **29 Languages** | Searchable language selector with country flags in **Settings → General**. Instant full-app translation with zero external i18n libraries. |

<div align="center">
  <img src="app/assets/trigger.png" width="760" alt="Relay Trigger tab with Find image and Run macro picker" />
</div>

---

## Quick Start

1. Download Relay for your PC from the table above, **[GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest)**, or **[SourceForge](https://sourceforge.net/projects/relay/)**.
   - `Relay.exe` — Windows 10/11 x64 (default download on both sites)
   - `Relay-arm64.exe` — Windows 11 on ARM64 (same release page or SourceForge Files folder)
2. Run the file for your PC (no installer needed).
3. Pick a speed preset, record a macro, or set a screen trigger.

> **Use at your own risk:** some games with anti-cheat may detect auto clickers, macros, or screen triggers.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). Full source code is in `app/src/` if you want to inspect it or build it yourself.

---

## Project Layout &amp; Building

```text
├── app/
│   ├── src/          # Rust engine (clicker_engine, engine, color_scan, overlay, callbacks_*, storage, updater)
│   ├── ui/           # Slint UI (clicker_tab, macro_tab, color_tab, settings_tab, floating_bar)
│   └── assets/       # Icon, screenshots, and trailer media
├── build.bat         # Tests + builds x64 (default), ARM64, or both (release)
└── LICENSE           # Source-Available Non-Commercial License
```

### Prerequisites

- Windows 10 or 11 (`x64`) for `Relay.exe`, or Windows 11 on ARM64 for `Relay-arm64.exe`.
- [Rust](https://rustup.rs/) stable MSVC toolchain. The x64 target is `x86_64-pc-windows-msvc`; the ARM64 target is `aarch64-pc-windows-msvc`.
- Visual Studio Build Tools 2022 or newer with the **Desktop development with C++** workload. This supplies the MSVC linker and Windows SDK that Rust needs; `rustup` does not install them. To build the ARM64 target on an x64 PC, also add the **MSVC ARM64 build tools** component.
- An internet connection for the first build, so Cargo can download the crates pinned in `app/Cargo.lock`.

Check the toolchain:

```bat
rustup default stable-x86_64-pc-windows-msvc
rustc --version
cargo --version
```

### Build from source

From the repository root:

```bat
git clone https://github.com/SanderNL10/Relay.git
cd Relay
build.bat
```

`build.bat` runs `cargo test --profile release-fast`, builds x64 with `cargo build --release --target x86_64-pc-windows-msvc`, copies it to `Relay.exe` in the repository root, then runs `cargo clean` in `app/` to remove build files. A `Relay.exe` in the repository root and exit code 0 mean the build passed. Verified with `rustc 1.100.1` and `cargo 1.100.1` on Windows 11 x64.

Other modes:

```bat
build.bat x64      :: x64 only (same as build.bat)
build.bat arm64    :: ARM64 only; copies Relay-arm64.exe to the repository root
build.bat release  :: tests, then builds both into dist\Relay.exe and dist\Relay-arm64.exe
```

`build.bat release` installs the `aarch64-pc-windows-msvc` target when needed. `release.ps1 vX.Y.Z` publishes both files, their labels and both SHA-256 hashes to GitHub Releases. Every release should include:

- `Relay.exe` — x64, default download (also keeps older installed builds able to auto-update)
- `Relay-arm64.exe` — ARM64

On SourceForge, upload both files to the same release folder. In **Files → info** on `Relay.exe`, set **Default download for: Windows** so the main Download button gives x64, and keep `Relay-arm64.exe` beside it.

Manual equivalent:

```bat
cd app
cargo test --profile release-fast
cargo build --release --target x86_64-pc-windows-msvc
rustup target add aarch64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc
```

The release profile uses `opt-level = 3`, fat LTO, one codegen unit, stripped symbols, and abort-on-panic (`app/Cargo.toml`). The only dependencies are the crates in `app/Cargo.toml`: `serde`, `serde_json`, `slint` (winit backend + software renderer), and `windows-sys`, plus `slint-build` and `winresource` at build time. The in-app updater picks `Relay-arm64.exe` on ARM64 PCs and `Relay.exe` (or `Relay-x64.exe`) on x64 PCs, and checks the hash for that exact file.

---

## License

Copyright © 2026 SanderNL10. **Source-Available Non-Commercial License.** You may fork, modify, and share non-commercial builds with attribution. Commercial use, reselling, or paid redistribution requires written permission. See [LICENSE](LICENSE).
