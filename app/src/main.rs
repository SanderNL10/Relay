#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod color_scan;
mod engine;
mod i18n;
mod overlay;
mod plugins;
mod sfx;
mod storage;
mod tray;
mod types;
mod updater;
mod win32_input;
mod callbacks_clicker;
mod clicker_engine;
mod callbacks_color;
mod callbacks_macro;
mod callbacks_plugins;
mod callbacks_settings;
mod event_loop;
mod ui_sync;
mod win_app;
#[cfg(test)]
mod headless_tests;

use ui_sync::*;

slint::include_modules!();

use engine::Engine;
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalSize, ModelRc, PhysicalPosition, SharedString,
    Timer, TimerMode, VecModel,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray::{TrayEvent, TrayHandle};
use types::{
    compute_macro_cycle_ms, format_hotkey, HotkeyBind, MacroStep, WindowInfo, STATE_BURST,
    STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING, STATE_WATCHING,
};
use updater::{ReleaseInfo, UpdateEvent};
use win32_input::{
    apply_rounded_corners_to_own_windows, current_modifiers, enumerate_windows, get_cursor_pos,
    is_point_in_own_window, is_vk_down,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickMode {
    None,
    FixedClick,
    MultiClick,
    MacroClick,
    EditStepClick,
    ColorArea,
    ColorImage,
}

pub(crate) struct UiState {
    pub(crate) selected_step: Option<usize>,
    pub(crate) capture_keys: bool,
    pub(crate) rebind_step_key: bool,
    pub(crate) rebinding_slot: Option<u8>,
    pub(crate) pick_mode: PickMode,
    pub(crate) pick_armed: bool,
    pub(crate) pick_r_armed: bool,
    pub(crate) pick_placed: usize,
    pub(crate) last_live_state: std::cell::Cell<u8>,
    pub(crate) prev_keys: [bool; 256],
    pub(crate) windows: Vec<WindowInfo>,
    pub(crate) win_idx: usize,
    pub(crate) saved_macros: Vec<(String, usize, Option<String>)>,
    pub(crate) toast_until: Option<Instant>,
    pub(crate) clear_confirm_until: Option<Instant>,
    pub(crate) delete_preset_confirm: Option<(usize, Instant)>,
    pub(crate) macro_baseline: Option<String>,
    pub(crate) pending_macro_load: Option<(i32, Instant)>,
    pub(crate) pick_minimized: bool,
    pub(crate) pick_hid_main: bool,
    pub(crate) pick_hid_hud: bool,
    pub(crate) pick_overlay: Option<overlay::PickOverlay>,
    pub(crate) capture_gen: u64,
    pub(crate) color_snapshot: Option<color_scan::ScreenSnapshot>,
    pub(crate) color_area_first: Option<(i32, i32)>,
    pub(crate) color_drag_cur: Option<(i32, i32)>,
    pub(crate) color_hover_pt: Option<(i32, i32)>,
    pub(crate) color_hover_rect: Option<(i32, i32, i32, i32)>,
    pub(crate) preview_tmpl: RefCell<Option<Arc<color_scan::ImageTemplate>>>,
    pub(crate) hud: Option<FloatingBarWindow>,
    pub(crate) update_available: Option<ReleaseInfo>,
    pub(crate) update_checking: bool,
    pub(crate) update_downloading: bool,
    pub(crate) update_confirm_until: Option<Instant>,
    pub(crate) update_status: Option<String>,
    pub(crate) update_tx: Sender<UpdateEvent>,
    pub(crate) update_rx: Receiver<UpdateEvent>,
}

/// (name, step count, legacy per-macro play key; saved macros now use the global Play key)
pub(crate) fn load_saved_macro_summaries() -> Vec<(String, usize, Option<String>)> {
    storage::list_named_macros()
        .into_iter()
        .map(|n| {
            let m = storage::load_named_macro(&n);
            let count = m.as_ref().map(|m| m.steps.len()).unwrap_or(0);
            (n, count, None)
        })
        .collect()
}

impl UiState {
    fn new() -> Self {
        let (update_tx, update_rx) = mpsc::channel();
        Self {
            selected_step: None,
            capture_keys: false,
            rebind_step_key: false,
            rebinding_slot: None,
            pick_mode: PickMode::None,
            pick_armed: false,
            pick_r_armed: false,
            pick_placed: 0,
            last_live_state: std::cell::Cell::new(STATE_IDLE),
            prev_keys: [false; 256],
            windows: Vec::new(),
            win_idx: 0,
            saved_macros: load_saved_macro_summaries(),
            toast_until: None,
            clear_confirm_until: None,
            delete_preset_confirm: None,
            macro_baseline: None,
            pending_macro_load: None,
            pick_minimized: false,
            pick_hid_main: false,
            pick_hid_hud: false,
            pick_overlay: None,
            capture_gen: 0,
            color_snapshot: None,
            color_area_first: None,
            color_drag_cur: None,
            color_hover_pt: None,
            color_hover_rect: None,
            preview_tmpl: RefCell::new(None),
            hud: None,
            update_available: None,
            update_checking: false,
            update_downloading: false,
            update_confirm_until: None,
            update_status: None,
            update_tx,
            update_rx,
        }
    }

    fn refresh_saved_macros(&mut self) {
        self.saved_macros = load_saved_macro_summaries();
    }

    fn clear_window_cache(&mut self, ui: &MainWindow) {
        self.windows.clear();
        self.windows.shrink_to_fit();
        ui.set_open_windows(ModelRc::default());
    }

    fn snapshot_keys(&mut self) {
        for (vk, key) in self.prev_keys.iter_mut().enumerate().take(255).skip(1) {
            *key = is_vk_down(vk as i32);
        }
    }

    fn is_capturing_any_key(&self) -> bool {
        self.capture_keys || self.rebind_step_key || self.rebinding_slot.is_some()
    }
}

fn main() {
    // Log any release-mode panic (since panic="abort" + windows_subsystem="windows" hides stderr).
    std::panic::set_hook(Box::new(|info| {
        let log_path = storage::data_dir().join("crash.log");
        let _ = std::fs::write(log_path, format!("{info}\n"));
    }));

    if std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall")) {
        let _ = win_app::unregister_windows_app();
        return;
    }
    win_app::set_app_user_model_id();
    // Unlock 1 ms Windows timer resolution so Slint's refresh-rate frame throttle hits full monitor Hz (120-240 Hz).
    let _high_res_timer = win32_input::HighResTimerGuard::new();

    let mut cfg = storage::load_config();
    i18n::set_language(&cfg.safety.language);
    let just_updated = !cfg.safety.last_seen_version.is_empty()
        && cfg.safety.last_seen_version != updater::CURRENT_VERSION;
    let show_whats_new_now = just_updated && cfg.safety.show_whats_new_after_update;
    if cfg.safety.last_seen_version != updater::CURRENT_VERSION {
        cfg.safety.last_seen_version = updater::CURRENT_VERSION.to_string();
        storage::save_config(&cfg);
    }

    if cfg.safety.windows_app_registered {
        if let Ok(exe) = std::env::current_exe() {
            if !win_app::is_dev_or_test_binary(&exe) {
                let _ = win_app::register_windows_app(&exe);
            }
        }
    }

    let hud_on_start = cfg.safety.hud_enabled;
    let notify_updates_on_start = cfg.safety.update_notifications;
    let sounds_on_start = cfg.safety.sounds;
    let doc = types::MacroDoc::default();
    let eng = Engine::new(cfg, doc);

    let ui = MainWindow::new().expect("failed to create Slint MainWindow");
    i18n::apply_to_main(&ui);
    let state = Rc::new(RefCell::new(UiState::new()));
    let tray = Rc::new(TrayHandle::spawn());

    sync_all(&ui, &eng, &state.borrow(), true);
    if show_whats_new_now {
        ui.set_whats_new_open(true);
    }
    if hud_on_start {
        ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), true);
        let (bench_running, bench_rem) = eng
            .bench
            .lock()
            .map(|b| (b.running, if b.running { b.live_remaining_sec() } else { 0.0 }))
            .unwrap_or((false, 0.0));
        sync_live(&ui, &eng, &state.borrow(), bench_running, bench_rem);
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

    // Custom Topbar window controls (drag, minimize, close)
    {
        let uw = ui.as_weak();
        ui.on_window_drag(move |dx, dy| {
            if let Some(u) = uw.upgrade() {
                let pos = u.window().position();
                let sf = u.window().scale_factor();
                u.window().set_position(PhysicalPosition::new(
                    pos.x + (dx * sf) as i32,
                    pos.y + (dy * sf) as i32,
                ));
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_window_minimize(move || {
            if let Some(u) = uw.upgrade() {
                u.window().set_minimized(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        ui.on_window_close(move || {
            let to_tray = e.config.lock().unwrap().safety.minimize_to_tray;
            if let Some(u) = uw.upgrade() {
                let _ = u.hide();
            }
            if !to_tray {
                if let Some(h) = st.borrow().hud.as_ref() {
                    let _ = h.hide();
                }
                tr.shutdown();
                let _ = slint::quit_event_loop();
            } else {
                win32_input::trim_working_set();
            }
        });
    }

    // App closed = NO bar (keep bar alive when hiding to tray)
    {
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        ui.window().on_close_requested(move || {
            let to_tray = e.config.lock().unwrap().safety.minimize_to_tray;
            if to_tray {
                win32_input::trim_working_set();
                CloseRequestResponse::HideWindow
            } else {
                if let Some(h) = st.borrow().hud.as_ref() {
                    let _ = h.hide();
                }
                tr.shutdown();
                let _ = slint::quit_event_loop();
                CloseRequestResponse::HideWindow
            }
        });
    }

    // Wire Smooth Speed Test & Apply Recommended Speed
    {
        let e = eng.clone();
        ui.on_run_cpu_bench(move || {
            let was_running = e.bench.lock().unwrap().running;
            if !was_running {
                sfx::play(sfx::Sound::Start);
            }
            e.start_cpu_bench();
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_apply_recommended_cps(move || {
            let rec = e.bench.lock().unwrap().recommended_cps;
            if rec >= 1.0 {
                sfx::play(sfx::Sound::Success);
                let cap_cleared = {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = rec;
                    let cleared = c.clicker.speed_cap_cps > 0.0 && c.clicker.speed_cap_cps < rec;
                    if cleared {
                        c.clicker.speed_cap_cps = 0.0;
                    }
                    storage::save_config(&c);
                    cleared
                };
                if let Some(u) = uw.upgrade() {
                    let rec_s = format!("{:.0}", rec);
                    let msg = if cap_cleared {
                        i18n::tf("clicker_toast_applied_cps_cap", &[&rec_s])
                    } else {
                        i18n::tf("clicker_toast_applied_cps", &[&rec_s])
                    };
                    show_toast(&u, &mut st.borrow_mut(), msg);
                    sync_all(&u, &e, &st.borrow(), true);
                }
            }
        });
    }

    // Wire Floating Bar
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_hud(move || {
            sfx::play(sfx::Sound::Tap);
            let show = {
                let mut c = e.config.lock().unwrap();
                c.safety.hud_enabled = !c.safety.hud_enabled;
                storage::save_config(&c);
                c.safety.hud_enabled
            };
            ensure_hud(uw.clone(), e.clone(), &mut st.borrow_mut(), show);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_hud_widget(move |slot| {
            let blocked = {
                let mut c = e.config.lock().unwrap();
                let enabled = c.hud.enabled_count();
                let target = match slot {
                    0 => &mut c.hud.show_status,
                    1 => &mut c.hud.show_clicks,
                    2 => &mut c.hud.show_cps,
                    3 => &mut c.hud.show_clicker_btn,
                    4 => &mut c.hud.show_play_btn,
                    5 => &mut c.hud.show_rec_btn,
                    6 => &mut c.hud.show_open_btn,
                    _ => return,
                };
                if *target && enabled <= 1 {
                    true
                } else {
                    *target = !*target;
                    storage::save_config(&c);
                    sfx::play(sfx::Sound::Tap);
                    false
                }
            };
            if let Some(u) = uw.upgrade() {
                if blocked {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        i18n::t("settings_toast_keep_hud_widget"),
                    );
                }
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }

    callbacks_clicker::wire_clicker(&ui, &eng, &state);
    callbacks_color::wire_color(&ui, &eng, &state);
    callbacks_macro::wire_macro(&ui, &eng, &state);
    callbacks_settings::wire_settings(&ui, &eng, &state);
    callbacks_plugins::wire_plugins(&ui, &eng, &state);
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
        sfx::warm();
    }
    Timer::single_shot(Duration::from_millis(1500), || {
        win32_input::trim_working_set();
    });
    // Keep event loop alive when MainWindow hides (for frozen screen capture & minimize-to-tray).
    let _ = slint::run_event_loop_until_quit();
    if let Some(h) = state.borrow().hud.as_ref() {
        let _ = h.hide();
    }
    tray.shutdown();
    eng.shutdown();
}

