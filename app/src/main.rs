#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod overlay;
mod sfx;
mod storage;
mod tray;
mod types;
mod updater;
mod win32_input;
mod win_app;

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
enum PickMode {
    None,
    FixedClick,
    MultiClick,
    MacroClick,
    EditStepClick,
}

struct UiState {
    selected_step: Option<usize>,
    capture_keys: bool,
    rebind_step_key: bool,
    rebinding_slot: Option<u8>,
    pick_mode: PickMode,
    pick_armed: bool,
    pick_placed: usize,
    last_live_state: std::cell::Cell<u8>,
    prev_keys: [bool; 256],
    windows: Vec<WindowInfo>,
    win_idx: usize,
    saved_macros: Vec<(String, usize, Option<String>)>,
    toast_until: Option<Instant>,
    clear_confirm_until: Option<Instant>,
    delete_preset_confirm: Option<(usize, Instant)>,
    pick_minimized: bool,
    pick_overlay: Option<overlay::PickOverlay>,
    hud: Option<FloatingBarWindow>,
    test_pad_clicks: u32,
    test_pad_times: std::collections::VecDeque<Instant>,
    test_pad_last_click: Option<Instant>,
    test_pad_flash_until: Option<Instant>,
    update_available: Option<ReleaseInfo>,
    update_busy: bool,
    update_confirm_until: Option<Instant>,
    update_status: String,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
}

