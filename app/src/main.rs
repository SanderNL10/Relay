#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Relay: auto clicker and macro recorder for Windows.
//!
//! - `app`: the window, its callbacks and the on-screen picker
//! - `engine`: clicking, macro recording and playback
//! - `plugins`: installing and talking to the plugin DLLs
//! - `data`: settings, macros and `.relay` files
//! - `system`: Windows input, windows, sounds, tray and downloads
//! - `updater`: new versions and release notes
//! - `i18n`: translations

mod app;
mod data;
mod engine;
mod i18n;
mod plugins;
mod system;
mod updater;

slint::include_modules!();

fn main() {
    if updater::handle_update_cli_args() {
        return;
    }

    // Log any release-mode panic (since panic="abort" + windows_subsystem="windows" hides stderr).
    std::panic::set_hook(Box::new(|info| {
        let log_path = data::storage::data_dir().join("crash.log");
        let _ = std::fs::write(log_path, format!("{info}\n"));
    }));

    if std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall")) {
        let _ = system::shell::unregister_windows_app();
        return;
    }
    if system::shell::claim_single_instance(&data::storage::data_dir()) {
        app::run();
    }
}
