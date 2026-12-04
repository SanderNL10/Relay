<div align="center">
  <img src="assets/banner.svg" width="100%" alt="Relay — Hyper-fast, zero-focus, 100% local auto clicker & macro studio for Windows 10 & 11" />

  <br /><br />

  <p>
    <a href="https://github.com/SanderNL10/Relay/releases/latest">
      <img src="https://img.shields.io/badge/Download-GitHub_Releases-1A85D6?style=for-the-badge&logo=github&logoColor=white" alt="Download from GitHub" />
    </a>
    &nbsp;
    <a href="https://sourceforge.net/projects/relay/">
      <img src="https://img.shields.io/badge/Download-SourceForge-FF6600?style=for-the-badge&logo=sourceforge&logoColor=white" alt="Download from SourceForge" />
    </a>
    &nbsp;
    <a href="https://github.com/SanderNL10/Relay/discussions">
      <img src="https://img.shields.io/badge/Give-Feedback-16a34a?style=for-the-badge&logo=github&logoColor=white" alt="Give Feedback" />
    </a>
  </p>

  <p>
    <a href="https://github.com/SanderNL10/Relay/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/SanderNL10/Relay/build.yml?style=flat-square&logo=githubactions&logoColor=white&label=Build" alt="Build Status" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&logo=windows&logoColor=white&label=Release&color=1A85D6" alt="Latest Release" /></a>
    <a href="https://www.virustotal.com/gui/file/c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7"><img src="https://img.shields.io/badge/VirusTotal-68%2F69_clean-16a34a?style=flat-square&logo=virustotal&logoColor=white" alt="VirusTotal" /></a>
    <img src="https://img.shields.io/badge/Windows-10_%2F_11_(x64)-0078D6?style=flat-square&logo=windows11&logoColor=white" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Portable-~1.5_MB-0F6CBD?style=flat-square&logo=cplusplus&logoColor=white" alt="Portable 1.5 MB" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Personal_Use_Only-4b5563?style=flat-square" alt="License" /></a>
  </p>

  <p>
    <a href="#quick-start">Quick Start</a> &nbsp;&middot;&nbsp;
    <a href="#highlights">Highlights</a> &nbsp;&middot;&nbsp;
    <a href="#core-modules">Core Modules</a> &nbsp;&middot;&nbsp;
    <a href="#hotkeys">Hotkeys</a> &nbsp;&middot;&nbsp;
    <a href="#verified-safe--100-local">Verified Safe</a> &nbsp;&middot;&nbsp;
    <a href="#faq">FAQ</a>
  </p>

  <br />
  <img src="assets/preview.png" width="660" alt="Relay desktop interface" />
</div>

---

## Quick Start

1. **Download** the single portable `Relay.exe` from [GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/).
2. **Double-click `Relay.exe`** — no installation wizard, no loose DLLs, ~3–5 MB idle RAM.
3. **Pick a speed** (or run **CPU Power Test**) and press **`F6`** to start/stop. Press **`Shift + Esc`** anytime for an instant hardware emergency stop.

---

## Highlights

<div align="center">
  <img src="assets/features-grid.svg" width="100%" alt="Relay feature overview: Real CPU Power Test, Zero-Focus Background Mode, Manual Macro Builder, Native 1 ms C++ Engine" />
</div>

<br />

| Feature | What it gives you |
| :--- | :--- |
| **Native High-Speed Engine** | 1 ms Windows high-resolution timers, batched `SendInput`, P-core priority, and a lock-free stop thread so your PC never freezes—even at extreme CPS. |
| **Real CPU Power Test** | Built-in 2.5 s single-core, multi-core, and OS timer stability benchmark with live countdown that calculates your PC's optimal decimal CPS automatically. |
| **Zero-Focus Background Mode** | Posts high-speed clicks and Keep-Active pulses directly to a background window's input surface (`Chrome_RenderWidgetHostHWND` & child HWNDs) with queue backpressure—never steals focus, moves your cursor, or interrupts videos, games, or typing. |
| **Manual & Recorded Macros** | Build custom key sequences (`+ Capture Keys`) and screen/window mouse positions (`+ Pick Position`) manually without recording, or press `F7` to record live actions. |
| **Clean No-Scroll Fluent UI** | Spacious Windows 11 dark-slate Fluent design with pinned Start/Stop controls, consistent dot-decimal inputs, 100% English UI, and an always-on-top **Floating bar**. |
| **Portable & 100% Offline** | Single ~1.5 MB executable. Zero ads, zero accounts, zero internet requests—all settings and macros stay strictly in your local `%APPDATA%` folder. |

---

## Core Modules

