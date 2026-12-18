#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod overlay;
mod sfx;
mod storage;
mod tray;
mod types;
mod updater;
mod win32_input;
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
    STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING,
};
use updater::{ReleaseInfo, UpdateEvent};
use win32_input::{
    apply_rounded_corners_to_own_windows, current_modifiers, enumerate_windows, get_cursor_pos,
    is_point_in_own_window, is_vk_down, trim_working_set,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickMode {
    None,
    FixedClick,
    MultiClick,
    MacroClick,
    EditStepClick,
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
    pub(crate) pick_minimized: bool,
    pub(crate) pick_overlay: Option<overlay::PickOverlay>,
    pub(crate) hud: Option<FloatingBarWindow>,
    pub(crate) test_pad_clicks: u32,
    pub(crate) test_pad_times: std::collections::VecDeque<Instant>,
    pub(crate) test_pad_last_click: Option<Instant>,
    pub(crate) test_pad_flash_until: Option<Instant>,
    pub(crate) update_available: Option<ReleaseInfo>,
    pub(crate) update_busy: bool,
    pub(crate) update_confirm_until: Option<Instant>,
    pub(crate) update_status: String,
    pub(crate) update_tx: Sender<UpdateEvent>,
    pub(crate) update_rx: Receiver<UpdateEvent>,
}

/// (name, step count, its own play key if it has one)
pub(crate) fn load_saved_macro_summaries() -> Vec<(String, usize, Option<String>)> {
    storage::list_named_macros()
        .into_iter()
        .map(|n| {
            let m = storage::load_named_macro(&n);
            let count = m.as_ref().map(|m| m.steps.len()).unwrap_or(0);
            let key = m
                .and_then(|m| m.hotkeys)
                .filter(|h| h.play.vk != 0)
                .map(|h| types::format_hotkey(h.play.vk, h.play.modifiers));
            (n, count, key)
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
            pick_minimized: false,
            pick_overlay: None,
            hud: None,
            test_pad_clicks: 0,
            test_pad_times: std::collections::VecDeque::with_capacity(64),
            test_pad_last_click: None,
            test_pad_flash_until: None,
            update_available: None,
            update_busy: false,
            update_confirm_until: None,
            update_status: "You're up to date".to_string(),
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
        for vk in 1..255 {
            self.prev_keys[vk] = is_vk_down(vk as i32);
        }
    }

    fn is_capturing_any_key(&self) -> bool {
        self.capture_keys || self.rebind_step_key || self.rebinding_slot.is_some()
    }
}

fn main() {
    if std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall")) {
        let _ = win_app::unregister_windows_app();
        return;
    }
    win_app::set_app_user_model_id();

    let mut cfg = storage::load_config();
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
    let doc = types::MacroDoc::default();
    let eng = Engine::new(cfg, doc);

    let ui = MainWindow::new().expect("failed to create Slint MainWindow");
    let state = Rc::new(RefCell::new(UiState::new()));
    let tray = Rc::new(TrayHandle::spawn());

    sync_all(&ui, &eng, &state.borrow(), true);
    if show_whats_new_now {
        ui.set_whats_new_open(true);
    }
    if hud_on_start {
        ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), true);
        sync_live(&ui, &eng, &state.borrow());
    }

    // Opt-in startup update check (only runs when user has update notifications enabled)
    if notify_updates_on_start {
        let tx = state.borrow().update_tx.clone();
        let _ = std::thread::Builder::new()
            .stack_size(64 * 1024)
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
                trim_working_set();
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
            let fx_on = uw.upgrade().map(|u| u.global::<Fx>().get_on()).unwrap_or(false);
            let delay = if fx_on {
                if let Some(u) = uw.upgrade() {
                    u.set_win_reveal(0.0);
                }
                Duration::from_millis(165)
            } else {
                Duration::from_millis(0)
            };
            let uw2 = uw.clone();
            let st2 = st.clone();
            let tr2 = tr.clone();
            let finish_close = move || {
                if to_tray {
                    if let Some(u) = uw2.upgrade() {
                        let _ = u.hide();
                        trim_working_set();
                    }
                } else {
                    if let Some(h) = st2.borrow().hud.as_ref() {
                        let _ = h.hide();
                    }
                    tr2.shutdown();
                    let _ = slint::quit_event_loop();
                }
            };
            if delay.is_zero() {
                finish_close();
            } else {
                Timer::single_shot(delay, finish_close);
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
                trim_working_set();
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

    // Wire CPU Benchmark & Apply Recommended Speed
    {
        let e = eng.clone();
        ui.on_run_cpu_bench(move || e.start_cpu_bench());
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_apply_recommended_cps(move || {
            let rec = e.bench.lock().unwrap().recommended_cps;
            if rec >= 1.0 {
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
                    let msg = if cap_cleared {
                        format!("Applied {:.0} CPS (cleared lower speed cap)", rec)
                    } else {
                        format!("Applied recommended {:.0} CPS", rec)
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
                    false
                }
            };
            if let Some(u) = uw.upgrade() {
                if blocked {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        "Keep at least one widget on the bar",
                    );
                }
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }

    // Wire Clicker Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps(move |s| {
            if let Ok(v) = s.trim().parse::<f64>() {
                {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = v.clamp(0.1, 1000.0);
                    storage::save_config(&c);
                }
                if let Some(u) = uw.upgrade() {
                    u.set_interval_ms_text(format!("{:.0}", 1000.0 / v.clamp(0.1, 1000.0)).into());
                    sync_all(&u, &e, &st.borrow(), false);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_interval_ms(move |s| {
            if let Ok(ms) = s.trim().parse::<f64>() {
                let cps = (1000.0 / ms.max(1.0)).clamp(0.1, 1000.0);
                {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = cps;
                    storage::save_config(&c);
                }
                if let Some(u) = uw.upgrade() {
                    u.set_cps_text(format!("{:.1}", cps).into());
                    sync_all(&u, &e, &st.borrow(), false);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps_preset(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.cps = v as f64;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_speed_cap(move |s| {
            let v = s.trim().parse::<f64>().unwrap_or(0.0).clamp(0.0, 1000.0);
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.speed_cap_cps = v;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_btn(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.button = v.clamp(0, 2) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_act(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.action = if v == 2 { 3 } else { v.clamp(0, 1) as u8 };
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_rep_mode(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.repeat_mode = v.clamp(0, 2) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_click_rep_count(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.repeat_count = v.clamp(1, 1_000_000);
                storage::save_config(&c);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_click_rep_sec(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.repeat_seconds = v.clamp(1, 86_400);
                storage::save_config(&c);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_target_mode(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.target_mode = v.clamp(0, 2) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_fixed_x(move |s| {
            if let Ok(v) = s.trim().parse::<i32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.fixed_x = v;
                storage::save_config(&c);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_fixed_y(move |s| {
            if let Ok(v) = s.trim().parse::<i32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.fixed_y = v;
                storage::save_config(&c);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_fixed(move || {
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::FixedClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_multi(move || {
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::MultiClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_remove_multi(move |idx| {
            {
                let mut c = e.config.lock().unwrap();
                if (idx as usize) < c.clicker.multi_points.len() {
                    c.clicker.multi_points.remove(idx as usize);
                    storage::save_config(&c);
                }
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_clear_multi(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.multi_points.clear();
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_trig_mode(move |v| {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.trigger_mode = v.clamp(0, 2) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_burst_count(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.burst_count = v.clamp(1, 1000);
                storage::save_config(&c);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_start_delay(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.clicker.start_delay_sec = v.clamp(0, 60);
                storage::save_config(&c);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_click_humanize(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.humanize = !c.clicker.humanize;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_test_pad_clicked(move || {
            let now = Instant::now();
            let mut s = st.borrow_mut();
            let delta_ms = s
                .test_pad_last_click
                .map(|prev| now.duration_since(prev).as_secs_f64() * 1000.0);
            s.test_pad_last_click = Some(now);
            s.test_pad_flash_until = Some(now + Duration::from_millis(85));
            s.test_pad_clicks = s.test_pad_clicks.saturating_add(1);
            s.test_pad_times.push_back(now);
            let cutoff = now - Duration::from_secs(1);
            while matches!(s.test_pad_times.front(), Some(&t) if t < cutoff) {
                s.test_pad_times.pop_front();
            }
            let cps = s.test_pad_times.len() as f64;
            if let Some(u) = uw.upgrade() {
                u.set_test_pad_clicks(s.test_pad_clicks as i32);
                u.set_test_pad_cps(format!("{:.1}", cps).into());
                if let Some(ms) = delta_ms {
                    let ms_str = if ms >= 100.0 {
                        format!("{:.0} ms", ms)
                    } else {
                        format!("{:.1} ms", ms)
                    };
                    u.set_test_pad_ms(ms_str.into());
                }
                u.set_test_pad_flash(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_reset_test_pad(move || {
            let mut s = st.borrow_mut();
            s.test_pad_clicks = 0;
            s.test_pad_times.clear();
            s.test_pad_last_click = None;
            s.test_pad_flash_until = None;
            if let Some(u) = uw.upgrade() {
                u.set_test_pad_clicks(0);
                u.set_test_pad_cps("0.0".into());
                u.set_test_pad_ms("".into());
                u.set_test_pad_flash(false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_clicker(move || {
            let idle = e.state.load(Ordering::Relaxed) == STATE_IDLE;
            if idle {
                let (trig, target_mode, mp_empty, bg_no_win, needs_grace, hk_str) = {
                    let c = e.config.lock().unwrap();
                    (
                        c.clicker.trigger_mode,
                        c.clicker.target_mode,
                        c.clicker.multi_points.is_empty(),
                        c.safety.background_window_mode && c.safety.target_hwnd == 0,
                        c.clicker.target_mode == 0
                            && c.clicker.start_delay_sec == 0
                            && !c.safety.background_window_mode,
                        format_hotkey(
                            c.hotkeys.clicker_toggle.vk,
                            c.hotkeys.clicker_toggle.modifiers,
                        ),
                    )
                };
                if trig == 1 {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            format!("Hold {hk_str} to click (switch to Toggle to use Start)"),
                        );
                    }
                    return;
                }
                if target_mode == 2 && mp_empty {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Add at least 1 Multi point first");
                    }
                    return;
                }
                if bg_no_win {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            "Pick a Target window in Settings first",
                        );
                    }
                    return;
                }
                if needs_grace {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            format!("Move cursor to target — starting in 2s (or press {hk_str})"),
                        );
                    }
                }
            }
            e.toggle_clicker_with_min_delay(2);
        });
    }

    // Wire Macro Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_macro_timing(move |gap, hold, lg, fl, spd, lc, ds| {
            {
                let mut d = e.macro_doc.lock().unwrap();
                if let Ok(v) = gap.trim().parse::<u32>() {
                    d.playback.default_step_delay_ms = v.min(60_000);
                }
                if let Ok(v) = hold.trim().parse::<u32>() {
                    d.playback.default_key_hold_ms = v.min(5_000);
                }
                if let Ok(v) = lg.trim().parse::<u32>() {
                    d.playback.loop_delay_ms = v.min(60_000);
                }
                if let Ok(v) = fl.trim().parse::<u32>() {
                    d.playback.min_safety_delay_ms = v.min(1_000);
                }
                if let Ok(v) = spd.trim().parse::<f64>() {
                    d.playback.speed_multiplier = v.clamp(0.1, 10.0);
                }
                if let Ok(v) = lc.trim().parse::<u32>() {
                    d.playback.loop_count = v.clamp(1, 100_000);
                }
                if let Ok(v) = ds.trim().parse::<u32>() {
                    d.playback.duration_sec = v.clamp(1, 86_400);
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_macro_gap_preset(move |ms| {
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.playback.default_step_delay_ms = ms.max(0) as u32;
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_macro_rep_mode(move |v| {
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.playback.repeat_mode = v.clamp(0, 2) as u8;
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_macro_humanize(move || {
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.playback.humanize = !d.playback.humanize;
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_capture_keys(move || {
            let mut s = st.borrow_mut();
            s.capture_keys = !s.capture_keys;
            s.rebind_step_key = false;
            s.rebinding_slot = None;
            s.snapshot_keys();
            e.suppress_hotkeys
                .store(s.is_capturing_any_key(), Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                if s.capture_keys {
                    show_toast(&u, &mut s, "Press any key or combo to add (Esc to stop)");
                }
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_macro_click(move || {
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::MacroClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_add_macro_wait(move || {
            let idx = {
                let mut d = e.macro_doc.lock().unwrap();
                d.steps.push(MacroStep {
                    step_type: 0,
                    enabled: true,
                    delay_ms: 150,
                    ..Default::default()
                });
                storage::save_last_macro(&d);
                d.steps.len() - 1
            };
            st.borrow_mut().selected_step = Some(idx);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_add_macro_text(move || {
            let idx = {
                let mut d = e.macro_doc.lock().unwrap();
                d.steps.push(MacroStep {
                    step_type: 3,
                    enabled: true,
                    text: "Hello".into(),
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                });
                storage::save_last_macro(&d);
                d.steps.len() - 1
            };
            st.borrow_mut().selected_step = Some(idx);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_clear_macro(move || {
            let count = e.macro_doc.lock().unwrap().steps.len();
            if count == 0 {
                return;
            }
            let now = Instant::now();
            let confirmed = {
                let mut s = st.borrow_mut();
                if let Some(until) = s.clear_confirm_until {
                    if now < until {
                        s.clear_confirm_until = None;
                        true
                    } else {
                        s.clear_confirm_until = Some(now + Duration::from_secs(3));
                        false
                    }
                } else {
                    s.clear_confirm_until = Some(now + Duration::from_secs(3));
                    false
                }
            };
            if !confirmed {
                if let Some(u) = uw.upgrade() {
                    u.set_clear_macro_armed(true);
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        format!(
                            "Click Confirm? to clear {count} {}",
                            if count == 1 { "step" } else { "steps" }
                        ),
                    );
                }
                return;
            }
            e.stop_all();
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.steps.clear();
                d.name = "Untitled".into();
                storage::save_last_macro(&d);
            }
            st.borrow_mut().selected_step = None;
            if let Some(u) = uw.upgrade() {
                u.set_clear_macro_armed(false);
                show_toast(&u, &mut st.borrow_mut(), "Cleared macro steps");
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_step_enabled(move |idx| {
            {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(s) = d.steps.get_mut(idx as usize) {
                    s.enabled = !s.enabled;
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_step(move |idx| {
            let mut s = st.borrow_mut();
            let i = idx as usize;
            s.selected_step = if s.selected_step == Some(i) {
                None
            } else {
                Some(i)
            };
            s.rebind_step_key = false;
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_move_step_up(move |idx| {
            let i = idx as usize;
            if i > 0 {
                let mut d = e.macro_doc.lock().unwrap();
                if i < d.steps.len() {
                    d.steps.swap(i, i - 1);
                    storage::save_last_macro(&d);
                    let mut s = st.borrow_mut();
                    if s.selected_step == Some(i) {
                        s.selected_step = Some(i - 1);
                    }
                }
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_move_step_down(move |idx| {
            let i = idx as usize;
            {
                let mut d = e.macro_doc.lock().unwrap();
                if i + 1 < d.steps.len() {
                    d.steps.swap(i, i + 1);
                    storage::save_last_macro(&d);
                    let mut s = st.borrow_mut();
                    if s.selected_step == Some(i) {
                        s.selected_step = Some(i + 1);
                    }
                }
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_duplicate_selected_step(move || {
            let new_idx = {
                let mut s = st.borrow_mut();
                if let Some(idx) = s.selected_step {
                    let mut d = e.macro_doc.lock().unwrap();
                    if idx < d.steps.len() {
                        let cloned = d.steps[idx].clone();
                        d.steps.insert(idx + 1, cloned);
                        storage::save_last_macro(&d);
                        s.selected_step = Some(idx + 1);
                        Some(idx + 1)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if new_idx.is_some() {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), "Duplicated step");
                    sync_all(&u, &e, &st.borrow(), true);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_step_hold_preset(move |ms| {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    step.hold_ms = (ms.max(0) as u32).min(60_000);
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_step_after_preset(move |ms| {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    step.delay_after_ms = ms.clamp(0, 60_000);
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_delete_step(move |idx| {
            {
                let mut d = e.macro_doc.lock().unwrap();
                if (idx as usize) < d.steps.len() {
                    d.steps.remove(idx as usize);
                    storage::save_last_macro(&d);
                }
            }
            st.borrow_mut().selected_step = None;
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_close_inspector(move || {
            let mut s = st.borrow_mut();
            s.selected_step = None;
            s.rebind_step_key = false;
            e.suppress_hotkeys
                .store(s.is_capturing_any_key(), Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_rebind_step_key(move || {
            let mut s = st.borrow_mut();
            s.rebind_step_key = true;
            s.capture_keys = false;
            s.rebinding_slot = None;
            s.snapshot_keys();
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Press new key or combo for this step");
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_cycle_step_btn(move || {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    step.button = (step.button + 1) % 3;
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        {
            let uw = uw.clone();
            let e = e.clone();
            let st = st.clone();
            ui.on_rename_step(move |name| {
                if let Some(idx) = st.borrow().selected_step {
                    let mut d = e.macro_doc.lock().unwrap();
                    if let Some(step) = d.steps.get_mut(idx) {
                        step.name = name.trim().chars().take(40).collect();
                    }
                    storage::save_last_macro(&d);
                }
                if let Some(u) = uw.upgrade() {
                    sync_all(&u, &e, &st.borrow(), false);
                }
            });
        }
        ui.on_apply_inspector(move |delay, x, y, txt, hold, after, rep| {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    if let Ok(v) = delay.trim().parse::<u32>() {
                        step.delay_ms = v.clamp(1, 60_000);
                    }
                    if let Ok(v) = x.trim().parse::<i32>() {
                        step.x = v;
                    }
                    if let Ok(v) = y.trim().parse::<i32>() {
                        step.y = v;
                    }
                    step.text = txt.to_string();
                    step.hold_ms = hold.trim().parse::<u32>().unwrap_or(0).min(60_000);
                    step.delay_after_ms = if after.trim().is_empty() {
                        -1
                    } else {
                        after.trim().parse::<i32>().unwrap_or(-1).clamp(-1, 60_000)
                    };
                    if let Ok(v) = rep.trim().parse::<u32>() {
                        step.repeat_count = v.clamp(1, 1000);
                    }
                }
                storage::save_last_macro(&d);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_toggle_macro_record(move || e.toggle_macro_record());
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_macro_play(move || {
            let cur = e.state.load(Ordering::Relaxed);
            if cur == STATE_IDLE {
                let has_enabled = e.macro_doc.lock().unwrap().steps.iter().any(|s| s.enabled);
                if !has_enabled {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Add or enable a macro step first");
                    }
                    return;
                }
                let hk = {
                    let c = e.config.lock().unwrap();
                    format_hotkey(c.hotkeys.macro_play.vk, c.hotkeys.macro_play.modifiers)
                };
                if let Some(u) = uw.upgrade() {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        format!("Switch to target — playing in 2s (or press {hk})"),
                    );
                }
            }
            e.toggle_macro_play_with_delay(2);
        });
    }

    // Wire Settings Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_rebind_hotkey(move |slot| {
            let mut s = st.borrow_mut();
            if s.rebinding_slot == Some(slot as u8) {
                s.rebinding_slot = None;
                e.suppress_hotkeys.store(false, Ordering::Relaxed);
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, "Hotkey rebind cancelled");
                    sync_all(&u, &e, &s, false);
                }
                return;
            }
            s.rebinding_slot = Some(slot as u8);
            s.capture_keys = false;
            s.rebind_step_key = false;
            s.snapshot_keys();
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Press any key or combo (Esc to cancel)");
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_tray(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.safety.minimize_to_tray = !c.safety.minimize_to_tray;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    for (effects, cb) in [(true, 0), (false, 1)] {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let handler = move || {
            {
                let mut c = e.config.lock().unwrap();
                if effects {
                    c.safety.effects = !c.safety.effects;
                } else {
                    c.safety.sounds = !c.safety.sounds;
                }
                storage::save_config(&c);
            }
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        };
        if cb == 0 {
            ui.on_toggle_effects(handler)
        } else {
            ui.on_toggle_sounds(handler)
        }
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_corner(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.safety.corner_flick_failsafe = !c.safety.corner_flick_failsafe;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_refresh_windows(move || {
            let mut s = st.borrow_mut();
            s.windows = enumerate_windows(0);
            s.win_idx = 0;
            let n = s.windows.len();
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, format!("Found {n} windows"));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_cycle_target_window(move || {
            let mut s = st.borrow_mut();
            if s.windows.is_empty() {
                s.windows = enumerate_windows(0);
            }
            if !s.windows.is_empty() {
                s.win_idx = (s.win_idx + 1) % s.windows.len();
                let w = s.windows[s.win_idx].clone();
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = w.hwnd;
                c.safety.target_title = w.title;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_step_click(move || {
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::EditStepClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_normalize_inputs(move || {
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_open_window_picker(move || {
            let mut s = st.borrow_mut();
            s.windows = enumerate_windows(0);
            let cur_hwnd = e.config.lock().unwrap().safety.target_hwnd;
            let items: Vec<WindowItem> = s
                .windows
                .iter()
                .map(|w| WindowItem {
                    title: w.title.clone().into(),
                    active: w.hwnd == cur_hwnd && cur_hwnd != 0,
                })
                .collect();
            if let Some(u) = uw.upgrade() {
                u.set_open_windows(ModelRc::new(VecModel::from(items)));
                u.set_win_menu_open(!u.get_win_menu_open());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_target_window(move |idx| {
            let mut s = st.borrow_mut();
            let msg = if idx < 0 {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = 0;
                c.safety.target_title.clear();
                c.safety.background_window_mode = false;
                storage::save_config(&c);
                "Cleared target window".to_string()
            } else if let Some(w) = s.windows.get(idx as usize).cloned() {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = w.hwnd;
                c.safety.target_title = w.title.clone();
                storage::save_config(&c);
                format!("Target: {}", w.title)
            } else {
                return;
            };
            if let Some(u) = uw.upgrade() {
                u.set_win_menu_open(false);
                s.clear_window_cache(&u);
                show_toast(&u, &mut s, msg);
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_clear_target_window(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = 0;
                c.safety.target_title.clear();
                c.safety.background_window_mode = false;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut st.borrow_mut(), "Cleared target window");
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_bg_mode(move || {
            let blocked = {
                let mut c = e.config.lock().unwrap();
                if !c.safety.background_window_mode && c.safety.target_hwnd == 0 {
                    true
                } else {
                    c.safety.background_window_mode = !c.safety.background_window_mode;
                    storage::save_config(&c);
                    false
                }
            };
            if let Some(u) = uw.upgrade() {
                if blocked {
                    show_toast(&u, &mut st.borrow_mut(), "Pick a Target window above first");
                }
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_tab_changed(move || {
            let mut s = st.borrow_mut();
            s.capture_keys = false;
            s.rebind_step_key = false;
            s.rebinding_slot = None;
            s.pick_mode = PickMode::None;
            s.pick_armed = false;
            s.clear_confirm_until = None;
            s.delete_preset_confirm = None;
            s.update_confirm_until = None;
            e.suppress_hotkeys.store(false, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                u.set_clear_macro_armed(false);
                u.set_win_menu_open(false);
                u.set_preset_menu_open(false);
                s.clear_window_cache(&u);
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_save_macro(move |name| {
            let nm = name.trim().to_string();
            if nm.is_empty() {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), "Enter a preset name first");
                }
                return;
            }
            let saved = {
                let (mh, hud_cfg) = {
                    let c = e.config.lock().unwrap();
                    (
                        types::MacroHotkeys {
                            record: c.hotkeys.macro_record,
                            play: c.hotkeys.macro_play,
                        },
                        c.hud,
                    )
                };
                let mut doc = e.macro_doc.lock().unwrap();
                doc.hotkeys = Some(mh);
                doc.hud = Some(hud_cfg);
                let saved = storage::save_named_macro(&nm, &doc);
                doc.name = saved.clone();
                storage::save_last_macro(&doc);
                saved
            };
            let mut s = st.borrow_mut();
            s.refresh_saved_macros();
            if let Some(u) = uw.upgrade() {
                u.set_macro_save_name("".into());
                show_toast(&u, &mut s, format!("Saved preset \"{saved}\""));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_load_macro(move |idx| {
            let mut s = st.borrow_mut();
            if idx < 0 {
                e.stop_all();
                let blank = types::MacroDoc::default();
                *e.macro_doc.lock().unwrap() = blank;
                s.selected_step = None;
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, "Switched to Default slot");
                    sync_all(&u, &e, &s, true);
                }
                return;
            }
            if let Some((name, ..)) = s.saved_macros.get(idx as usize).cloned() {
                if let Some(loaded) = storage::load_named_macro(&name) {
                    if loaded.hotkeys.is_some() || loaded.hud.is_some() {
                        let mut c = e.config.lock().unwrap();
                        if let Some(mh) = loaded.hotkeys {
                            c.hotkeys.macro_record = mh.record;
                            c.hotkeys.macro_play = mh.play;
                        }
                        if let Some(h) = loaded.hud {
                            c.hud = h;
                        }
                        storage::save_config(&c);
                    }
                    *e.macro_doc.lock().unwrap() = loaded.clone();
                    storage::save_last_macro(&loaded);
                    s.selected_step = None;
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut s, format!("Loaded \"{name}\""));
                        sync_all(&u, &e, &s, true);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_delete_saved_macro(move |idx| {
            let mut s = st.borrow_mut();
            let Some((name, ..)) = s.saved_macros.get(idx as usize).cloned() else {
                return;
            };
            let now = Instant::now();
            let confirmed = matches!(s.delete_preset_confirm, Some((i, until)) if i == idx as usize && now < until);
            if !confirmed {
                s.delete_preset_confirm = Some((idx as usize, now + Duration::from_secs(3)));
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, format!("Click × again to delete \"{name}\""));
                }
                return;
            }
            s.delete_preset_confirm = None;
            storage::delete_named_macro(&name);
            s.refresh_saved_macros();
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, format!("Deleted \"{name}\""));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_update_notify(move || {
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.update_notifications = !c.safety.update_notifications;
                storage::save_config(&c);
                c.safety.update_notifications
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    if enabled {
                        "Update notifications enabled"
                    } else {
                        "Update notifications off (100% offline)"
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_whats_new_after_update(move || {
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.show_whats_new_after_update = !c.safety.show_whats_new_after_update;
                storage::save_config(&c);
                c.safety.show_whats_new_after_update
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    if enabled {
                        "What's New will show after updates"
                    } else {
                        "Post-update popup turned off"
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_windows_app(move || {
            let target = {
                let mut c = e.config.lock().unwrap();
                c.safety.windows_app_registered = !c.safety.windows_app_registered;
                storage::save_config(&c);
                c.safety.windows_app_registered
            };
            let msg = if target {
                match std::env::current_exe()
                    .ok()
                    .map(|p| win_app::register_windows_app(&p))
                {
                    Some(Ok(())) => "Registered in Windows Search & Start Menu".to_string(),
                    Some(Err(err)) => err,
                    None => "Could not locate Relay.exe".to_string(),
                }
            } else {
                let _ = win_app::unregister_windows_app();
                "Removed from Windows Search & Start Menu".to_string()
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(&u, &mut s, msg);
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_set_changelog_detail_mode(move |mode| {
            if let Some(u) = uw.upgrade() {
                u.set_changelog_detail_mode(mode.clamp(0, 1));
                sync_update_ui(&u, &st.borrow());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_open_whats_new(move || {
            if let Some(u) = uw.upgrade() {
                sync_update_ui(&u, &st.borrow());
                u.set_whats_new_open(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_close_whats_new(move || {
            if let Some(u) = uw.upgrade() {
                u.set_whats_new_open(false);
            }
        });
    }
    {
        ui.on_open_github_repo(move || {
            win_app::open_url("https://github.com/SanderNL10/Relay");
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_update_action(move || {
            let Some(u) = uw.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();
            if s.update_busy {
                return;
            }
            if let Some(info) = s.update_available.clone() {
                let now = Instant::now();
                let armed = matches!(s.update_confirm_until, Some(until) if now < until);
                if !armed {
                    s.update_confirm_until = Some(now + Duration::from_secs(6));
                    show_toast(
                        &u,
                        &mut s,
                        format!("Click again to download {} & restart", info.tag),
                    );
                    sync_update_ui(&u, &s);
                    return;
                }
                s.update_confirm_until = None;
                s.update_busy = true;
                s.update_status = format!("Downloading {}...", info.tag);
                u.set_update_progress(0.0);
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(64 * 1024)
                    .spawn(move || {
                        let tx_p = tx.clone();
                        let res = updater::download_and_stage_update(&info, move |dl, tot| {
                            let pct = if tot > 0 {
                                (dl as f32 / tot as f32).clamp(0.0, 1.0)
                            } else {
                                0.5
                            };
                            let _ = tx_p.send(UpdateEvent::Progress {
                                pct,
                                downloaded_bytes: dl,
                                total_bytes: tot,
                            });
                        });
                        let _ = tx.send(UpdateEvent::DownloadDone(res));
                    });
            } else {
                s.update_busy = true;
                s.update_status = "Checking for updates...".to_string();
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(64 * 1024)
                    .spawn(move || {
                        let res = updater::check_latest_release();
                        let _ = tx.send(UpdateEvent::CheckDone {
                            manual: true,
                            result: res,
                        });
                    });
            }
        });
    }

    // Periodic timer (25ms): tray events, live stats, pulse animation, coordinate pick, key capture, toast
    let timer = Rc::new(Timer::default());
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        let tw = Rc::downgrade(&timer);
        timer.start(TimerMode::Repeated, Duration::from_millis(25), move || {
            let Some(u) = uw.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();

            // 0. Process system tray events
            while let Ok(ev) = tr.rx.try_recv() {
                match ev {
                    TrayEvent::Open => {
                        if u.global::<Fx>().get_on() {
                            u.set_win_reveal(0.0);
                            let uw2 = uw.clone();
                            Timer::single_shot(Duration::from_millis(20), move || {
                                if let Some(u2) = uw2.upgrade() {
                                    u2.set_win_reveal(1.0);
                                }
                            });
                        } else {
                            u.set_win_reveal(1.0);
                        }
                        let _ = u.show();
                        let hud_on = e.config.lock().unwrap().safety.hud_enabled;
                        if hud_on {
                            ensure_hud(uw.clone(), e.clone(), &mut s, true);
                        }
                    }
                    TrayEvent::ToggleClicker => e.toggle_clicker(),
                    TrayEvent::ToggleHud => {
                        let show = {
                            let mut c = e.config.lock().unwrap();
                            c.safety.hud_enabled = !c.safety.hud_enabled;
                            storage::save_config(&c);
                            c.safety.hud_enabled
                        };
                        ensure_hud(uw.clone(), e.clone(), &mut s, show);
                        sync_all(&u, &e, &s, false);
                    }
                    TrayEvent::Exit => {
                        if let Some(h) = s.hud.as_ref() {
                            let _ = h.hide();
                        }
                        tr.shutdown();
                        let _ = slint::quit_event_loop();
                        return;
                    }
                }
            }

            // 1. Toast & confirm timer expiration
            let now_t = Instant::now();
            if let Some(until) = s.toast_until {
                if now_t >= until {
                    s.toast_until = None;
                    u.set_toast_text("".into());
                }
            }
            if let Some(until) = s.clear_confirm_until {
                if now_t >= until {
                    s.clear_confirm_until = None;
                    u.set_clear_macro_armed(false);
                }
            }
            if let Some((_, until)) = s.delete_preset_confirm {
                if now_t >= until {
                    s.delete_preset_confirm = None;
                }
            }
            if let Some(until) = s.update_confirm_until {
                if now_t >= until {
                    s.update_confirm_until = None;
                    sync_update_ui(&u, &s);
                }
            }
            if let Some(until) = s.test_pad_flash_until {
                if now_t >= until {
                    s.test_pad_flash_until = None;
                    u.set_test_pad_flash(false);
                }
            }

            // 1b. Updater background events
            while let Ok(ev) = s.update_rx.try_recv() {
                match ev {
                    UpdateEvent::CheckDone { manual, result } => {
                        s.update_busy = false;
                        match result {
                            Ok(Some(info)) => {
                                s.update_status = format!("{} is out", info.tag);
                                let tag = info.tag.clone();
                                s.update_available = Some(info);
                                if manual {
                                    show_toast(&u, &mut s, format!("Update available: {tag}"));
                                }
                            }
                            Ok(None) => {
                                s.update_available = None;
                                s.update_status =
                                    format!("Up to date (v{})", updater::CURRENT_VERSION);
                                if manual {
                                    show_toast(&u, &mut s, "You're on the latest version");
                                }
                            }
                            Err(err) => {
                                if manual {
                                    s.update_status = err.clone();
                                    show_toast(&u, &mut s, err);
                                }
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                    UpdateEvent::Progress {
                        pct,
                        downloaded_bytes,
                        total_bytes,
                    } => {
                        u.set_update_progress(pct);
                        let dl_mb = downloaded_bytes as f64 / (1024.0 * 1024.0);
                        s.update_status = if total_bytes > 0 {
                            let tot_mb = total_bytes as f64 / (1024.0 * 1024.0);
                            format!(
                                "Downloading... {:.1} / {:.1} MB ({:.0}%)",
                                dl_mb,
                                tot_mb,
                                (pct * 100.0).round()
                            )
                        } else {
                            format!("Downloading... {:.1} MB", dl_mb)
                        };
                        u.set_update_status_text(s.update_status.as_str().into());
                    }
                    UpdateEvent::DownloadDone(res) => {
                        s.update_busy = false;
                        u.set_update_progress(0.0);
                        match res {
                            Ok(staged) => {
                                match updater::apply_staged_update_and_relaunch(&staged) {
                                    Ok(()) => {
                                        if let Some(h) = s.hud.as_ref() {
                                            let _ = h.hide();
                                        }
                                        tr.shutdown();
                                        let _ = slint::quit_event_loop();
                                        return;
                                    }
                                    Err(err) => {
                                        s.update_status = err.clone();
                                        show_toast(&u, &mut s, err);
                                    }
                                }
                            }
                            Err(err) => {
                                s.update_status = err.clone();
                                show_toast(&u, &mut s, err);
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                }
            }

            // 2. Coordinate picking: stays active for repeated picks until Enter, Esc or right-click
            // (in MultiClick, right-clicking an existing spot deletes that spot instead of closing).
            if s.pick_mode != PickMode::None {
                let rdown = is_vk_down(0x02);
                let mut finish = is_vk_down(0x1B) || is_vk_down(0x0D);
                if s.pick_mode == PickMode::MultiClick {
                    if !s.pick_r_armed {
                        if !rdown {
                            s.pick_r_armed = true;
                        }
                    } else if rdown {
                        s.pick_r_armed = false;
                        let (px, py) = get_cursor_pos();
                        let removed = {
                            let mut c = e.config.lock().unwrap();
                            if let Some(idx) = find_spot_near(&c.clicker.multi_points, px, py, 28) {
                                c.clicker.multi_points.remove(idx);
                                storage::save_config(&c);
                                true
                            } else {
                                false
                            }
                        };
                        if removed {
                            sfx::play(sfx::Sound::Stop);
                            refresh_pick_overlay(&e, &s);
                        } else {
                            finish = true;
                        }
                    }
                } else if rdown {
                    finish = true;
                }
                if finish {
                    let (mode, placed) = (s.pick_mode, s.pick_placed);
                    end_pick(&u, &mut s);
                    if placed > 0 {
                        sfx::play(sfx::Sound::Success);
                    }
                    let msg = match (mode, placed) {
                        (_, 0) => "Spot select closed".to_string(),
                        (PickMode::FixedClick, _) => "Spot saved".to_string(),
                        (_, n) => format!("Added {n} {}", if n == 1 { "spot" } else { "spots" }),
                    };
                    show_toast(&u, &mut s, msg);
                    sync_all(&u, &e, &s, true);
                } else {
                    let down = is_vk_down(0x01);
                    if !s.pick_armed {
                        if !down {
                            s.pick_armed = true;
                        }
                    } else if down {
                        let (px, py) = get_cursor_pos();
                        s.pick_armed = false;
                        // The overlay is our own window; without it, ignore clicks on Relay itself.
                        if s.pick_overlay.is_some() || !is_point_in_own_window(px, py) {
                            s.pick_placed += 1;
                            sfx::play(sfx::Sound::Tap);
                            match s.pick_mode {
                                PickMode::FixedClick => {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 1;
                                    c.clicker.fixed_x = px;
                                    c.clicker.fixed_y = py;
                                    storage::save_config(&c);
                                }
                                PickMode::MultiClick => {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 2;
                                    c.clicker.multi_points.push((px, py));
                                    storage::save_config(&c);
                                }
                                PickMode::MacroClick => {
                                    let mut d = e.macro_doc.lock().unwrap();
                                    d.steps.push(MacroStep {
                                        step_type: 1,
                                        enabled: true,
                                        button: 0,
                                        x: px,
                                        y: py,
                                        delay_after_ms: -1,
                                        repeat_count: 1,
                                        ..Default::default()
                                    });
                                    storage::save_last_macro(&d);
                                    s.selected_step = Some(d.steps.len() - 1);
                                }
                                PickMode::EditStepClick => {
                                    if let Some(idx) = s.selected_step {
                                        let mut d = e.macro_doc.lock().unwrap();
                                        if let Some(step) = d.steps.get_mut(idx) {
                                            step.x = px;
                                            step.y = py;
                                        }
                                        storage::save_last_macro(&d);
                                    }
                                    // Moving one step is a single pick.
                                    end_pick(&u, &mut s);
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!("Updated step click ({px}, {py})"),
                                    );
                                    sync_all(&u, &e, &s, true);
                                }
                                PickMode::None => {}
                            }
                            refresh_pick_overlay(&e, &s);
                        }
                    }
                }
            }

            // 3. Key capture / hotkey rebind polling
            if s.is_capturing_any_key() {
                let mods = current_modifiers();
                for vk in 1..255u32 {
                    if matches!(vk, 0x01 | 0x02 | 0x04 | 0x10..=0x12 | 0xA0..=0xA5) {
                        continue;
                    }
                    let down = is_vk_down(vk as i32);
                    let was = s.prev_keys[vk as usize];
                    s.prev_keys[vk as usize] = down;
                    if down && !was {
                        if let Some(slot) = s.rebinding_slot {
                            s.rebinding_slot = None;
                            e.suppress_hotkeys.store(false, Ordering::Relaxed);
                            if vk == 0x1B && mods == 0 {
                                show_toast(&u, &mut s, "Hotkey rebind cancelled");
                            } else {
                                let bind = HotkeyBind {
                                    vk,
                                    modifiers: mods,
                                };
                                let dup = {
                                    let c = e.config.lock().unwrap();
                                    let slots = [
                                        c.hotkeys.clicker_toggle,
                                        c.hotkeys.macro_record,
                                        c.hotkeys.macro_play,
                                        c.hotkeys.emergency_stop,
                                    ];
                                    slot < 4
                                        && slots.iter().enumerate().any(|(i, b)| {
                                            i as u8 != slot
                                                && b.vk == bind.vk
                                                && b.modifiers == bind.modifiers
                                        })
                                };
                                if dup {
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!(
                                            "{} is already bound to another action",
                                            format_hotkey(vk, mods)
                                        ),
                                    );
                                } else {
                                    {
                                        let mut c = e.config.lock().unwrap();
                                        match slot {
                                            0 => c.hotkeys.clicker_toggle = bind,
                                            1 => c.hotkeys.macro_record = bind,
                                            2 => c.hotkeys.macro_play = bind,
                                            _ => c.hotkeys.emergency_stop = bind,
                                        }
                                        storage::save_config(&c);
                                    }
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!("Hotkey set to {}", format_hotkey(vk, mods)),
                                    );
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.rebind_step_key {
                            s.rebind_step_key = false;
                            e.suppress_hotkeys.store(false, Ordering::Relaxed);
                            if vk != 0x1B {
                                if let Some(idx) = s.selected_step {
                                    let mut d = e.macro_doc.lock().unwrap();
                                    if let Some(step) = d.steps.get_mut(idx) {
                                        step.vk_code = vk;
                                        step.modifiers = mods;
                                    }
                                    storage::save_last_macro(&d);
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.capture_keys {
                            if vk == 0x1B && mods == 0 {
                                s.capture_keys = false;
                                e.suppress_hotkeys.store(false, Ordering::Relaxed);
                                sync_all(&u, &e, &s, false);
                                break;
                            }
                            let idx = {
                                let mut d = e.macro_doc.lock().unwrap();
                                d.steps.push(MacroStep {
                                    step_type: 2,
                                    enabled: true,
                                    vk_code: vk,
                                    modifiers: mods,
                                    delay_after_ms: -1,
                                    repeat_count: 1,
                                    ..Default::default()
                                });
                                storage::save_last_macro(&d);
                                d.steps.len() - 1
                            };
                            s.selected_step = Some(idx);
                            sync_all(&u, &e, &s, true);
                            break;
                        }
                    }
                }
            }

            // 4. Live stats & engine dirty updates
            let active = e.state.load(Ordering::Relaxed) != STATE_IDLE;
            let bench_running = e.bench.lock().map(|b| b.running).unwrap_or(false);
            let dirty = e.dirty_ui.swap(false, Ordering::Relaxed);
            if dirty {
                sync_all(&u, &e, &s, false);
            } else if active || bench_running {
                sync_live(&u, &e, &s);
            }

            // Idle in the tray: wake 10x/s instead of 40x/s (tray clicks still feel instant).
            let want = if active || bench_running || u.window().is_visible() {
                25
            } else {
                100
            };
            if let Some(t) = tw.upgrade() {
                if t.interval() != Duration::from_millis(want) {
                    t.set_interval(Duration::from_millis(want));
                }
            }
        });
    }

    // Apply rounded corners once the winit event loop has mapped the window
    let round_timer = Timer::default();
    round_timer.start(TimerMode::SingleShot, Duration::from_millis(60), || {
        apply_rounded_corners_to_own_windows();
    });

    // Trim unused startup working-set pages after initial paint settles
    let trim_timer = Timer::default();
    trim_timer.start(TimerMode::SingleShot, Duration::from_millis(1200), || {
        trim_working_set();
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
    sfx::warm();
    let _ = ui.run();
    if let Some(h) = state.borrow().hud.as_ref() {
        let _ = h.hide();
    }
    tray.shutdown();
    eng.shutdown();
}

