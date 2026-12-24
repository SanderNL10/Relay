### Simple
- **Uniform text sizing:** Normalized font sizes and weights across all 29 languages so Chinese, Japanese, Korean, Thai, Hindi, Arabic, Cyrillic, and Latin look consistent.
- **Faster builds:** Kept the build cache between runs and switched to parallel ThinLTO so rebuilds are dramatically faster.

### Advanced
- **Optical font metric scaling (`i18n/mod.rs`):** Added `font_scale_for_code` calibrated against Windows TTF/TTC cap heights (`zh-CN`/`zh-TW` `0.90`, `ko` `0.91`, `ja` `0.92`, `ar`/`hi` `0.95`, `th` `1.04`, others `1.00`) and `ui_weight_for_code` (`500` for fonts without a SemiBold face, `600` otherwise) via `Tr.fs-12`–`Tr.fs-18` and `Tr.weight-ui`.
- **Consistent chrome & dropdown rows:** Locked `"Relay"` titlebar/footer/version text to `Segoe UI` and numbers/hotkeys/symbols to `Cascadia Mono` / `Segoe UI`. Each language row in the searchable picker scales with its own font family and metric factor.
- **Permanent fast-build setup (`build.bat`, `app/Cargo.toml`):** Removed automatic `cargo clean` after builds (added explicit `build.bat clean`), switched `[profile.release]` to `lto = "thin"` + `codegen-units = 16`, and enabled `incremental = true` on `[profile.release-fast]`.
- **Docs & store listings:** Updated `README.md`, GitHub metadata, and SourceForge overview descriptions with current architecture and feature details.
