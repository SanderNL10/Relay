# Relay plugins

`Relay.exe` does not include any of these. You choose what to install in Relay under **Plugins**, and Relay downloads it from this folder.

| Plugin | What it does | Source code |
| :--- | :--- | :--- |
| [Auto-Trigger](screen_trigger/README.md) | Click or run a macro when text or an image appears on screen | [`screen_trigger/src`](screen_trigger/src) |
| [Mini Bar](floating_bar/README.md) | Keep a small click counter and quick buttons above any app | [`floating_bar/src`](floating_bar/src) |
| [Multi-Spot](multi_spot/README.md) | Click or press keys across numbered spots in order | [`multi_spot/src`](multi_spot/src) |
| [Natural Timing](humanize/README.md) | Add tiny jitter and random delays so clicks feel less robotic | [`humanize/src`](humanize/src) |
| [Themes](themes/README.md) | Cozy scenes with gentle motion, or your own picture or video | [`themes/src`](themes/src) |
| [Timer](scheduler/README.md) | Start, stop, or repeat actions on a countdown or clock time | [`scheduler/src`](scheduler/src) |

## How installing works

1. Relay reads [`catalog-v2.json`](catalog-v2.json), the list of plugins with their versions and checksums.
2. It downloads the `.dll` for your PC from [`dist`](dist).
3. It compares the file with its SHA-256 checksum and refuses it if they differ.
4. It saves the plugin to `%APPDATA%\Relay\plugins\<name>\` and loads it from there.

Installing and updating need internet. Installed plugins work offline.

The settings screens for the plugins are part of Relay's own window. They stay hidden or do nothing until the plugin is installed.

`catalog.json` is the list for Relay v3.0.0. Newer versions use `catalog-v2.json`.

## Build them yourself

```powershell
.\build.ps1
```

This builds every plugin for x64 and ARM64 into `dist` and updates `catalog-v2.json` to match. The shared interface between Relay and its plugins is in [`relay-plugin-sdk`](relay-plugin-sdk).

Relay only installs plugins from this repository's catalog, so to try your own build in Relay, commit it to a fork and point `DEFAULT_CATALOG_URL` in `app/src/plugins/catalog.rs` to that fork.
