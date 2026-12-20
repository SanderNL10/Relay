<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay</h1>
  <p><strong>Portable auto clicker and macro recorder for Windows 10 &amp; 11. Freeze your screen, pick any button or object, and Relay clicks it when it appears.</strong><br />
  Single ~11 MB <code>Relay.exe</code>. Portable executable, no installer.</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="Download Relay from GitHub Releases" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download Relay from SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-222222?style=flat-square" alt="Windows 10/11 x64" />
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

## Why people pick Relay

Relay ships as one portable Rust executable for Windows 10 and 11. Click at high speed, record keyboard and mouse macros with real hold times, or freeze your screen to pick any button, popup, or object. Relay cuts it out from the background, then finds and clicks it or runs a macro whenever it appears.

- **One portable file (~10.9 MB):** Run it from any folder or USB drive. Nothing installs, nothing lingers after you close it.
- **Zero telemetry or ads:** No accounts, no tracking, no bundled offers. Only optional `SHA-256`-verified update checks against GitHub Releases.
- **Built for real tasks:** Fast enough for gaming, UI testing, and repetitive Windows desktop workflows.

---

## Features

| Feature | What it does |
| :--- | :--- |
| **Auto Clicker** | Uncapped `Max` hardware CPS (`0 ms`), custom CPS, or sub-millisecond intervals (`1`, `10`, `20`, `50`, `100`, `Max` presets). Left, right, or middle button. Single, double, or hold. Toggle, hold-key, or burst modes. |
| **Multi-Spot Overlay** | Click at your cursor, lock one coordinate, or chain multiple spots on a dimmed overlay. Right-click any spot to remove it. |
| **On-Screen Object Picker** | Freeze your screen like a screenshot, click any button or popup to auto-select it (or drag a box), and Relay cuts it out from solid or 3D backgrounds to find and click it—or run a macro—whenever it appears on screen or in a picked area. |
| **Macro Recorder &amp; Editor** | Record mouse and keyboard input (keeps real key hold durations). Edit steps in plain language (`Press E`, `Click "Buy"`, `Wait 150 ms`, `Type text`) with random wait ranges. |
| **JSON Macro Export / Import** | Save macros as presets with per-macro hotkeys, or export and import them as clean `.json` files to share or back up. |
| **Background Window Mode** | Target any open window in **Settings → General** to send clicks and macros without stealing focus. |
| **CPU Speed Test** | Measures live CPU load, Windows 1 ms timer jitter, and click-path overhead to estimate your PC's fastest safe CPS. |
| **Floating Mini Bar** | Always-on-top draggable bar with toggleable widgets (`Status`, `Clicks`, `Speed`, `Click`, `Play`, `Rec`, `Open`). |
| **Optional Safety Controls** | Emergency stop, corner-flick failsafe, and Sounds / Effects toggles you can turn on or off anytime. |

<div align="center">
  <img src="app/assets/trigger.png" width="760" alt="Relay Trigger tab with Find image and Run macro picker" />
</div>

---

## Quick Start

1. Download `Relay.exe` from **[GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest)** or **[SourceForge](https://sourceforge.net/projects/relay/)**.
2. Run `Relay.exe` (no installer needed).
3. Pick a speed preset, record a macro, or set a screen trigger.

> **Use at your own risk:** some games with anti-cheat may detect auto clickers, macros, or screen triggers.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). Full source code is in `app/src/` if you want to inspect it or build it yourself.

---

## Project Layout &amp; Building

```text
├── app/
│   ├── src/          # Rust engine (engine, color_scan, overlay, callbacks_*, storage, updater)
│   ├── ui/           # Slint UI (clicker_tab, macro_tab, color_tab, settings_tab, floating_bar)
│   └── assets/       # Icon, screenshots, and trailer media
├── build.bat         # Runs 28 tests and builds Relay.exe in repo root
└── LICENSE           # Source-Available Non-Commercial License
```

Requires Windows 10/11 (`x64`) and stable [Rust](https://rustup.rs/) (MSVC toolchain):

```bat
build.bat
```

---

## License

Copyright © 2026 SanderNL10. **Source-Available Non-Commercial License.** You may fork, modify, and share non-commercial builds with attribution. Commercial use, reselling, or paid redistribution requires written permission. See [LICENSE](LICENSE).
