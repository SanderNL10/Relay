<div align="center">
  <img src="app/assets/logo.svg" width="72" height="72" alt="Relay icon" />
  <h1>Relay Auto Clicker &amp; Macro</h1>
  <p><strong>Free auto clicker and macro recorder for Windows 10 &amp; 11.</strong><br />
  Click up to 1,000 times a second at one spot or many, press <code>F6</code> to start/stop, and build readable macros.<br />
  Made for Roblox, Minecraft, other games, and repetitive desktop work — one portable <code>Relay.exe</code>.</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="Download on GitHub" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download on SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-222222?style=flat-square" alt="Windows 10/11 x64" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <a href="https://github.com/SanderNL10/Relay/raw/main/docs/trailer.mp4">
    <img src="docs/trailer.gif" width="840" alt="Relay Auto Clicker & Macro trailer" />
  </a>
  <p><sub><a href="https://github.com/SanderNL10/Relay/raw/main/docs/trailer.mp4">Watch with sound (16 s, 1080p MP4)</a></sub></p>
</div>

---

## Highlights

| Feature | What it does |
| :--- | :--- |
| **Auto Clicker** | Up to `1,000 CPS` or custom millisecond intervals. Left, right, or middle button; single, double, or hold. Toggle with `F6`. |
| **Multi-Spot Picker** | Click at your cursor, pick a fixed spot, or place multiple ordered spots on a dimmed overlay — **right-click any spot to delete it**. |
| **CPU Speed Test** | Built-in test measures your PC's live load and timer jitter to find the fastest safe click speed for your hardware. |
| **Macro Studio** | Record keyboard and mouse input with `F7` (including real hold durations) or edit plain-English steps (`Press E`, `Click "Buy"`, `Wait 150 ms`). |
| **Saved Presets & Repeat** | Save macros with per-macro play hotkeys. Repeat once, a fixed number of times, for a duration, or until stopped. |
| **Background Mode** | Target any open window to send clicks and macros without stealing focus. |
| **Floating Bar & Safety** | Always-on-top customizable mini bar. Instant `Shift + Esc` emergency stop and top-left corner-flick failsafe. |
| **Portable & Safe Updates** | Single `Relay.exe` with optional Start Menu entry. In-app updater checks GitHub Releases and verifies `SHA-256` before restarting. |

---

## Quick Start

1. Download `Relay.exe` from [GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/).
2. Run `Relay.exe` — no installer required.
3. Choose a speed preset (or run **CPU test**) and press `F6` to start or stop.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). You can inspect the source or build `Relay.exe` yourself below.

---

## Default Hotkeys

Every hotkey can be rebound directly in Settings or per macro (`Esc` cancels).

| Action | Default |
| :--- | :--- |
| Auto Clicker start / stop | `F6` |
| Macro record start / stop | `F7` |
| Macro play / stop | `F8` |
| Emergency stop (stops everything) | `Shift + Esc` |

---

## Building from Source

Requires Windows 10/11 (`x64`) and stable [Rust](https://rustup.rs/) (MSVC toolchain):

```bat
build.bat
```

`build.bat` runs the test suite (`cargo test --profile release-fast`) and builds `dist\Relay.exe` in release mode.

---

## License

Copyright © 2026 SanderNL10. **Source-Available Non-Commercial License** — you may fork, modify, and share non-commercial builds with attribution. Commercial use, reselling, or paid redistribution requires written permission. See [LICENSE](LICENSE).