/// (name, step count, its own play key if it has one)
fn load_saved_macro_summaries() -> Vec<(String, usize, Option<String>)> {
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

fn show_toast(ui: &MainWindow, st: &mut UiState, msg: impl Into<String>) {
    ui.set_toast_text(SharedString::from(msg.into()));
    st.toast_until = Some(Instant::now() + Duration::from_millis(2600));
}

fn sync_all(ui: &MainWindow, eng: &Engine, st: &UiState, update_text_fields: bool) {
    let cfg = eng.config.lock().unwrap().clone();
    let doc = eng.macro_doc.lock().unwrap().clone();
    let live = eng.live_stats();

    ui.set_hud_enabled(cfg.safety.hud_enabled);
    ui.set_app_version(format!("v{}", updater::CURRENT_VERSION).into());
    ui.set_update_notify_enabled(cfg.safety.update_notifications);
    ui.set_whats_new_after_update(cfg.safety.show_whats_new_after_update);
    ui.set_windows_app_registered(cfg.safety.windows_app_registered);
    sync_update_ui(ui, st);

    // PC Speed Check
    let bench = *eng.bench.lock().unwrap();
    ui.set_bench_running(bench.running);
    if bench.running {
        let rem = bench.live_remaining_sec();
        ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
        ui.set_bench_status_text(format!("Checking your PC speed ({:.1}s left)", rem).into());
        ui.set_bench_rec_cps(0);
    } else if bench.done {
        ui.set_bench_btn_label("Speed test".into());
        ui.set_bench_status_text(format!("Safe max {:.0} clicks/s", bench.recommended_cps).into());
        ui.set_bench_rec_cps(bench.recommended_cps as i32);
    } else {
        ui.set_bench_btn_label("Speed test".into());
        ui.set_bench_status_text("Find your PC's max speed".into());
        ui.set_bench_rec_cps(0);
    }

    // Clicker
    let cl = &cfg.clicker;
    let eff = cl.effective_cps();
    ui.set_hero_cps(format!("{:.1}", eff).into());
    ui.set_hero_sub(
        format!(
            "every {:.0} ms · {}",
            1000.0 / eff,
            if cl.humanize {
                "Natural pace"
            } else {
                "Steady"
            }
        )
        .into(),
    );

    if update_text_fields {
        ui.set_cps_text(format!("{:.1}", cl.cps).into());
        ui.set_interval_ms_text(format!("{:.0}", 1000.0 / cl.cps.max(0.1)).into());
        ui.set_speed_cap_text(
            if cl.speed_cap_cps > 0.0 {
                format!("{:.0}", cl.speed_cap_cps)
            } else {
                String::new()
            }
            .into(),
        );
        ui.set_click_rep_count(cl.repeat_count.to_string().into());
        ui.set_click_rep_sec(cl.repeat_seconds.to_string().into());
        ui.set_fixed_x_text(cl.fixed_x.to_string().into());
        ui.set_fixed_y_text(cl.fixed_y.to_string().into());
        ui.set_burst_count_text(cl.burst_count.to_string().into());
        ui.set_start_delay_text(cl.start_delay_sec.to_string().into());
    }
    let preset = [1, 10, 20, 50, 100]
        .into_iter()
        .find(|&p| (cl.cps - p as f64).abs() < 0.05)
        .unwrap_or(0);
    ui.set_cps_preset(preset);
    ui.set_click_btn(cl.button.min(2) as i32);
    ui.set_click_act(if cl.action == 3 {
        2
    } else {
        cl.action.min(1) as i32
    });
    ui.set_click_rep_mode(cl.repeat_mode.min(2) as i32);
    ui.set_click_target_mode(cl.target_mode.min(2) as i32);
    ui.set_click_trig_mode(cl.trigger_mode.min(2) as i32);
    ui.set_click_humanize(cl.humanize);

    let pts: Vec<MultiPointItem> = cl
        .multi_points
        .iter()
        .enumerate()
        .take(3)
        .map(|(i, (x, y))| MultiPointItem {
            label: format!("#{} {x},{y}", i + 1).into(),
        })
        .collect();
    ui.set_multi_points(ModelRc::new(VecModel::from(pts)));
    let mp_len = cl.multi_points.len();
    ui.set_multi_points_label(
        format!("{mp_len} {}", if mp_len == 1 { "spot" } else { "spots" }).into(),
    );

    let tgt_name = match cl.target_mode {
        2 => format!("{} spots", cl.multi_points.len()),
        1 => format!("One spot ({}, {})", cl.fixed_x, cl.fixed_y),
        _ => "At mouse".to_string(),
    };
    ui.set_clicker_footer_sub(
        format!(
            "{} click · {:.1}/s · {}",
            ["Left", "Right", "Middle"][cl.button.min(2) as usize],
            eff,
            tgt_name
        )
        .into(),
    );

    // Macro
    let pb = &doc.playback;
    let (cycle_ms, segs) = compute_macro_cycle_ms(&doc);
    let dur_str = if cycle_ms >= 1000 {
        format!("{:.1}s", cycle_ms as f64 / 1000.0)
    } else {
        format!("{cycle_ms} ms")
    };
    ui.set_macro_badge(
        if doc.steps.is_empty() {
            String::new()
        } else {
            doc.steps.len().to_string()
        }
        .into(),
    );
    ui.set_macro_header_meta(
        format!(
            "{} {}, {}",
            doc.steps.len(),
            if doc.steps.len() == 1 {
                "step"
            } else {
                "steps"
            },
            dur_str,
        )
        .into(),
    );
    if update_text_fields {
        ui.set_macro_step_gap(pb.default_step_delay_ms.to_string().into());
        ui.set_macro_key_hold(pb.default_key_hold_ms.to_string().into());
        ui.set_macro_loop_gap(pb.loop_delay_ms.to_string().into());
        ui.set_macro_floor(pb.min_safety_delay_ms.to_string().into());
        ui.set_macro_loop_count(pb.loop_count.to_string().into());
        ui.set_macro_dur_sec(pb.duration_sec.to_string().into());
        ui.set_macro_speed(format!("{:.1}", pb.speed_multiplier).into());
    }
    ui.set_macro_gap_preset(pb.default_step_delay_ms as i32);
    ui.set_macro_rep_mode(pb.repeat_mode.min(2) as i32);
    ui.set_macro_humanize(pb.humanize);
    ui.set_macro_freeze_warn(
        pb.min_safety_delay_ms == 0 && pb.loop_delay_ms == 0 && pb.default_step_delay_ms == 0,
    );
    ui.set_capture_keys_active(st.capture_keys);

    let tl: Vec<TimelineSegItem> = segs
        .into_iter()
        .map(|(k, ms)| TimelineSegItem {
            kind: k as i32,
            weight: ms.max(1.0),
        })
        .collect();
    ui.set_timeline_segs(ModelRc::new(VecModel::from(tl)));

    let rows: Vec<StepRow> = doc
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let desc = match s.step_type {
                0 => format!("Wait {} ms", s.delay_ms),
                1 if !s.name.is_empty() => format!("Click \"{}\"", s.name),
                1 => format!(
                    "{} at ({}, {})",
                    ["Click", "Right-click", "Middle-click"][s.button.min(2) as usize],
                    s.x,
                    s.y
                ),
                2 => format!("Press {}", format_hotkey(s.vk_code, s.modifiers)),
                3 => format!("Type \"{}\"", s.text),
                4 => format!("Scroll {}", s.scroll_delta),
                _ => "Step".into(),
            };
            let meta = if s.step_type == 0 {
                String::new()
            } else {
                let mut m = Vec::new();
                if s.repeat_count > 1 {
                    m.push(format!("{} times", s.repeat_count));
                }
                let eff_hold = if s.hold_ms > 0 {
                    s.hold_ms
                } else {
                    pb.default_key_hold_ms
                };
                let eff_after = if s.delay_after_ms >= 0 {
                    s.delay_after_ms as u32
                } else {
                    pb.default_step_delay_ms
                };
                let _ = (eff_hold, eff_after); // shown in the step inspector, not in the row
                m.join(" ")
            };
            StepRow {
                enabled: s.enabled,
                step_kind: s.step_type as i32,
                index_label: format!("{}", i + 1).into(),
                desc: desc.into(),
                meta: meta.into(),
                selected: st.selected_step == Some(i),
                playing: live.state == STATE_PLAYING && live.current_macro_step == i as i32,
            }
        })
        .collect();
    ui.set_macro_steps(ModelRc::new(VecModel::from(rows)));

    if let Some(idx) = st.selected_step.filter(|&i| i < doc.steps.len()) {
        let s = &doc.steps[idx];
        ui.set_inspector_open(true);
        ui.set_insp_title(format!("Step #{}", idx + 1).into());
        ui.set_insp_type(s.step_type as i32);
        ui.set_insp_key_label(format_hotkey(s.vk_code, s.modifiers).into());
        ui.set_insp_key_listening(st.rebind_step_key);
        ui.set_insp_btn_label(["Left", "Right", "Mid"][s.button.min(2) as usize].into());
        ui.set_insp_hold_placeholder(pb.default_key_hold_ms.to_string().into());
        ui.set_insp_after_placeholder(pb.default_step_delay_ms.to_string().into());
        if update_text_fields {
            ui.set_insp_delay_text(s.delay_ms.to_string().into());
            ui.set_insp_x_text(s.x.to_string().into());
            ui.set_insp_name_text(s.name.clone().into());
            ui.set_insp_y_text(s.y.to_string().into());
            ui.set_insp_text_val(s.text.clone().into());
            ui.set_insp_hold_text(
                if s.hold_ms > 0 {
                    s.hold_ms.to_string()
                } else {
                    String::new()
                }
                .into(),
            );
            ui.set_insp_after_text(
                if s.delay_after_ms >= 0 {
                    s.delay_after_ms.to_string()
                } else {
                    String::new()
                }
                .into(),
            );
            ui.set_insp_repeat_text(s.repeat_count.max(1).to_string().into());
        }
    } else {
        ui.set_inspector_open(false);
    }

    ui.set_macro_footer_top(
        format!(
            "{} {} · {}",
            doc.steps.len(),
            if doc.steps.len() == 1 {
                "step"
            } else {
                "steps"
            },
            dur_str
        )
        .into(),
    );
    ui.set_macro_footer_sub(
        format!(
            "Gap {} ms · Hold {} ms · Loop {} ms",
            pb.default_step_delay_ms, pb.default_key_hold_ms, pb.loop_delay_ms
        )
        .into(),
    );

    // Settings
    ui.set_app_version(concat!("v", env!("CARGO_PKG_VERSION")).into());
    ui.set_hk_clicker(
        format_hotkey(
            cfg.hotkeys.clicker_toggle.vk,
            cfg.hotkeys.clicker_toggle.modifiers,
        )
        .into(),
    );
    ui.set_hk_record(
        format_hotkey(
            cfg.hotkeys.macro_record.vk,
            cfg.hotkeys.macro_record.modifiers,
        )
        .into(),
    );
    ui.set_hk_play(
        format_hotkey(cfg.hotkeys.macro_play.vk, cfg.hotkeys.macro_play.modifiers).into(),
    );
    ui.set_hk_stop(
        format_hotkey(
            cfg.hotkeys.emergency_stop.vk,
            cfg.hotkeys.emergency_stop.modifiers,
        )
        .into(),
    );
    ui.set_rebinding_slot(st.rebinding_slot.map(|v| v as i32).unwrap_or(-1));
    ui.set_minimize_to_tray(cfg.safety.minimize_to_tray);
    ui.set_corner_failsafe(cfg.safety.corner_flick_failsafe);
    ui.global::<Fx>().set_on(cfg.safety.effects);
    ui.set_sounds_on(cfg.safety.sounds);
    sfx::set_enabled(cfg.safety.sounds);
    ui.set_target_window_set(cfg.safety.target_hwnd != 0);
    ui.set_target_window_title(if cfg.safety.target_title.is_empty() {
        "Any window (wherever I click)".into()
    } else {
        cfg.safety.target_title.clone().into()
    });
    ui.set_bg_mode(cfg.safety.background_window_mode);
    let saved: Vec<SavedMacroItem> = st
        .saved_macros
        .iter()
        .map(|(n, step_count, key)| SavedMacroItem {
            name: n.clone().into(),
            meta: format!(
                "{step_count} {}, plays with {}",
                if *step_count == 1 { "step" } else { "steps" },
                key.as_deref().unwrap_or("the Play key")
            )
            .into(),
            active: doc.name == *n,
        })
        .collect();
    let preset_lbl = if st.saved_macros.iter().any(|(n, ..)| n == &doc.name) {
        doc.name.clone()
    } else {
        "Default (empty slot)".to_string()
    };
    ui.set_active_preset_label(preset_lbl.into());
    ui.set_saved_macros(ModelRc::new(VecModel::from(saved)));
    ui.set_hud_show_status(cfg.hud.show_status);
    ui.set_hud_show_clicks(cfg.hud.show_clicks);
    ui.set_hud_show_cps(cfg.hud.show_cps);
    ui.set_hud_show_clicker_btn(cfg.hud.show_clicker_btn);
    ui.set_hud_show_play_btn(cfg.hud.show_play_btn);
    ui.set_hud_show_rec_btn(cfg.hud.show_rec_btn);
    ui.set_hud_show_open_btn(cfg.hud.show_open_btn);

    if let Some(hud) = st.hud.as_ref() {
        apply_hud_layout(hud, &cfg.hud);
        hud.set_hk_clicker(
            format_hotkey(
                cfg.hotkeys.clicker_toggle.vk,
                cfg.hotkeys.clicker_toggle.modifiers,
            )
            .into(),
        );
        hud.set_hk_play(
            format_hotkey(cfg.hotkeys.macro_play.vk, cfg.hotkeys.macro_play.modifiers).into(),
        );
        hud.set_hk_record(
            format_hotkey(
                cfg.hotkeys.macro_record.vk,
                cfg.hotkeys.macro_record.modifiers,
            )
            .into(),
        );
    }

    sync_live(ui, eng, st);
}

