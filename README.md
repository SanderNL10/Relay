<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay v3</h1>
  <p><strong>Auto clicker and macro recorder for Windows 10 and 11.</strong><br />
  One portable <code>.exe</code>, no installer. Optional plugins add screen triggers, scheduling and themes.<br />
  Free for personal, non-commercial use. Source available.</p>

  <p>
    <a href="https://sourceforge.net/projects/relay/files/latest/download"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download Relay from SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Mirror-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="GitHub Releases mirror" /></a>
    <a href="https://discord.gg/AxVB3JEEbJ"><img src="https://img.shields.io/badge/Discord-Kite_Software-5865F2?style=flat-square&logo=discord&logoColor=white" alt="Join Kite Software Discord" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <img src="app/assets/clicker.png" width="840" alt="Relay auto clicker window with click speed, mouse button and target settings" />
</div>

---

## Download

| Your PC | File | Primary (SourceForge) | Mirror (GitHub) |
| :--- | :--- | :--- | :--- |
| Windows 10/11 x64 | `Relay.exe` | [Download](https://sourceforge.net/projects/relay/files/latest/download) (default) | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) |
| Windows 11 on ARM64 | `Relay-arm64.exe` | [Files → latest version](https://sourceforge.net/projects/relay/files/) | [Latest release](https://github.com/SanderNL10/Relay/releases/latest) |

In-app updates check and download directly from **SourceForge** and verify SHA-256 checksums (`SHA256SUMS.txt`) before applying.

Join the **[Kite Software Discord](https://discord.gg/AxVB3JEEbJ)** for updates, help, and feedback (also linked in **Settings → Updates**).

---

## Features

**Auto clicker**
- Left, right or middle button; single, double or hold
- Click speed in clicks per second, with quick presets, an optional speed cap and a speed test
- Click at the mouse pointer or at a fixed screen spot
- Stop after a number of clicks or a time, with a start delay and burst option
- Start and stop with a hotkey, or click only while a key is held

**Macro recorder**
- Record mouse and keyboard input, including drags, scrolling and the back and forward buttons
- Edit, add, disable, undo and drag to reorder steps; add waits and typed text
- Repeat, change playback speed, and save, export or import macros

**Control and safety**
- Emergency stop hotkey and corner emergency stop
- System tray, optional sounds, 29 languages

**Optional plugins** (downloaded inside Relay; installing needs internet)

| Plugin | What it does |
| :--- | :--- |
| [Auto-Trigger](plugins/screen_trigger/README.md) | Click or run a macro when a chosen image or text appears on screen |
| [Mini Bar](plugins/floating_bar/README.md) | Click counter and quick buttons that stay on top of other apps |
| [Multi-Spot](plugins/multi_spot/README.md) | Click or press keys at several numbered spots in order |
| [Natural Timing](plugins/humanize/README.md) | Small random changes to click timing and position |
| [Themes](plugins/themes/README.md) | Eight cozy scenes with gentle motion, or your own picture, GIF or video |
| [Timer](plugins/scheduler/README.md) | Start or stop actions after a countdown or at a set time |

The source code of every plugin is in [`plugins`](plugins/README.md), and the files Relay downloads are in [`plugins/dist`](plugins/dist).

---

## What's new in v3.0.2

- **Eight cozy moving themes** drawn in clean layers and light on slow PCs.
- **New Plugins page:** every plugin has its own picture and a small demo.
- **New welcome screen**, and more room because the strip across the top is gone.
- **You see and hear every click you add** to a macro, and the banner says **Right-click to finish**.
- **New pop-up messages** with icons and sounds.
- **Slow clicking** in seconds or minutes, your own Record and Play keys, and Ctrl or Shift clicks in macros.
- **Safer:** unsaved macros come back, even after a crash, and a failed update goes back to the version you had.
- **Removed:** Run in background and the Target window setting.

Full list: [release notes](docs/release-notes.md).

---

## How it is built

One portable Rust program with a [Slint](https://slint.dev) window. Plugins are separate DLLs that it downloads and loads.

| Folder | What is in it |
| :--- | :--- |
| [`app/src/app`](app/src/app) | The window: start-up, the on-screen picker, and one file per screen in [`callbacks`](app/src/app/callbacks) |
| [`app/src/engine`](app/src/engine) | Clicking, macro recording, playback and undo, and the speed test |
| [`app/src/plugins`](app/src/plugins) | Installs plugin DLLs, checks their SHA-256, loads them and talks to them |
| [`app/src/data`](app/src/data) | Settings and macro types, saving and loading, and the `.relay` file format |
| [`app/src/system`](app/src/system) | Windows calls: mouse and keyboard input, pick overlay, sounds, tray, HTTPS downloads |
| [`app/src/updater`](app/src/updater) | Finds new versions on SourceForge, verifies them, and rolls back if one does not start |
| [`app/src/i18n`](app/src/i18n) | 29 languages, one JSON file each |
| [`app/ui`](app/ui) | The Slint design: `tabs`, `dialogs` and shared parts in `common` |
| [`plugins`](plugins) | Source code of the plugins and the interface they share with Relay |

<div align="center">
  <table>
    <tr>
      <td align="center"><img src="app/assets/trigger.png" width="420" alt="Relay Screen Trigger tab" /><br /><sub>Screen Trigger &amp; OCR</sub></td>
      <td align="center"><img src="app/assets/macro.png" width="420" alt="Relay Macro Recorder &amp; Editor tab" /><br /><sub>Macro Recorder &amp; Editor</sub></td>
    </tr>
    <tr>
      <td align="center"><img src="app/assets/settings_languages.png" width="420" alt="Relay Settings with 29-language picker" /><br /><sub>Settings &amp; 29 Languages</sub></td>
      <td align="center"><img src="app/assets/plugins.png" width="420" alt="Relay Plugins tab" /><br /><sub>Plugins</sub></td>
    </tr>
    <tr>
      <td align="center"><img src="app/assets/themes.png" width="420" alt="Relay Themes tab" /><br /><sub>Themes</sub></td>
      <td align="center"><img src="app/assets/scheduler.png" width="420" alt="Relay Timer tab" /><br /><sub>Timer</sub></td>
    </tr>
  </table>
</div>

---

## Quick Start

1. Download `Relay.exe` (x64) or `Relay-arm64.exe` (ARM64) from **[SourceForge](https://sourceforge.net/projects/relay/files/latest/download)** or **[GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest)**.
2. Run it directly. No installer required.
3. Install only the plugins you need, pick a speed preset, record a macro, or set a screen trigger.

> **Use at your own risk:** games with anti-cheat may detect auto clickers, macros, or screen triggers.

> Windows SmartScreen may warn on unsigned executables (*More info → Run anyway*). Full source is in `app/src/`.

---

## Build from Source

Prerequisites: Windows 10/11, Rust stable MSVC toolchain (`x86_64-pc-windows-msvc` and/or `aarch64-pc-windows-msvc`), and Visual Studio Build Tools 2022+ (C++ workload; add MSVC ARM64 tools to cross-compile ARM64).

```bat
Build.bat x64
Build.bat arm64
Build.bat both
```

Tests (the plugins have to be built first):

```bat
cd plugins
cargo build --release
cd ..\app
cargo test --profile release-fast
```

Release helper (tags, pushes GitHub Release, uploads to SourceForge, sets Windows default):

```powershell
.\release.ps1 v3.0.2
```

---

## License

See [LICENSE](LICENSE).
