### Simple
- **Thinner tab indicator:** Slimmed down the glowing rounded white vertical bar next to the active sidebar tab for a cleaner, more balanced look.
- **Smaller executable:** Trimmed the bundled translation data and build optimization overrides to shrink the portable app without losing smooth monitor-Hz animations.
- **Lower memory footprint:** Added startup and tray working-set trimming, lazy sound initialization, and closed-dropdown cleanup so idle overhead stays lower.

### Advanced
- **Sidebar indicator geometry (`app/ui/app.slint`):** Slimmed the active sidebar tab indicator pill from `4.5×15px` to `3×16px` (`border-radius: 1.5px`, `x: 17px`) while keeping the pure-white drop-shadow glow and `260ms` wobbly spring glide.
- **Binary size reductions (`app/Cargo.toml`, `app/build.rs`, `app/.cargo/config.toml`):** Removed `opt-level = 3` overrides on `swash` and `zeno` (kept on `i-slint-renderer-software` and `softbuffer` for full monitor-Hz software rendering), compressed each of the 29 language packs individually with `flate2` (`rust_backend`, `Compression::best()`), and upgraded MSVC linker flags to `/OPT:ICF=10` and `/DEBUG:NONE`.
- **Memory cleanup (`app/src/win32_input.rs`, `app/src/main.rs`, `app/src/i18n/mod.rs`, `app/src/callbacks_settings.rs`):** Decompresses only the active language block on demand via `OnceLock`, trims cold startup pages via `SetProcessWorkingSetSize` once 1.5 s after startup and when hiding to tray, skips `sfx::warm()` when sounds are disabled, and clears `filtered-languages` after the Language dropdown close animation completes.