fn sync_update_ui(ui: &MainWindow, st: &UiState) {
    let has_upd = st.update_available.is_some();
    let armed = st.update_confirm_until.is_some();
    ui.set_update_available(has_upd);
    ui.set_update_latest_tag(
        st.update_available
            .as_ref()
            .map(|r| r.tag.as_str())
            .unwrap_or("")
            .into(),
    );
    ui.set_update_busy(st.update_busy);
    ui.set_update_confirm_armed(armed);
    ui.set_update_status_text(st.update_status.as_str().into());
    let btn_label = if st.update_busy {
        if has_upd {
            "Downloading...".to_string()
        } else {
            "Checking...".to_string()
        }
    } else if armed {
        "Confirm update?".to_string()
    } else if let Some(info) = st.update_available.as_ref() {
        format!("Click to update ({})", info.tag)
    } else {
        "Check for updates".to_string()
    };
    ui.set_update_btn_label(btn_label.into());

    let notes = st
        .update_available
        .as_ref()
        .map(|r| r.changelog.clone())
        .unwrap_or_else(updater::current_version_changelog);
    let heading = if has_upd {
        format!("What's new in {} (before updating)", notes.version)
    } else {
        format!("What's new in {}", notes.version)
    };
    ui.set_changelog_heading(heading.into());
    ui.set_whats_new_version(notes.version.into());
    let list = if ui.get_changelog_detail_mode() == 1 {
        notes.advanced
    } else {
        notes.simple
    };
    let items: Vec<ChangelogItem> = list
        .into_iter()
        .map(|e| ChangelogItem {
            label: e.label.into(),
            detail: e.detail.into(),
        })
        .collect();
    ui.set_changelog_items(ModelRc::new(VecModel::from(items)));
}

