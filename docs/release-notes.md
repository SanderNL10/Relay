### Simple
- **Plugins tab:** Added an empty Plugins tab in the sidebar with a modular icon, ready for future optional plugins.
- **Monitor-Hz smooth animations:** Unlocked full monitor refresh rate pacing and restored wobbly spring physics across buttons, switches, tabs, and dropdowns.
- **Neutral polish & glowing tab pill:** Refined spacing, neutral graphite colors, rounded glowing sidebar tab pill, active tab icon/label glow, and animated Language dropdown unfold/scroll/filter rows.
- **Macro & Trigger UI fixes:** Fixed clipped step delete icons, Saved macro Update button label, Trigger red Stop state, and Target window/Language dropdown layouts.

### Advanced
- **Extensible Plugins framework (`plugins.rs`, `callbacks_plugins.rs`, `plugins_tab.slint`):** Added empty `REGISTRY`, `PluginConfig { enabled_ids }` persisted in `config_rs.json`, and 7 core Plugins keys translated across all 29 languages (368/368 keys in parity).
- **Monitor-Hz pacing & SIMD (`main.rs`, `app/Cargo.toml`):** Held `HighResTimerGuard` (`timeBeginPeriod(1)`) so Slint's `refresh_rate_millihertz()` frame throttle hits full monitor Hz (60–360+ Hz), and added `opt-level = 3` overrides in `[profile.dist]` for `i-slint-renderer-software`, `swash`, `zeno`, and `softbuffer`.
- **Wobbly spring animations (`app.slint`, `nav.slint`, `widgets.slint`, `settings_tab.slint`):** Switched main tabs back to conditional rendering (zero full-window CPU alpha-blend), added gliding rounded active surface pill + glowing `4.5×15px` rounded capsule indicator, active-only feathered white icon/label glow, always-mounted animated Language dropdown unfold/scroll/filter rows (`content-y` / `visible-height`), and elastic spring curves across controls.
- **Unslop craft & bug fixes:** Pure neutral grey palette (removed decorative green/blue/amber accents), Macro `24×24` `Path` delete icon + timeline cycle readout/ticks + `Update <name>` CTA, Clicker running pill + reordered multi-spot chips + `Pacing` group, Trigger red Stop CTA + `44×44` preview + `KbdCap` shortcut, white overlay marker `#3`, compact keycap Hotkeys, and non-clipped 7-row Language dropdown.