### Auto Clicker
- **Instant speed presets & decimal CPS:** Choose `Slow (1)`, `Normal (10)`, `Fast (30)`, `Turbo (100)`, type any decimal speed, or click **CPU Power Test** to auto-calibrate your system's optimal stable rate.
- **Precision interval & speed cap:** Expand **Precision interval & speed cap** for exact `h/m/s/ms` timing and a live runtime speed cap (with clear visual feedback if your target exceeds the cap).
- **Buttons, actions & targeting:** Left, Right, Middle, Side Back, Side Forward · Single, Double, Triple, Press-and-Hold · Current cursor, Fixed location (full-screen crosshair picker), or Multi-point sequences.
- **Human-like timing:** Optional toggle for subtle Gaussian interval variance, realistic hold duration, and 1–3 px drift.

### Macro Studio
- **Manual sequence builder (no recording required):** Click **`+ Capture Keys`** to capture ordered keys and modifier combos (`Ctrl` / `Alt` / `Shift`) directly into the timeline, **`+ Pick Position`** to insert exact screen/window coordinates, plus **`+ Wait`**, **`+ Text`**, **`Copy`**, **`Up`**, **`Down`**, and **`Delete`**.
- **One-click live recording:** Press `F7` to capture clicks, scroll wheel, keyboard shortcuts, optional mouse paths, and delays (automatically ignoring Relay's own windows).
- **Smart playback:** Speed multiplier (`0.5x`–`4x` or custom), loop count / timed / infinite repeat, and automatic stuck-key release on stop.

### Settings & Zero-Focus Background Window
- **Click in background & Keep window active:** Pick any open window to send high-speed background clicks or periodic Keep-Active pulses without ever calling `SetForegroundWindow`.
- **Global hotkeys & profiles:** Rebind any hotkey to keyboard combos or mouse buttons (`Middle`, `Side Back`, `Side Forward`), and save reusable Auto Clicker profiles.

---

## Hotkeys

Every hotkey can be rebound inside Relay's **Settings** tab (or directly via the **Hotkey** button).

| Action | Default |
| :--- | :--- |
| Start / Stop auto clicker | `F6` |
| Start / Stop macro recording | `F7` |
| Play / Stop macro | `F8` |
| Emergency stop (halts everything immediately) | `Shift + Esc` |

---

## Verified Safe & 100% Local

You should never have to guess what an `.exe` does on your PC:

- **100% offline:** Relay makes zero network connections and collects zero telemetry.
- **Independently scanned on VirusTotal:** [View live VirusTotal report](https://www.virustotal.com/gui/file/c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7) — **clean on Microsoft Defender, Malwarebytes, Bitdefender, Kaspersky, ESET, Avast, Norton, CrowdStrike, and 60+ other engines** (`68/69`; the single generic flag is from Bkav Pro because the free `.exe` is unsigned).
- **Transparent public CI builds:** Every line of C++ source code is in this repository, and official GitHub Releases are compiled automatically on Microsoft-hosted [GitHub Actions](https://github.com/SanderNL10/Relay/actions/workflows/build.yml) runners.
- **Latest published release SHA-256 (`Relay.exe`):** `c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7`

> [!NOTE]
> Because `Relay.exe` is an independent unsigned build, Windows SmartScreen may prompt on first launch (*More info -> Run anyway*). You can verify the VirusTotal report above or compile from source with `build.bat`.

---

## FAQ

<details>
<summary><strong>What Windows version and runtime are required?</strong></summary>

- **OS:** Windows 10 (1809+) or Windows 11, 64-bit (`x64`).
- **Runtime:** Windows App Runtime 1.8 — if it isn't installed yet, Relay automatically opens Microsoft's one-click prompt.
</details>

<details>
<summary><strong>Does background mode work on every app and game?</strong></summary>

Background mode uses targeted Win32 window messages (`PostMessageW`) delivered directly to the window's input surface (including `Chrome_RenderWidgetHostHWND` in Chromium/Edge/Electron browsers). This works cleanly on browsers, desktop apps, and many games with zero focus stealing. Some full-screen DirectInput or kernel anti-cheat games ignore background window messages by design and require normal foreground input.
</details>

<details>
<summary><strong>Where are my settings, profiles, and macros stored?</strong></summary>

Everything is saved locally as plain JSON inside `%APPDATA%\BluePulse\` (your machine only).
</details>

---

## Build from Source

<details>
<summary><strong>Build instructions (MSVC + CMake + Ninja)</strong></summary>

Requires Windows 10/11 (`x64`) and Visual Studio / Build Tools with **Desktop development with C++** (MSVC, Windows SDK, CMake, Ninja). With the .NET SDK installed, `build.bat` automatically restores the Windows App SDK 1.8 NuGet packages.

```bat
:: Release build (/O2 /LTCG + static CRT), unit tests, and standalone Relay.exe
build.bat

:: Incremental build & launch
start.bat
```
</details>

---

## License

Copyright &copy; 2026 SanderNL10. All rights reserved. Free to use and modify the source code for personal, non-commercial use only; business/commercial use, selling, rebranding, or redistribution is prohibited without written permission. See [LICENSE](LICENSE).