/// Overlay banner line and the spots to mark for a pick mode.
fn pick_overlay_content(e: &Engine, mode: PickMode, placed: usize) -> (String, Vec<(i32, i32)>) {
    let c = e.config.lock().unwrap();
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match mode {
        PickMode::FixedClick if c.clicker.target_mode == 1 => (
            "Spot set. Click to move it, Enter to finish".into(),
            vec![(c.clicker.fixed_x, c.clicker.fixed_y)],
        ),
        PickMode::FixedClick => ("Click where Relay should click".into(), vec![]),
        PickMode::MultiClick => {
            let n = c.clicker.multi_points.len();
            let line = if n == 0 {
                "Click to place spots".into()
            } else {
                format!("{}. Enter to finish", plural(n, "spot"))
            };
            (line, c.clicker.multi_points.clone())
        }
        PickMode::MacroClick if placed > 0 => (
            format!("{} added. Enter to finish", plural(placed, "click")),
            vec![],
        ),
        PickMode::MacroClick => ("Click to add click steps".into(), vec![]),
        _ => ("Click the new spot. Esc to cancel".into(), vec![]),
    }
}

fn start_pick(u: &MainWindow, e: &Engine, s: &mut UiState, mode: PickMode) {
    s.pick_mode = mode;
    s.pick_armed = false;
    s.pick_placed = 0;
    s.pick_minimized = true;
    u.window().set_minimized(true);
    if s.pick_overlay.is_none() {
        s.pick_overlay = overlay::PickOverlay::show();
    }
    refresh_pick_overlay(e, s);
}

fn refresh_pick_overlay(e: &Engine, s: &UiState) {
    if let Some(o) = &s.pick_overlay {
        let (title, spots) = pick_overlay_content(e, s.pick_mode, s.pick_placed);
        o.update(&title, &spots);
    }
}

fn end_pick(u: &MainWindow, s: &mut UiState) {
    s.pick_mode = PickMode::None;
    s.pick_armed = false;
    s.pick_overlay = None;
    if s.pick_minimized {
        s.pick_minimized = false;
        u.window().set_minimized(false);
        let _ = u.show();
    }
}

