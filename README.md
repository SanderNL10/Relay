<div align="center">

<br />

<img src="assets/logo.svg" width="68" height="68" alt="Relay" />

# Relay

**Native C++20 auto clicker and macro utility for Windows 10 & 11.**

<p>
  <a href="https://github.com/17kShotsss/Relay/releases/latest">
    <img src="https://img.shields.io/github/v/release/17kShotsss/Relay?style=for-the-badge&logo=github&logoColor=white&color=1A85D6&labelColor=0D1B2A&label=Release" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0F6CBD?style=for-the-badge&logo=windows11&logoColor=white&labelColor=0D1B2A" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/C%2B%2B20-WinUI%203-4CC2FF?style=for-the-badge&logo=cplusplus&logoColor=white&labelColor=0D1B2A" alt="C++20 WinUI 3" />
  <img src="https://img.shields.io/badge/CMake-Ninja-1E7CE8?style=for-the-badge&logo=cmake&logoColor=white&labelColor=0D1B2A" alt="CMake Ninja" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-38BDF8?style=for-the-badge&labelColor=0D1B2A" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/17kShotsss/Relay/releases/latest"><strong>Download Relay.exe (1.4 MB Standalone)</strong></a>
  &nbsp;&middot;&nbsp;
  <a href="#features">Features</a>
  &nbsp;&middot;&nbsp;
  <a href="#hotkeys">Hotkeys</a>
  &nbsp;&middot;&nbsp;
  <a href="#build-from-source">Build</a>
</p>

</div>

---

## Features

| Module | Capabilities |
| :--- | :--- |
| **Auto Clicker** | Synchronized `h / m / s / ms / CPS` inputs, **uncapped by default**, optional custom speed cap, Single / Double / Triple / Hold (`Triple > Double > Single`), Toggle / Hold / Burst modes, screen coordinate picker, and multi-point sequences. |
| **CPU Profiler** | Click **Recommended** to benchmark your exact CPU (physical cores, logical threads, clock GHz, L1/L2/L3 cache, live load, and OS timer jitter). Weaker or busy CPUs receive a conservative smooth cap; stronger CPUs scale up to `400 CPS`. |
| **Macro Studio** | Record clicks, scroll, keys, mouse paths, and delays (auto-ignoring Relay's own windows). Edit, duplicate, reorder, re-pick coordinates, adjust speed (`0.25x`–`4x`), loop, and save/load in `%APPDATA%`. |
| **Fluent 2 UI** | Translucent dark-blue WinUI 3 Acrylic window, compact always-on-top **Mini-HUD** with live keybind readout, scoped **Auto Clicker** and **Macro** profiles, and automatic working-set trimming (~3–5 MB idle RAM). |
| **Safe & Responsive** | Lock-free `RequestStopFast()` on a `HIGHEST`-priority hotkey thread, `Shift+Esc` hardware kill-switch, optional **Human-like timing** (jitter + hold + drift), and zero third-party dependencies. |

---

## Quick Start

1. Download **`Relay.exe`** from the [**Latest Release**](https://github.com/17kShotsss/Relay/releases/latest).
2. Run `Relay.exe` directly — no installer, no extra DLLs, and no VC++ Redistributable required.

> [!TIP]
> Leave **Speed cap** blank for uncapped speed, type your own CPS limit, or click **Recommended** to tune the cap to your CPU.

> [!NOTE]
> Relay uses Microsoft's **Windows App Runtime 1.8**. If not already installed, Relay opens Microsoft's one-click install prompt on first launch. Because the binary is unsigned, Windows SmartScreen may ask for confirmation (*More info -> Run anyway*).

---

## Hotkeys

Every hotkey can be rebound to any keyboard combo or mouse button (`Middle`, `X1`, `X2`) directly inside Relay.

| Action | Default |
| :--- | :---: |
| Start / Stop Auto Clicker | `F6` |
| Macro Record / Stop | `F7` |
| Macro Play / Stop | `F8` |
| Emergency Stop | `Shift + Esc` |

---

## Build from Source

Requires **Windows 10/11 (x64)** and **Visual Studio / Build Tools** (Desktop C++ workload). On fresh machines, `.NET SDK` lets `build.bat` auto-restore the Windows App SDK 1.8 NuGet packages.

```bat
:: Full Release build (/O2 /LTCG + static CRT), unit tests, and standalone Relay.exe
build.bat

:: Fast incremental build & launch (falls back to prebuilt Relay.exe if MSVC is absent)
start.bat
```

<details>
<summary><strong>Project Structure</strong></summary>

```text
├── assets/logo.svg      # Vector app mark
├── CMakeLists.txt       # CMake + C++/WinRT projection & LTCG build
├── app.manifest         # Per-Monitor V2 DPI awareness manifest
├── app.rc.in            # Version metadata & embedded runtime bootstrapper
├── build.bat            # Universal CLI build, test & release script
├── start.bat            # Incremental source launcher
├── src/
│   ├── main.cpp         # Entry point & Windows App Runtime bootstrap
│   ├── core/            # Types, high-res timer/CPU profiler, pacing, JSON storage
│   ├── engine/          # AutoClickerEngine & MacroEngine worker threads
│   ├── win32/           # SendInput batching, DPI, LL hotkeys, tray, screen picker
│   └── ui/              # WinUI 3 Acrylic MainWindow, AutoClickerView, MacroView, MiniHud
└── tests/
    └── EngineTests.cpp  # Timer precision, CPU profiler, pacing, JSON & DPI tests
```

</details>

---

<div align="center">
  <sub>MIT License &middot; Built with C++20 &amp; WinUI 3</sub>
</div>
