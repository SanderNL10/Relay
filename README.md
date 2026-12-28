<div align="center">
  <img src="app/assets/logo.svg" width="80" height="80" alt="Relay icon" />
  <h1>Relay v3</h1>
  <p><strong>Fast portable Windows auto clicker, macro recorder, OCR screen trigger, and task scheduler.</strong><br />
  Single Rust + Slint executable for Windows 10/11 (<code>Relay.exe</code> x64 and <code>Relay-arm64.exe</code> ARM64).</p>

  <p>
    <a href="https://sourceforge.net/projects/relay/files/latest/download"><img src="https://img.shields.io/badge/Download-SourceForge-111111?style=flat-square&logo=sourceforge&logoColor=white" alt="Download Relay from SourceForge" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/badge/Mirror-GitHub_Releases-111111?style=flat-square&logo=github&logoColor=white" alt="GitHub Releases mirror" /></a>
    <a href="https://discord.gg/AxVB3JEEbJ"><img src="https://img.shields.io/badge/Discord-Kite_Software-5865F2?style=flat-square&logo=discord&logoColor=white" alt="Join Kite Software Discord" /></a>
    <a href="https://github.com/SanderNL10/Relay/releases/latest"><img src="https://img.shields.io/github/v/release/SanderNL10/Relay?style=flat-square&color=222222&label=Release" alt="Latest Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Non--Commercial-222222?style=flat-square" alt="Non-Commercial License" /></a>
  </p>

  <br />
  <img src="app/assets/clicker.png" width="840" alt="Relay v3 Mouse & Auto Clicker interface" />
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

## What's New in v3

- **Modular Plugin System (all off by default):** Screen Trigger (with Windows OCR), Floating Mini Bar, Multi-Spot, Humanize (Mouse only), Themes & Backgrounds, and Scheduler start OFF to keep idle RAM and background threads low.
- **Downloadable DLL Plugin Host:** Versioned C ABI v1 (`plugins/relay-plugin-sdk`) with HTTPS catalog fetching, mandatory `BCrypt` SHA-256 verification, atomic install into `%APPDATA%\Relay\plugins\<id>\`, and `LoadLibraryW` / `FreeLibrary` lifecycle. `Relay.exe` keeps 0 loose DLLs in its own folder.
- **Themes & Live Backgrounds:** Built-in presets, weather scenes, pixel art, JSON theme import, and custom image/GIF/video backgrounds rendered at monitor refresh rate (30–360 Hz).
- **Task Scheduler:** Run a Mouse slot, Macro, or Trigger on a countdown timer or at a clock time, with optional repeat.
- **Safe `.relay` Format:** Export and import Mouse slots, Macro slots, or full backups with canonical JSON SHA-256 checksums and Replace / Keep both / Skip conflict handling.
- **Mouse & Auto-Scroll:** Uncapped click rate, hybrid waitable-timer pacing, Auto-Scroll mode, and the Smooth Speed Test benchmark.
- **29 Languages:** Searchable picker with pure-Rust flag icons and per-script Windows font scaling.

---

## Architecture Summary

Built as a single portable Rust binary (Slint `winit` backend + software renderer + direct `windows-sys` and `windows` bindings):

- **Clicker pacing (`clicker_engine.rs`):** `CreateWaitableTimerExW` (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) with 150 µs final spin loop and RAII state guards.
- **Screen Trigger & OCR (`color_scan.rs`, `ocr.rs`):** `CreateDIBSection` + `BitBlt` virtual-screen capture, 3D border-flood background cutout, multi-scale anchor matching (`78%`–`124%`), and `Windows.Media.Ocr` text detection with thread-local engine caching.
- **Plugin Loader (`plugin_abi.rs`, `plugin_cloud.rs`, `plugin_host.rs`):** Strict HTTPS allowlist (GitHub / SourceForge), HTML rejection, 256 KB catalog / 25 MB DLL caps, fail-closed SHA-256 verification, and safe Win32 host callbacks.
- **Verified Updater (`updater.rs`):** Checks SourceForge `best_release.json` over `WinHttp`, verifies `BCrypt` SHA-256 against `SHA256SUMS.txt` (ARM64 fails closed without a hash), and swaps binaries via `--apply-update` / `--cleanup-update` with rollback.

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
  </table>
</div>

---

## Quick Start

1. Download `Relay.exe` (x64) or `Relay-arm64.exe` (ARM64) from **[SourceForge](https://sourceforge.net/projects/relay/files/latest/download)** or **[GitHub Releases](https://github.com/SanderNL10/Relay/releases/latest)**.
2. Run it directly. No installer required.
3. Enable only the plugins you need, pick a speed preset, record a macro, or set a screen trigger.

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

Tests:

```bat
cd app
cargo test --profile release-fast
```

Release helper (tags, pushes GitHub Release, uploads to SourceForge, sets Windows default):

```powershell
.\release.ps1 v3.0.0
```

---

## License

See [LICENSE](LICENSE).