fn sync_live(ui: &MainWindow, eng: &Engine, st: &UiState) {
    let live = eng.live_stats();
    let prev = st.last_live_state.replace(live.state);
    if prev != live.state {
        match (prev, live.state) {
            (_, STATE_IDLE) => sfx::play(sfx::Sound::Stop),
            (STATE_IDLE, _) => sfx::play(sfx::Sound::Start),
            _ => {}
        }
    }

    if let Ok(bench) = eng.bench.lock() {
        if bench.running {
            let rem = bench.live_remaining_sec();
            ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
            ui.set_bench_status_text(format!("Checking your PC speed ({:.1}s left)", rem).into());
        }
    }

    let click_active = matches!(live.state, STATE_COUNTDOWN | STATE_CLICKING | STATE_BURST);
    ui.set_clicker_running(click_active);
    ui.set_clicker_cta_label(if click_active { "Stop" } else { "Start" }.into());

    let top_stats = if live.state == STATE_COUNTDOWN {
        format!("Starting in {} s", live.countdown_sec)
    } else {
        format!("{} clicks, {:.1}/s", live.click_count, live.actual_cps)
    };
    ui.set_clicker_footer_top(top_stats.into());

    let rec = live.state == STATE_RECORDING;
    let play = live.state == STATE_PLAYING;
    ui.set_macro_recording(rec);
    ui.set_macro_playing(play);
    ui.set_macro_rec_label(if rec { "Stop" } else { "Record" }.into());
    ui.set_macro_play_label(if play { "Stop" } else { "Play" }.into());

    if let Some(hud) = st.hud.as_ref() {
        let hud_cfg = eng.config.lock().unwrap().hud;
        let kind = match live.state {
            STATE_CLICKING | STATE_PLAYING | STATE_BURST => 1,
            STATE_RECORDING => 2,
            STATE_COUNTDOWN => 3,
            _ => 0,
        };
        hud.set_status_kind(kind);
        let metrics = if live.state == STATE_COUNTDOWN {
            format!("Starting in {} s", live.countdown_sec)
        } else if live.state == STATE_RECORDING {
            let n = eng.macro_doc.lock().map(|d| d.steps.len()).unwrap_or(0);
            format!("Recording {n} {}", if n == 1 { "step" } else { "steps" })
        } else if live.state == STATE_PLAYING {
            let total = eng.macro_doc.lock().map(|d| d.steps.len()).unwrap_or(0);
            let cur = (live.current_macro_step + 1).max(1);
            format!("Playing {cur} of {total}")
        } else {
            match (hud_cfg.show_clicks, hud_cfg.show_cps) {
                (true, true) => format!("{} clicks, {:.1}/s", live.click_count, live.actual_cps),
                (true, false) => format!("{} clicks", live.click_count),
                (false, true) => format!("{:.1}/s", live.actual_cps),
                (false, false) => String::new(),
            }
        };
        hud.set_metrics_text(metrics.into());
        hud.set_is_running(click_active);
        hud.set_is_playing(play);
        hud.set_is_recording(rec);
    }
}

fn apply_hud_layout(hud: &FloatingBarWindow, cfg: &types::HudConfig) {
    let w = cfg.bar_width();
    hud.set_show_status(cfg.show_status);
    hud.set_show_metrics(cfg.show_clicks || cfg.show_cps);
    hud.set_show_clicker_btn(cfg.show_clicker_btn);
    hud.set_show_play_btn(cfg.show_play_btn);
    hud.set_show_rec_btn(cfg.show_rec_btn);
    hud.set_show_open_btn(cfg.show_open_btn);
    hud.set_bar_width(w);
    hud.window().set_size(LogicalSize::new(w, 44.0));
    apply_rounded_corners_to_own_windows();
}

