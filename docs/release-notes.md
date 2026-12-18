v2.5.5 introduces an Apple-style obsidian glass cursor icon, a clean Relay name in Task Manager, strict Effects gating across main window and Floating Bar, tab-switch sounds, interactive textboxes, and fixes from our UX audit.

### New in v2.5.5
- **Apple-style icon & Task Manager name:** new obsidian glass cursor icon across the app, taskbar, and repo, and clean `Relay` name in Windows Task Manager
- **Polished effects & sounds:** Effects switch strictly controls every animation (including the Floating Bar and Test Pad); tab hover slides both icon and text; tab switches play subtle sounds; textboxes react smoothly on hover and focus
- **UX audit fixes:** fixed blank window when reopening from Floating Bar with Effects on, fixed Sounds toggle playing with stale state, removed the 3-spot chip truncation cap, and routed Floating Bar Start/Play through full safety guards
- **Faster builds & root binary:** `build.bat` outputs `Relay.exe` directly in the repository root and compiles faster (`opt-level = 1` app crate, `opt-level = 3` dependencies)
