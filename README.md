<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay Auto Clicker &amp; Macro</h1>
  <p><strong>Free auto clicker and macro recorder for Windows 10 &amp; 11.</strong><br />
  Click as fast as your hardware allows (uncapped Max mode or custom CPS / sub-ms intervals) at one spot or many, press <code>F6</code> to start/stop, and build macros in plain words.<br />
  Made for Roblox, Minecraft, other games, and repetitive desktop work — one portable <code>Relay.exe</code>.</p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Download-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="Download on GitHub" /></a>
    <a href="https://sourceforge.net/projects/relay/"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download on SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-222222?style=flat-square" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Rust%20%2B%20Slint-Native-222222?style=flat-square&logo=rust&logoColor=white" alt="Rust + Slint" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">
    <img src="app/assets/trailer.gif" width="840" alt="Relay Auto Clicker & Macro trailer" />
  </a>
  <p><sub><a href="https://github.com/SanderNL10/Relay/raw/main/app/assets/trailer.mp4">Watch with sound (16 s, 1080p MP4)</a></sub></p>
</div>

---

## Highlights

| Feature | Details |
| :--- | :--- |
| **Uncapped Auto Clicker** | Uncapped hardware-speed `Max` mode (`0 ms`), any custom CPS, or sub-millisecond intervals (`1`, `10`, `20`, `50`, `100`, `Max` presets). Left, right, or middle button; single, double, or hold; toggle, hold-key, or burst triggers. |
| **Multi-Spot Overlay** | Click at your cursor, pick one fixed coordinate, or place multiple ordered spots on a dimmed overlay — **right-click any spot to delete it**. |
| **Built-in CPU Speed Test** | Measures live CPU load, OS 1 ms timer wake jitter, and click-path overhead to calculate the fastest safe CPS for your PC. |
| **Macro Studio** | Record keyboard and mouse input with `F7` (capturing real key hold durations) or edit plain-English steps (`Press E`, `Click "Buy"`, `Wait 150 ms`, `Type text`). |
| **Saved Presets & Repeat** | Save macros with per-macro play hotkeys and floating bar layouts. Repeat once, a fixed number of times, for a duration, or until stopped. |
| **Background Window Mode** | Target any open window under **Settings → General** to send clicks and macros without stealing focus (`PostMessageW`). |
| **Customizable Floating Bar** | Always-on-top draggable mini bar with toggleable widgets (`Status`, `Clicks`, `Speed`, `Click`, `Play`, `Rec`, `Main`). |
| **Built-in Safety & Updates** | Instant `Shift + Esc` emergency stop, top-left corner-flick failsafe, optional Effects & Sounds toggles, and safe `SHA-256`-verified GitHub updates. |

---

## Quick Start

1. Download `Relay.exe` from [GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/).
2. Run `Relay.exe` — no installer required.
3. Pick a speed preset (or run **Speed test**) and press `F6` to start or stop.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). You can inspect every line under `app/src/` or build `Relay.exe` yourself below.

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

## Project Layout & Building

```text
├── app/
│   ├── src/          # Modular Rust engine (engine, overlay, ui_sync, callbacks_*, event_loop, sfx, updater)
│   ├── ui/           # Modular Slint UI (theme, widgets, nav, floating_bar, clicker/macro/settings tabs)
│   └── assets/       # Dark minimal cursor icon and trailer media
├── build.bat         # Runs 17 tests and builds Relay.exe in repo root
└── LICENSE           # Source-Available Non-Commercial License
```

Requires Windows 10/11 (`x64`) and stable [Rust](https://rustup.rs/) (MSVC toolchain):

```bat
build.bat
```

---

## License

Copyright © 2026 SanderNL10. **Source-Available Non-Commercial License** — you may fork, modify, and share non-commercial builds with attribution. Commercial use, reselling, or paid redistribution requires written permission. See [LICENSE](LICENSE).