fn ensure_hud(ui_weak: slint::Weak<MainWindow>, eng: Arc<Engine>, st: &mut UiState, show: bool) {
    if show {
        if st.hud.is_none() {
            if let Ok(hud) = FloatingBarWindow::new() {
                let e1 = eng.clone();
                hud.on_toggle_clicker(move || e1.toggle_clicker_with_min_delay(2));
                let e_play = eng.clone();
                hud.on_toggle_play(move || e_play.toggle_macro_play());
                let e2 = eng.clone();
                hud.on_toggle_record(move || e2.toggle_macro_record());
                let uw = ui_weak.clone();
                hud.on_open_main(move || {
                    if let Some(m) = uw.upgrade() {
                        m.window().set_minimized(false);
                        let _ = m.show();
                    }
                });
                let uw_close = ui_weak.clone();
                hud.on_close_hud(move || {
                    if let Some(m) = uw_close.upgrade() {
                        m.invoke_toggle_hud();
                    }
                });
                let hw = hud.as_weak();
                hud.on_drag_delta(move |dx, dy| {
                    if let Some(h) = hw.upgrade() {
                        let pos = h.window().position();
                        let sf = h.window().scale_factor();
                        h.window().set_position(PhysicalPosition::new(
                            pos.x + (dx * sf) as i32,
                            pos.y + (dy * sf) as i32,
                        ));
                    }
                });
                let hw_end = hud.as_weak();
                let e_pos = eng.clone();
                hud.on_drag_end(move || {
                    if let Some(h) = hw_end.upgrade() {
                        let pos = h.window().position();
                        let mut c = e_pos.config.lock().unwrap();
                        c.hud.pos_x = pos.x;
                        c.hud.pos_y = pos.y;
                        storage::save_config(&c);
                    }
                });
                let hud_cfg = eng.config.lock().unwrap().hud;
                apply_hud_layout(&hud, &hud_cfg);
                let init_x = if hud_cfg.pos_x >= 0 {
                    hud_cfg.pos_x
                } else {
                    320
                };
                let init_y = if hud_cfg.pos_y >= 0 {
                    hud_cfg.pos_y
                } else {
                    24
                };
                hud.window()
                    .set_position(PhysicalPosition::new(init_x, init_y));
                st.hud = Some(hud);
            }
        }
        if let Some(h) = st.hud.as_ref() {
            let hud_cfg = eng.config.lock().unwrap().hud;
            apply_hud_layout(h, &hud_cfg);
            let _ = h.show();
            apply_rounded_corners_to_own_windows();
        }
    } else if let Some(h) = st.hud.take() {
        let _ = h.hide();
        drop(h);
        trim_working_set();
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
            if to_tray {
                if let Some(u) = uw.upgrade() {
                    let _ = u.hide();
                    trim_working_set();
                }
            } else {
                if let Some(h) = st.borrow().hud.as_ref() {
                    let _ = h.hide();
                }
                tr.shutdown();
                let _ = slint::quit_event_loop();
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

            // 2. Coordinate picking: stays active for repeated picks until Enter, Esc or right-click.
            if s.pick_mode != PickMode::None {
                let finish = is_vk_down(0x1B) || is_vk_down(0x0D) || is_vk_down(0x02);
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

#[cfg(test)]
mod headless_ui_tests {
    use super::*;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};
    use slint::{PhysicalSize, Rgb8Pixel};

    struct HeadlessPlatform {
        window: Rc<MinimalSoftwareWindow>,
        clock_ms: Rc<std::cell::Cell<u64>>,
    }
    impl Platform for HeadlessPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.window.clone())
        }
        fn duration_since_start(&self) -> Duration {
            Duration::from_millis(self.clock_ms.get())
        }
    }

    fn save_rgb_bmp(path: &std::path::Path, w: u32, h: u32, pixels: &[Rgb8Pixel]) {
        let row_stride = ((w * 3 + 3) / 4) * 4;
        let img_bytes = row_stride * h;
        let file_size = 54 + img_bytes;
        let mut out = Vec::with_capacity(file_size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&file_size.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&(-(h as i32)).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&img_bytes.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for y in 0..h as usize {
            let start = y * w as usize;
            for x in 0..w as usize {
                let p = pixels[start + x];
                out.push(p.b);
                out.push(p.g);
                out.push(p.r);
            }
            for _ in (w * 3)..row_stride {
                out.push(0);
            }
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn headless_render_slint_ui() {
        use slint::platform::{PointerEventButton, WindowEvent};
        use slint::LogicalPosition;
        use std::sync::atomic::AtomicUsize;

        let win = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        // RELAY_HEADLESS_SCALE=2 renders crisp 2x screenshots (trailer/README); layout stays 760x672 logical.
        let hs: u32 = std::env::var("RELAY_HEADLESS_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let (hw, hh) = (760 * hs, 672 * hs);
        win.set_size(PhysicalSize::new(hw, hh));
        let clock_ms = Rc::new(std::cell::Cell::new(0u64));
        let _ = slint::platform::set_platform(Box::new(HeadlessPlatform {
            window: win.clone(),
            clock_ms: clock_ms.clone(),
        }));

        let mut cfg = types::AppConfig::default();
        cfg.clicker.target_mode = 2;
        cfg.clicker.multi_points = vec![(420, 310), (880, 520)];
        let mut doc = types::MacroDoc::default();
        doc.steps.push(MacroStep {
            step_type: 2,
            vk_code: 0x45,
            repeat_count: 2,
            ..Default::default()
        });
        doc.steps.push(MacroStep {
            step_type: 1,
            button: 0,
            x: 640,
            y: 400,
            delay_after_ms: 40,
            ..Default::default()
        });
        doc.steps.push(MacroStep {
            step_type: 0,
            delay_ms: 150,
            ..Default::default()
        });

        let eng = Engine::new(cfg, doc);
        {
            let mut b = eng.bench.lock().unwrap();
            b.done = true;
            b.recommended_cps = 65.0;
            b.avg_jitter_ms = 0.54;
            b.threads = 12;
        }
        let ui = MainWindow::new().unwrap();
        win.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: hs as f32,
        });
        win.set_size(PhysicalSize::new(hw, hh));
        let mut st = UiState::new();
        st.selected_step = Some(0);
        sync_all(&ui, &eng, &st, true);

        // Verify real pointer click & hover interactions headless
        let clicker_toggles = Arc::new(AtomicUsize::new(0));
        let hud_toggles = Arc::new(AtomicUsize::new(0));
        let hud_widget_toggles = Arc::new(AtomicUsize::new(0));
        let win_picker_opens = Arc::new(AtomicUsize::new(0));
        let win_selected = Arc::new(std::sync::Mutex::new(None::<i32>));
        let win_minimizes = Arc::new(AtomicUsize::new(0));
        let win_closes = Arc::new(AtomicUsize::new(0));
        let win_drag_sum = Arc::new(std::sync::Mutex::new((0.0f32, 0.0f32)));
        {
            let c = clicker_toggles.clone();
            ui.on_toggle_clicker(move || {
                c.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let h = hud_toggles.clone();
            ui.on_toggle_hud(move || {
                h.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let hw = hud_widget_toggles.clone();
            ui.on_toggle_hud_widget(move |_| {
                hw.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let wp = win_picker_opens.clone();
            ui.on_open_window_picker(move || {
                wp.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let ws = win_selected.clone();
            ui.on_select_target_window(move |idx| {
                *ws.lock().unwrap() = Some(idx);
            });
        }
        {
            let m = win_minimizes.clone();
            ui.on_window_minimize(move || {
                m.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let cl = win_closes.clone();
            ui.on_window_close(move || {
                cl.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let d = win_drag_sum.clone();
            ui.on_window_drag(move |dx, dy| {
                let mut g = d.lock().unwrap();
                g.0 += dx;
                g.1 += dy;
            });
        }

        let mut buf = vec![Rgb8Pixel::default(); (hw * hh) as usize];
        let draw_into = |target: &mut [Rgb8Pixel], stride: usize| {
            // Advance headless animation clock past 150ms transitions so settled frame renders
            clock_ms.set(clock_ms.get() + 250);
            slint::platform::update_timers_and_animations();
            win.request_redraw();
            win.draw_if_needed(|r| {
                r.render(target, stride);
            });
        };
        let click_at = |x: f32, y: f32| {
            let pos = LogicalPosition::new(x, y);
            win.dispatch_event(WindowEvent::PointerMoved { position: pos });
            win.dispatch_event(WindowEvent::PointerPressed {
                position: pos,
                button: PointerEventButton::Left,
            });
            win.dispatch_event(WindowEvent::PointerReleased {
                position: pos,
                button: PointerEventButton::Left,
            });
        };

        // Initial layout pass so hit-testing geometry is computed
        draw_into(&mut buf, hw as usize);

        // Drag custom topbar from (300, 16) to (360, 40) and verify delta
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(300.0, 16.0),
        });
        win.dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(300.0, 16.0),
            button: PointerEventButton::Left,
        });
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(360.0, 40.0),
        });
        win.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(360.0, 40.0),
            button: PointerEventButton::Left,
        });
        {
            let (dx, dy) = *win_drag_sum.lock().unwrap();
            assert!(
                (dx - 60.0).abs() < 1.0 && (dy - 24.0).abs() < 1.0,
                "Topbar drag delta mismatch: ({dx}, {dy})"
            );
        }

        // Click custom topbar minimize (x=698, y=16) and close (x=738, y=16)
        click_at(698.0, 16.0);
        assert_eq!(
            win_minimizes.load(Ordering::Relaxed),
            1,
            "Topbar minimize click did not fire"
        );
        click_at(738.0, 16.0);
        assert_eq!(
            win_closes.load(Ordering::Relaxed),
            1,
            "Topbar close click did not fire"
        );

        // Click "Start [F6]" primary CTA in bottom-right footer (x=670, y=644)
        click_at(670.0, 644.0);
        assert_eq!(
            clicker_toggles.load(Ordering::Relaxed),
            1,
            "Start CTA click did not fire"
        );

        // Click interactive Click Test Pad in top-right of Auto Clicker (x=610, y=72)
        let test_pad_hits = Arc::new(AtomicUsize::new(0));
        {
            let tp = test_pad_hits.clone();
            ui.on_test_pad_clicked(move || {
                tp.fetch_add(1, Ordering::Relaxed);
            });
        }
        click_at(610.0, 72.0);
        assert_eq!(
            test_pad_hits.load(Ordering::Relaxed),
            1,
            "Click Test Pad click did not fire"
        );

        // Floating bar switch now lives in Settings > General; fire its callback directly.
        ui.invoke_toggle_hud();
        assert_eq!(
            hud_toggles.load(Ordering::Relaxed),
            1,
            "Floating bar switch click did not fire"
        );

        // Click "Macro" sidebar row (x=86, y=98)
        click_at(86.0, 98.0);
        assert_eq!(
            ui.get_active_tab(),
            1,
            "Macro sidebar click did not switch tab"
        );

        // Click "Settings" sidebar row (x=86, y=138)
        click_at(86.0, 138.0);
        assert_eq!(
            ui.get_active_tab(),
            2,
            "Settings sidebar click did not switch tab"
        );
        draw_into(&mut buf, hw as usize);

        // On Settings -> General (subtab 0), click "Target window" dropdown button (x=420, y=268)
        assert_eq!(ui.get_settings_subtab(), 0);
        click_at(420.0, 268.0);
        assert_eq!(
            win_picker_opens.load(Ordering::Relaxed),
            1,
            "Target window picker click did not fire"
        );

        // Open Target window dropdown with mock windows, render, and click first window item
        ui.set_open_windows(ModelRc::new(VecModel::from(vec![
            WindowItem {
                title: "Roblox".into(),
                active: false,
            },
            WindowItem {
                title: "Minecraft".into(),
                active: false,
            },
        ])));
        ui.set_win_menu_open(true);
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_08_win_dropdown.bmp"), hw, hh, &buf);
        }
        click_at(400.0, 334.0);
        assert_eq!(
            *win_selected.lock().unwrap(),
            Some(0),
            "Target window dropdown item click did not fire"
        );
        assert!(
            !ui.get_win_menu_open(),
            "Target window dropdown did not close after selection"
        );

        // Switch to Settings -> Updates (subtab 1) with mock update available & verify callbacks
        let update_actions = Arc::new(AtomicUsize::new(0));
        let update_notify_toggles = Arc::new(AtomicUsize::new(0));
        {
            let ua = update_actions.clone();
            ui.on_update_action(move || {
                ua.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let un = update_notify_toggles.clone();
            ui.on_toggle_update_notify(move || {
                un.fetch_add(1, Ordering::Relaxed);
            });
        }
        ui.set_update_available(true);
        ui.set_update_latest_tag("v2.4.0".into());
        ui.set_update_btn_label("Click to update (v2.4.0)".into());
        ui.set_update_status_text("v2.4.0 is out".into());
        ui.set_settings_subtab(1);
        draw_into(&mut buf, hw as usize);
        click_at(280.0, 204.0);
        assert_eq!(
            update_actions.load(Ordering::Relaxed),
            1,
            "Update button click did not fire"
        );
        click_at(700.0, 588.0);
        assert_eq!(
            update_notify_toggles.load(Ordering::Relaxed),
            1,
            "Update notify switch click did not fire"
        );
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_09_settings_updates.bmp"), hw, hh, &buf);

            // Render What's New modal in Advanced mode
            ui.set_changelog_detail_mode(1);
            sync_update_ui(&ui, &st);
            ui.set_whats_new_open(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_11_whats_new_modal.bmp"), hw, hh, &buf);
            ui.set_whats_new_open(false);
            ui.set_changelog_detail_mode(0);
            sync_update_ui(&ui, &st);
        }
        ui.set_settings_subtab(0);
        ui.set_update_available(false);

        // Test Floating Bar widget toggle inside Macro -> Controls & Bar (subtab 3)
        ui.set_active_tab(1);
        ui.set_macro_subtab(3);
        draw_into(&mut buf, hw as usize);
        click_at(226.0, 338.0);
        assert_eq!(
            hud_widget_toggles.load(Ordering::Relaxed),
            1,
            "Floating bar widget toggle did not fire"
        );
        ui.set_macro_subtab(0);

        // Click back to "Auto Clicker" sidebar row (x=86, y=58)
        click_at(86.0, 58.0);
        assert_eq!(
            ui.get_active_tab(),
            0,
            "Clicker sidebar click did not switch tab"
        );

        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);

            // 1. Idle tabs
            for (tab, name) in [
                (0, "mac_01_clicker.bmp"),
                (1, "mac_02_macro.bmp"),
                (2, "mac_03_settings.bmp"),
            ] {
                ui.set_active_tab(tab);
                draw_into(&mut buf, hw as usize);
                save_rgb_bmp(&p.join(name), hw, hh, &buf);
            }
            ui.set_active_tab(1);
            ui.set_macro_subtab(1);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_12_macro_playback.bmp"), hw, hh, &buf);
            ui.set_macro_subtab(2);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_13_macro_presets.bmp"), hw, hh, &buf);
            ui.set_macro_subtab(0);

            // 2. Live Clicker Running + ON green switch + Toast
            ui.set_active_tab(0);
            ui.set_clicker_running(true);
            ui.set_clicker_cta_label("Stop".into());
            ui.set_clicker_footer_top("142 clicks, 49.8/s".into());
            ui.set_click_humanize(true);
            ui.set_hud_enabled(true);
            ui.set_toast_text("Applied recommended 65 CPS".into());
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_04_clicker_running.bmp"), hw, hh, &buf);

            // 3. Live Macro Recording + Freeze Warning
            ui.set_active_tab(1);
            ui.set_toast_text("".into());
            ui.set_macro_recording(true);
            ui.set_macro_rec_label("Stop".into());
            ui.set_macro_freeze_warn(true);
            ui.set_capture_keys_active(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_05_macro_recording.bmp"), hw, hh, &buf);
        }

        // 4. FloatingBarWindow: always test click, drag_delta, and drag_end headless
        let bw = types::HudConfig::default().bar_width() as u32;
        win.set_size(PhysicalSize::new(bw, 44));
        let bar = FloatingBarWindow::new().unwrap();
        bar.set_bar_width(bw as f32);
        let bar_clicks = Arc::new(AtomicUsize::new(0));
        let bar_drag_sum = Arc::new(std::sync::Mutex::new((0.0f32, 0.0f32)));
        let bar_drag_ends = Arc::new(AtomicUsize::new(0));
        {
            let bc = bar_clicks.clone();
            bar.on_toggle_clicker(move || {
                bc.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let bd = bar_drag_sum.clone();
            bar.on_drag_delta(move |dx, dy| {
                let mut g = bd.lock().unwrap();
                g.0 += dx;
                g.1 += dy;
            });
        }
        {
            let be = bar_drag_ends.clone();
            bar.on_drag_end(move || {
                be.fetch_add(1, Ordering::Relaxed);
            });
        }
        let mut bar_buf = vec![Rgb8Pixel::default(); (bw * 44) as usize];

        bar.set_metrics_text("11 clicks, 0.0/s".into());
        draw_into(&mut bar_buf, bw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_06_bar_idle.bmp"), bw, 44, &bar_buf);
        }

        // Drag FloatingBar grip from (12, 22) to (52, 34) and verify delta + drag_end
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(12.0, 22.0),
        });
        win.dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(12.0, 22.0),
            button: PointerEventButton::Left,
        });
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(52.0, 34.0),
        });
        win.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(52.0, 34.0),
            button: PointerEventButton::Left,
        });
        {
            let (dx, dy) = *bar_drag_sum.lock().unwrap();
            assert!(
                (dx - 40.0).abs() < 1.0 && (dy - 12.0).abs() < 1.0,
                "FloatingBar drag delta mismatch: ({dx}, {dy})"
            );
        }
        assert_eq!(
            bar_drag_ends.load(Ordering::Relaxed),
            1,
            "FloatingBar drag_end did not fire"
        );

        click_at(260.0, 22.0);
        assert_eq!(
            bar_clicks.load(Ordering::Relaxed),
            1,
            "FloatingBar Start click did not fire"
        );

        bar.set_status_kind(1);
        bar.set_is_running(true);
        bar.set_metrics_text("142 clicks, 49.8/s".into());
        draw_into(&mut bar_buf, bw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_07_bar_running.bmp"), bw, 44, &bar_buf);
        }
        eng.shutdown();
    }
}
