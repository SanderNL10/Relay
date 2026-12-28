### Simple
- **Relay v3 is here:** Biggest update yet — new modular plugin architecture, animated themes, Windows OCR screen triggers, task scheduler, `.relay` backups, first-run welcome guide, and a cleaner Settings UI.
- **Modular plugins (all off by default):** Screen Trigger (with text/OCR detection), Floating Mini Bar, Multi-Spot, Humanize (Mouse only), Themes & Backgrounds, and Scheduler start OFF so idle RAM and threads stay low. Plus a new **More Plugins** section ready for optional downloadable `.dll` plugins with SHA-256 verification.
- **Themes & live backgrounds:** Pick from built-in presets, weather scenes, pixel art, or load your own image/GIF/video background behind dark frosted glass.
- **Task Scheduler:** Run a Mouse preset, Macro, or Trigger on a countdown timer or at an exact clock time, with optional repeat.
- **Safe `.relay` backup & import:** Export or import Mouse slots, Macro slots, or full backups with SHA-256 tamper checks and Replace / Keep both / Skip conflict handling.
- **Mouse & Macro upgrades:** Renamed Auto Clicker to Mouse and added Auto-Scroll, tightened macro editing, added a first-run welcome flow with region language detection, and added **Open Relay Folder** in Settings.
- **Kite Software Discord:** Join the Discord community straight from **Settings → Updates** with the new Kite Software card.
- **SourceForge verified updates:** In-app update checks and downloads pull directly from SourceForge with SHA-256 verification (x64 and ARM64).

### Advanced
- **Modular DLL plugin host (`plugin_abi.rs`, `plugin_cloud.rs`, `plugin_host.rs`, `plugins/relay-plugin-sdk`):** Added versioned `extern "C"` ABI v1 (`RELAY_PLUGIN_ABI_VERSION = 1`), `WinHttp` HTTPS catalog fetching (allowlisted GitHub/SourceForge hosts, HTML rejection, 256 KB catalog / 25 MB DLL caps), mandatory `BCrypt` SHA-256 verification on `.part` before atomic install to `%APPDATA%\Relay\plugins\<id>\`, and `LoadLibraryW` / `FreeLibrary` lifecycle with safe `SendInput`, `GetLastInputInfo`, and settings callbacks.
- **Official plugin registry (`plugins.rs`, `callbacks_plugins.rs`):** 6 official plugins default OFF (0 extra threads when disabled). Disabling stops worker threads, releases media buffers, and trims the process working set.
- **Screen Trigger OCR (`ocr.rs`):** Integrated `Windows.Media.Ocr` with thread-local `OcrEngine` caching and balanced `CoUninitialize` guard.
- **Themes & Scheduler (`themes*.rs`, `scheduler.rs`):** Added monitor-Hz (`EnumDisplaySettingsW`, 30–360 Hz) software-rendered live backgrounds, JSON theme import (strips `bg_media_path`), and condvar-backed scheduler (60 s wait cap).
- **`.relay` v3 envelope (`relay_file.rs`):** Canonical sorted-key JSON SHA-256 verification, 4 MB cap, strict `deny_unknown_fields` parsing, legacy version warning, Win32 multi-select dialog, and conflict modal.
- **Community & release (`settings_tab.slint`, `callbacks_settings.rs`):** Added Kite Software Discord card (`app/assets/kite_logo.png` -> `https://discord.gg/AxVB3JEEbJ`).
