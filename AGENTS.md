# Relay: notes for AI agents

Windows auto clicker and macro recorder. Rust + Slint (software renderer), code in `app/`.

## Build, test, release
- Release builds only: `cd app; cargo build --release`, then copy `target/release/Relay.exe` to `dist\Relay.exe` (or run `build.bat`).
- Tests (never skip): `cd app; cargo test --profile release-fast` (unit + headless UI). Headless renders: set `RELAY_HEADLESS_OUT=<dir>` and optionally `RELAY_HEADLESS_SCALE=2`.
- Release: bump `app/Cargo.toml`, add entries to `current_version_changelog` in `app/src/updater.rs` and to `docs/release-notes.md`, commit, push, then `.\release.ps1 vX.Y.Z`. No CI: releases are built locally and uploaded with their SHA-256. SourceForge (`relay`) mirrors GitHub releases.
- Every commit body, release note and in-app changelog lists all changes.

## Writing rules
- Describe what the app does. No RAM, "zero bloat", offline or no-network claims.
- Check every claim in the code first.
- Never use macro names from the user's own saved macros (headless renders load them) in anything public.
- Trailers live in `docs/` (`trailer.mp4`, `.gif`, `.jpg`); `brag-output/` is local only. Keep `brag-output/work/relay-config-backup` (user's macro backup).
