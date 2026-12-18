v2.5.6 finishes the remaining UX audit fixes: a two-row Macro Click-step inspector so buttons never clip, and subtab switching sounds + hotkey-capture cleanup across all tabs.

### New in v2.5.6
- **Macro Click-step inspector:** moved `Name`, `X`, and `Y` onto a second row so `More`, `Copy`, and `Done` never clip
- **Subtab switching:** switching subtabs in Auto Clicker, Macro, and Settings plays a subtle tap sound and cleanly cancels any active hotkey capture

### From v2.5.5
- **Apple-style icon & Task Manager name:** new obsidian glass cursor icon across the app, taskbar, and repo, and clean `Relay` name in Windows Task Manager
- **Polished effects & sounds:** Effects switch strictly controls every animation (including the Floating Bar and Test Pad); tab hover slides both icon and text; tab switches play subtle sounds; textboxes react smoothly on hover and focus
- **UX audit fixes:** fixed blank window when reopening from Floating Bar with Effects on, fixed Sounds toggle playing with stale state, removed the 3-spot chip truncation cap, and routed Floating Bar Start/Play through full safety guards
- **Faster builds & root binary:** `build.bat` outputs `Relay.exe` directly in the repository root and compiles faster (`opt-level = 1` app crate, `opt-level = 3` dependencies)
