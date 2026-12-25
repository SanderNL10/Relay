<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay</h1>
  <p><strong>Portable auto clicker, macro recorder, and screen-trigger automation tool for Windows 10 &amp; 11 (x64 and ARM64).</strong><br />
  Single portable executable built in Rust + Slint: <code>Relay.exe</code> for x64 and <code>Relay-arm64.exe</code> for Windows 11 on ARM64.</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="Download Relay from GitHub Releases" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download Relay from SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64%20%2B%20ARM64-222222?style=flat-square" alt="Windows 10/11 x64 + ARM64" />
    <img src="https://img.shields.io/badge/Rust%20%2B%20Slint-Native-222222?style=flat-square&logo=rust&logoColor=white" alt="Rust + Slint" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <img src="app/assets/clicker.png" width="840" alt="Relay v2.13.1 Auto Clicker interface" />
</div>

---

## Download for your PC

Relay builds natively for **Windows x64** (Intel/AMD) and **Windows ARM64** (Snapdragon and other ARM PCs):

| Your PC | File | GitHub Releases | SourceForge |
| :--- | :--- | :--- | :--- |
| Windows 10/11 x64 | `Relay.exe` | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) | [Download](https://sourceforge.net/projects/relay/files/latest/download) (default) |
| Windows 11 on ARM64 | `Relay-arm64.exe` | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) | [Files → latest version](https://sourceforge.net/projects/relay/files/) |

On SourceForge, the main **Download** button serves the x64 binary. ARM64 users: open **Files**, enter the latest version folder, and download `Relay-arm64.exe`. Both binaries are attached to every GitHub release with SHA-256 hashes.

---

## Architecture & Engine Summary

Relay is compiled as a single portable Rust binary using the Slint `winit` backend and software renderer, with direct `windows-sys` bindings for Win32 automation:

- **Hybrid Win32 waitable timer pacing (`clicker_engine.rs`):** Schedules clicks with `CreateWaitableTimerExW` (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, with a plain anonymous timer fallback on older Windows 10 builds), spinning only during the final 150 µs (`spin_loop`). Opts out of Windows power throttling and wraps timer, event, and mouse-button states in RAII guards.
- **Screen capture, 3D cutout & multi-scale matching (`color_scan.rs`):** Uses `CreateDIBSection` + `BitBlt` in physical virtual-screen coordinates. Post-capture cutout floods inward from all four borders to strip solid or multi-color 3D backgrounds and stray corner specks, then extracts up to 32 sparse high-contrast anchor points (`2` fast-reject anchors). Scans at exact `1.0x` first, then falls back through scaled anchor plans (`78%`, `85%`, `92%`, `108%`, `115%`, `124%`) and a brightness-adapted pass.
- **Zero-dependency 29-language i18n (`i18n/mod.rs`, `i18n/flags.rs`):** Embeds all 29 JSON translation catalogs at compile time with English fallback. Includes a pure-Rust 40×28 RGBA flag rasterizer (because Segoe UI Emoji omits country flag glyphs) and per-script Windows font selection (`Microsoft YaHei UI`, `Microsoft JhengHei UI`, `Yu Gothic UI`, `Malgun Gothic`, `Nirmala UI`, `Leelawadee UI`, `Segoe UI`) with TTF/TTC cap-height metric scaling and weight normalization.
- **SHA-256 verified auto-updater (`updater.rs`):** Optional release checks run over `WinHttp` with automatic proxy support, strict GitHub Releases URL prefix validation, a 50 MB download cap, and `BCrypt` SHA-256 verification against the asset-specific hash (`Relay.exe` / `Relay-x64.exe` on x64, `Relay-arm64.exe` on ARM64).

---

## Features

| Feature | What it does |
| :--- | :--- |
| **Auto Clicker** | Uncapped click rate (**no CPS cap**): enter any custom rate or pick `1`, `10`, `20`, `50`, or `100` presets. Optional Speed cap. Left, right, or middle button; single, double, or hold actions. On/Off, Hold-key, or Burst triggers; infinite, count, or timer repeat; natural pace jitter and start delay (up to 60 s). |
| **Smooth Speed Test** | Runs a 2.4 s benchmark of live CPU load, Windows timer latency, and click-path cost, then recommends a smooth rate between `15` and `300` clicks/s that applies in one click. |
| **Multi-Spot Overlay** | Click at the cursor, lock one fixed coordinate, or chain multiple points on a dimmed virtual-screen overlay. Right-click any point to remove it. |
| **Frozen-Screen Object Picker & Trigger** | Freeze the screen, click any UI element or object to auto-select it (or drag a box), and strip solid or 3D backgrounds. Search full screen or a chosen region with multi-scale matching, configurable tolerance (`Exact`, `Close`, `Loose`), poll interval, cooldown, and either **Keep watching** or **Stop**. Action can click the match or run a macro. |
| **Macro Recorder & Editor** | Records mouse and keyboard input while preserving real key hold durations. Edit plain-language steps, add random wait ranges, rename click steps, duplicate, reorder, or toggle individual steps. Supports speed multiplier, natural timing jitter, repeat modes (until stopped, loop count, timed), run preview timeline, and anti-freeze safety pause. |
| **Presets & JSON Export / Import** | Save macros as reusable presets or export and import readable `.json` files for backup and sharing. |
| **Background Window Mode** | Target any open window in **Settings → General** to send clicks and macros without stealing focus. |
| **Floating Mini Bar** | Always-on-top, draggable mini bar with toggleable widgets: `Status`, `Clicks`, `Speed`, `Click`, `Play`, `Rec`, and `Open`. |
| **Hotkeys & Safety Controls** | Rebindable global hotkeys (defaults: `F6` clicker, `F7` record, `F8` play, `F9` trigger, `Shift+Esc` emergency stop). Includes corner-flick failsafe, Sounds and Effects toggles, minimize to system tray, and optional Start Menu / Windows Search registration. |
| **29 Languages** | Searchable language picker with flag icons in **Settings → General** (search by English name, native name, code, country alias, or flag emoji): English, Chinese (Simplified & Traditional), Russian, German, Polish, Spanish, French, Italian, Portuguese, Japanese, Korean, Dutch, Ukrainian, Czech, Bulgarian, Hungarian, Greek, Romanian, Swedish, Danish, Norwegian, Finnish, Turkish, Arabic, Hindi, Vietnamese, Thai, and Indonesian. |

<div align="center">
  <table>
    <tr>
      <td align="center"><img src="app/assets/trigger.png" width="420" alt="Relay Screen Trigger tab" /><br /><sub>Screen Trigger</sub></td>
      <td align="center"><img src="app/assets/macro.png" width="420" alt="Relay Macro Recorder &amp; Editor tab" /><br /><sub>Macro Recorder &amp; Editor</sub></td>
    </tr>
    <tr>
      <td align="center"><img src="app/assets/settings_languages.png" width="420" alt="Relay Settings with 29-language searchable picker" /><br /><sub>Settings &amp; 29 Languages</sub></td>
      <td align="center"><img src="app/assets/plugins.png" width="420" alt="Relay Plugins tab" /><br /><sub>Plugins</sub></td>
    </tr>
  </table>
</div>

---

## Quick Start

1. Download Relay for your PC from the table above, **[GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest)**, or **[SourceForge](https://sourceforge.net/projects/relay/)**.
   - `Relay.exe` — Windows 10/11 x64 (default download on both sites)
   - `Relay-arm64.exe` — Windows 11 on ARM64 (same release page or SourceForge Files folder)
2. Run the executable directly (no installer required).
3. Pick a speed preset, record a macro, or configure a screen trigger.

> **Use at your own risk:** some games with anti-cheat may detect auto clickers, macros, or screen triggers.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). Full source code is in `app/src/` if you want to inspect it or build it yourself.

---

## Project Layout &amp; Building

```text
├── app/
│   ├── src/          # Rust engine (clicker_engine, engine, color_scan, overlay, callbacks_*, storage, updater, i18n)
│   ├── ui/           # Slint UI (clicker_tab, macro_tab, color_tab, settings_tab, floating_bar)
│   └── assets/       # Icon and screenshots
├── build.bat         # Tests + builds x64 (default), ARM64, both (release), or clean
└── LICENSE           # Source-Available Non-Commercial License
```

### Prerequisites

- Windows 10 or 11 (`x64`) for `Relay.exe`, or Windows 11 on ARM64 for `Relay-arm64.exe`.
- [Rust](https://rustup.rs/) stable MSVC toolchain (`x86_64-pc-windows-msvc` for x64, `aarch64-pc-windows-msvc` for ARM64).
- Visual Studio Build Tools 2022 or newer with the **Desktop development with C++** workload (supplies the MSVC linker and Windows SDK). To cross-compile ARM64 on an x64 PC, add the **MSVC ARM64 build tools** component.
- An internet connection for the first build so Cargo can download crates pinned in `app/Cargo.lock`.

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

`build.bat` runs `cargo test --profile release-fast`, builds x64 with `cargo build --release --target x86_64-pc-windows-msvc`, copies it to `Relay.exe` in the repository root, and keeps `app\target` cached for fast incremental rebuilds. A `Relay.exe` in the repository root and exit code 0 mean the build passed.

Other modes:

```bat
build.bat x64      :: x64 only (same as build.bat)
build.bat arm64    :: ARM64 only; copies Relay-arm64.exe to the repository root
build.bat release  :: tests, then builds both into dist\Relay.exe and dist\Relay-arm64.exe
build.bat clean    :: removes app\target build cache manually
```

`build.bat release` installs the `aarch64-pc-windows-msvc` target when needed. `release.ps1 vX.Y.Z` publishes both files, their labels, and both SHA-256 hashes to GitHub Releases. Every release includes:

- `Relay.exe` — x64, default download (keeps older installed builds able to auto-update)
- `Relay-arm64.exe` — ARM64

On SourceForge, upload both files to the same release folder. In **Files → info** on `Relay.exe`, set **Default download for: Windows** so the main Download button serves x64, and keep `Relay-arm64.exe` beside it.

Manual equivalent:

```bat
cd app
cargo test --profile release-fast
cargo build --release --target x86_64-pc-windows-msvc
rustup target add aarch64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc
```

The release profile uses `opt-level = 3`, parallel ThinLTO (`lto = "thin"`), `codegen-units = 16`, stripped symbols, and `panic = "abort"` (`app/Cargo.toml`), while `release-fast` uses `incremental = true` for fast test and edit cycles. Dependencies are limited to `serde`, `serde_json`, `slint` (`winit` backend + software renderer), and `windows-sys`, plus `slint-build` and `winresource` at build time. The in-app updater picks `Relay-arm64.exe` on ARM64 PCs and `Relay.exe` (or `Relay-x64.exe`) on x64 PCs, checking the SHA-256 hash for that exact file.

---

## License

Copyright © 2026 SanderNL10. **Source-Available Non-Commercial License.** You may fork, modify, and share non-commercial builds with attribution. Commercial use, reselling, or paid redistribution requires written permission. See [LICENSE](LICENSE).
