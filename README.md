# <img src="assets/logo.svg" width="30" height="30" valign="middle" alt="" /> Relay

[![Build](https://github.com/17kShotsss/Relay/actions/workflows/build.yml/badge.svg)](https://github.com/17kShotsss/Relay/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/17kShotsss/Relay?label=latest&color=1A85D6)](https://github.com/17kShotsss/Relay/releases/latest)
[![VirusTotal](https://img.shields.io/badge/VirusTotal-68%2F69%20clean-16a34a)](https://www.virustotal.com/gui/file/c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7)
[![License](https://img.shields.io/badge/license-All%20Rights%20Reserved-4b5563)](LICENSE)

**Hyper-fast, 100% local auto clicker and macro recorder for Windows 10 & 11.**  
Download one tiny **1.4 MB** file, double-click, and start clicking in 2 seconds — no installer, no ads, no account, no lag.

[Why Relay](#why-relay) · [Verified Safe](#verified-safe--100-local) · [Download](#download) · [Hotkeys](#hotkeys) · [Auto Clicker](#auto-clicker) · [Macro Studio](#macro-studio) · [Build](#build-from-source)

---

<p align="center">
  <img src="assets/preview.png" width="580" alt="Relay window" />
</p>

## Why Relay?

Most Windows auto clickers and macro tools are either stuck in 2008 UI, bundled with ads/installers, or freeze your PC the second you turn the speed up. Relay is built to feel effortless on day one and unstoppable when you need power:

- **Hyper-fast, zero PC freeze:** Runs on native 1 ms Windows timers with batched input, P-core priority, and a lock-free stop on a high-priority hotkey thread (plus `Shift + Esc` emergency stop) — stopping is always instant even at extreme speeds.
- **Simple by default, advanced on 1 click:** Pick Slow / Normal / Fast / Turbo or type any speed and hit `F6`. Exact `h/m/s/ms` timing, CPU auto-test, human-like pacing, and multi-point clicks sit neatly tucked one click away.
- **Keep using your PC:** Lock clicks or macros to a specific background window and enable Keep-Active so your target stays running while you browse, chat, or work in other apps.
- **One tiny 1.4 MB portable app:** No setup wizard, no loose DLLs, no background services — just a single standalone `Relay.exe` that uses only ~3–5 MB of RAM while idle.
- **Auto Clicker + Macro Recorder in one:** Record mouse clicks, scroll, movement, and keyboard shortcuts, edit any step with a visual key picker, and run clicker + macro together.

## Verified Safe & 100% Local

You should never have to guess what an `.exe` does on your PC:

- **100% local and offline:** Relay never connects to the internet, never phones home, and never collects telemetry. Settings and macros stay strictly in your local `%APPDATA%` folder.
- **Independently scanned on VirusTotal:** [View live VirusTotal report](https://www.virustotal.com/gui/file/c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7) — **clean on Microsoft Defender, Malwarebytes, Bitdefender, Kaspersky, ESET, Avast, Norton, CrowdStrike, and 60+ other engines** (`68/69`; the single generic flag is from Bkav Pro because the free `.exe` is unsigned).
- **Full source code & public CI builds:** Every line of C++ source code is readable in this repository, and every GitHub Release is compiled automatically on Microsoft-hosted [GitHub Actions](https://github.com/17kShotsss/Relay/actions/workflows/build.yml) runners.
- **Verify SHA-256 (`Relay.exe`):** `c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7`

## Download

Grab the single portable **`Relay.exe`** (just 1.4 MB) from [GitHub Releases](https://github.com/17kShotsss/Relay/releases/latest) or [SourceForge](https://sourceforge.net/projects/relay/) and run it immediately.

- **OS:** Windows 10 (1809+) or Windows 11, x64
- **Runtime:** Windows App Runtime 1.8 (Relay opens Microsoft's one-click prompt automatically if needed)
- **Footprint:** 1.4 MB download · ~3–5 MB active RAM in the background

> [!NOTE]
> Because `Relay.exe` is an independent unsigned build, Windows SmartScreen may ask on first launch (*More info -> Run anyway*). You can check the live [VirusTotal report](https://www.virustotal.com/gui/file/c92e06180a6abd5957c80d904b1cec1dbeef875b1b1e8b9b3d8c9b2adbb5f8e7) or compile it yourself with `build.bat`.

## Hotkeys

Every hotkey can be rebound inside Relay to any keyboard combo or mouse button (`Middle`, `Side Back`, `Side Forward`).

| Action | Default |
| :--- | :--- |
| Start / Stop auto clicker | `F6` |
| Start / Stop macro recording | `F7` |
| Play / Stop macro | `F8` |
| Emergency stop (halts everything) | `Shift + Esc` |

## Auto Clicker

- **Instant speed presets + precision mode:** Choose `Slow (1)`, `Normal (10)`, `Fast (30)`, `Turbo (100)`, or any custom clicks/sec — or expand **Precision interval & speed cap** for exact `h/m/s/ms` timing and the built-in **Auto-test PC** CPU benchmark.
- **Buttons & actions:** Left, Right, Middle, Side Back, and Side Forward; Single, Double, Triple, and Press-and-Hold.
- **Targeting:** Current cursor, fixed screen coordinates (with a full-screen crosshair picker), or multi-point sequences.
- **Human-like timing:** Optional toggle for natural click pacing with subtle interval variance, hold duration, and 1–3 px drift.

## Macro Studio

- **One-click recording:** Press `F7` to record clicks, scroll wheel, keyboard shortcuts, optional mouse paths, and delays (automatically ignoring Relay's own window).
- **Clean step editor:** Expand **Edit steps & capture filters** to insert, duplicate, reorder, delete, pick coordinates, or rebind keys with a single keypress.
- **Smart playback:** Speed multiplier (`0.5x–4x` or custom), loop count / timed / infinite repeat, automatic stuck-key release on stop, and a compact always-on-top **Floating bar**.

## Build from Source

Requires Windows 10/11 (x64) and Visual Studio / Build Tools with **Desktop development with C++** (MSVC, Windows SDK, CMake, Ninja). With the .NET SDK installed, `build.bat` auto-restores Windows App SDK 1.8 packages automatically.

```bat
:: Release build (/O2 /LTCG + static CRT), unit tests, and standalone Relay.exe
build.bat

:: Incremental build & launch (falls back to prebuilt Relay.exe if MSVC is absent)
start.bat
```

## License

Copyright (c) 2026 17kShotsss. All rights reserved. Free for personal use; redistribution, rebranding, or commercial use is prohibited without written permission. See [LICENSE](LICENSE).
