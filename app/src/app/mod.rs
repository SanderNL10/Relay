//! The Relay window: start-up, shared imports for the modules below, and their wiring.

mod callbacks;
mod event_loop;
mod key_capture;
mod picker;
mod state;
mod sync;
#[cfg(test)]
mod window_tests;

use crate::data::{relay_file, storage, types};
use crate::engine::{undo, lock_or_recover, Engine};
use crate::plugins::{self, abi, catalog, floating_bar, host, scheduler, screen_trigger, themes};
use crate::system::{input, pick_overlay, shell, sounds};
use crate::{i18n, updater};
use crate::{ChangelogItem, Fx, LanguageItem, MainWindow, MultiPointItem, NavTabItem, PluginItem, RelayImportFileItem, SavedMacroItem, ScheduleRowItem, SpotGearWindow, StepRow, ThemeCardItem, TimelineSegItem, WindowItem};
use callbacks::macro_library::load_saved_macro_summaries;
use key_capture::*;
use picker::*;
use state::*;
use sync::*;

use crate::data::types::{
    compute_macro_cycle_ms, format_hotkey, HotkeyBind, MacroStep, STATE_BURST,
    STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING, STATE_WATCHING,
};
use crate::system::input::{
    apply_rounded_corners_to_own_windows, current_modifiers, get_cursor_pos,
    is_point_in_own_window, is_vk_down,
};
use crate::system::tray::{TrayEvent, TrayHandle};
use crate::updater::{ReleaseInfo, UpdateEvent};
use slint::{
    CloseRequestResponse, ComponentHandle, ModelRc, PhysicalPosition, SharedString, Timer,
    TimerMode, VecModel,
};
use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) fn run() {
    shell::set_app_user_model_id();
    let mut cfg = storage::load_config();
    if !cfg.safety.welcome_completed {
        let detected = i18n::detect_system_language();
        cfg.safety.language = detected.to_string();
    }
    let lang_meta = i18n::set_language(&cfg.safety.language);
    let just_updated = !cfg.safety.last_seen_version.is_empty()
        && cfg.safety.last_seen_version != updater::CURRENT_VERSION;
    let show_whats_new_now = just_updated && cfg.safety.show_whats_new_after_update;
    let show_welcome_now = !cfg.safety.welcome_completed;
    if cfg.safety.last_seen_version != updater::CURRENT_VERSION {
        cfg.safety.last_seen_version = updater::CURRENT_VERSION.to_string();
        storage::save_config(&cfg);
    }

    if cfg.safety.windows_app_registered {
        if let Ok(exe) = std::env::current_exe() {
            if !shell::is_dev_or_test_binary(&exe) {
                let _ = std::thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let _ = shell::register_windows_app(&exe);
                    });
            }
        }
    }

    let notify_updates_on_start = cfg.safety.update_notifications;
    let sounds_on_start = cfg.safety.sounds;
    let doc = types::MacroDoc::default();
    let eng = Engine::new(cfg, doc);

    let ui = MainWindow::new().expect("failed to create Slint MainWindow");
    i18n::apply_to_main(&ui);
    let state = Rc::new(RefCell::new(UiState::new()));
    let tray = Rc::new(TrayHandle::spawn());

    let restored = storage::load_draft();
    let draft_restored = restored.is_some();
    if let Some(doc) = restored {
        // No baseline, so it counts as unsaved.
        *lock_or_recover(&eng.macro_doc) = doc;
    }

    sync_all(&ui, &eng, &state.borrow(), true);
    callbacks::plugins::refresh_plugin_flags_and_nav(&ui, &eng);
    if show_welcome_now {
        ui.set_welcome_lang(lang_meta.native_name.into());
        ui.set_welcome_lang_flag(i18n::flags::flag_image(lang_meta.code));
        ui.set_welcome_open(true);
    } else if show_whats_new_now {
        ui.set_whats_new_open(true);
    }
    // Opt-in startup update check (only runs when user has update notifications enabled)
    if notify_updates_on_start {
        let tx = state.borrow().update_tx.clone();
        let _ = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send(UpdateEvent::CheckDone {
                    manual: false,
                    result: res,
                });
            });
    }

    callbacks::wire_all(&ui, &eng, &state, &tray);
    {
        // A plugin only counts as on once its DLL really loads, so start from "all off".
        eng.config.lock().unwrap().plugins.enabled_ids.clear();
        callbacks::plugins::reload_installed_plugins(&ui, &eng, &state);
        storage::save_config(&eng.config.lock().unwrap());
        callbacks::plugins::start_cloud_catalog_fetch(&mut state.borrow_mut());
    }
    let mut notices = Vec::new();
    let recovered = storage::CONFIG_RECOVERED.swap(false, Ordering::Relaxed);
    if recovered {
        notices.push(i18n::t("toast_settings_recovered"));
    }
    if draft_restored {
        notices.push(i18n::t("toast_macro_restored"));
    }
    if !notices.is_empty() {
        show_toast(&ui, &mut state.borrow_mut(), if recovered { Note::Warning } else { Note::Done }, notices.join(" · "));
    }
    let _periodic_timer = event_loop::start_periodic_timer(&ui, &eng, &state, &tray);

    // Apply rounded corners once the winit event loop has mapped the window
    let round_timer = Timer::default();
    round_timer.start(TimerMode::SingleShot, Duration::from_millis(60), || {
        apply_rounded_corners_to_own_windows();
    });

    if ui.global::<Fx>().get_on() {
        ui.set_win_reveal(0.0);
        let uw = ui.as_weak();
        Timer::single_shot(Duration::from_millis(20), move || {
            if let Some(u) = uw.upgrade() {
                u.set_win_reveal(1.0);
            }
        });
    }
    let _ = ui.show();
    apply_rounded_corners_to_own_windows();
    if sounds_on_start {
        sounds::warm();
    }
    Timer::single_shot(Duration::from_millis(1500), || {
        input::trim_working_set();
    });
    // Keep event loop alive when MainWindow hides (for frozen screen capture & minimize-to-tray).
    let _ = slint::run_event_loop_until_quit();
    tray.shutdown();
    eng.shutdown();
    // Every quit path ends here: window close, tray Exit and update relaunch.
    callbacks::macro_library::persist_draft(&eng, &state.borrow());
    callbacks::plugins::shutdown_plugins(&state);
}
