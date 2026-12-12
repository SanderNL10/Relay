#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod storage;
mod tray;
mod types;
mod win32_input;

slint::include_modules!();

use engine::Engine;
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalSize, ModelRc, PhysicalPosition, SharedString,
    Timer, TimerMode, VecModel,
};
use tray::{TrayEvent, TrayHandle};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use types::{
    compute_macro_cycle_ms, format_hotkey, HotkeyBind, MacroStep, WindowInfo, STATE_BURST,
    STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING,
};
use win32_input::{
    apply_rounded_corners_to_own_windows, current_modifiers, enumerate_windows, get_cursor_pos,
    is_vk_down,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickMode {
    None,
    FixedClick,
    MultiClick,
    MacroClick,
}

struct UiState {
    selected_step: Option<usize>,
    capture_keys: bool,
    rebind_step_key: bool,
    rebinding_slot: Option<u8>,
    pick_mode: PickMode,
    pick_armed: bool,
    prev_keys: [bool; 256],
    windows: Vec<WindowInfo>,
    win_idx: usize,
    saved_macros: Vec<String>,
    toast_until: Option<Instant>,
    hud: Option<FloatingBarWindow>,
}

impl UiState {
    fn new() -> Self {
        Self {
            selected_step: None,
            capture_keys: false,
            rebind_step_key: false,
            rebinding_slot: None,
            pick_mode: PickMode::None,
            pick_armed: false,
            prev_keys: [false; 256],
            windows: Vec::new(),
            win_idx: 0,
            saved_macros: storage::list_named_macros(),
            toast_until: None,
            hud: None,
        }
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

fn build_scope_bars(eff_cps: f64) -> (Vec<ScopeBarItem>, String, String) {
    let eff_ms = 1000.0 / eff_cps.max(0.1);
    let win_ms = if eff_ms >= 500.0 {
        (eff_ms * 4.0).min(10000.0)
    } else if eff_ms <= 20.0 {
        200.0
    } else {
        1000.0
    };
    let pulses = ((win_ms / eff_ms) as usize).clamp(1, 32);
    let mut bars = Vec::with_capacity(pulses);
    for i in 0..pulses {
        let tm = (i as f64 + 0.5) * eff_ms;
        let x_frac = (tm / win_ms) as f32;
        let w_frac = (26.0 / win_ms).clamp(0.012, 0.06) as f32;
        if x_frac + w_frac <= 0.99 {
            bars.push(ScopeBarItem { x_frac, w_frac });
        }
    }
    let fmt = |v: f64| {
        if win_ms >= 1000.0 {
            format!("{:.1}s", v / 1000.0)
        } else {
            format!("{:.0}ms", v)
        }
    };
    (bars, fmt(win_ms * 0.5), fmt(win_ms))
}

fn sync_all(ui: &MainWindow, eng: &Engine, st: &UiState, update_text_fields: bool) {
    let cfg = eng.config.lock().unwrap().clone();
    let doc = eng.macro_doc.lock().unwrap().clone();
    let live = eng.live_stats();

    if let Ok(bench) = eng.bench.lock() {
        if bench.running {
            let rem = bench.live_remaining_sec();
            ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
            ui.set_bench_status_text(format!("Testing CPU & timer ({:.1}s left)", rem).into());
        }
    }

    ui.set_hud_enabled(cfg.safety.hud_enabled);

    // CPU Recommended Speed Benchmark
    let bench = *eng.bench.lock().unwrap();
    ui.set_bench_running(bench.running);
    if bench.running {
        let rem = bench.live_remaining_sec();
        ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
        ui.set_bench_status_text(format!("Testing CPU & timer ({:.1}s left)", rem).into());
        ui.set_bench_rec_cps(0);
    } else if bench.done {
        ui.set_bench_btn_label("CPU test".into());
        ui.set_bench_status_text(
            format!(
                "CPU max {:.0} CPS · {:.0}% load · {:.2} ms jitter",
                bench.recommended_cps, bench.cpu_load_pct, bench.avg_jitter_ms
            )
            .into(),
        );
        ui.set_bench_rec_cps(bench.recommended_cps as i32);
    } else {
        ui.set_bench_btn_label("CPU test".into());
        ui.set_bench_status_text("Test CPU to find safe max CPS".into());
        ui.set_bench_rec_cps(0);
    }

    // Clicker
    let cl = &cfg.clicker;
    let eff = cl.effective_cps();
    ui.set_hero_cps(format!("{:.1}", eff).into());
    ui.set_hero_sub(
        format!(
            "{:.1} ms · {}",
            1000.0 / eff,
            if cl.humanize { "Humanized" } else { "Steady" }
        )
        .into(),
    );
    let (bars, mid_lbl, end_lbl) = build_scope_bars(eff);
    ui.set_scope_bars(ModelRc::new(VecModel::from(bars)));
    ui.set_scope_mid_label(mid_lbl.into());
    ui.set_scope_end_label(end_lbl.into());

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
    let preset = [1, 10, 25, 50, 100]
        .into_iter()
        .find(|&p| (cl.cps - p as f64).abs() < 0.05)
        .unwrap_or(0);
    ui.set_cps_preset(preset);
    ui.set_click_btn(cl.button.min(2) as i32);
    ui.set_click_act(if cl.action == 3 { 2 } else { cl.action.min(1) as i32 });
    ui.set_click_rep_mode(cl.repeat_mode.min(2) as i32);
    ui.set_click_target_mode(cl.target_mode.min(2) as i32);
    ui.set_click_trig_mode(cl.trigger_mode.min(2) as i32);
    ui.set_click_humanize(cl.humanize);

    let pts: Vec<MultiPointItem> = cl
        .multi_points
        .iter()
        .take(3)
        .map(|(x, y)| MultiPointItem {
            label: format!("{x},{y}").into(),
        })
        .collect();
    ui.set_multi_points(ModelRc::new(VecModel::from(pts)));
    let mp_len = cl.multi_points.len();
    ui.set_multi_points_label(
        format!("{mp_len} {}", if mp_len == 1 { "point" } else { "points" }).into(),
    );

    let tgt_name = match cl.target_mode {
        2 => format!("Multi ({} pts)", cl.multi_points.len()),
        1 => format!("Fixed ({}, {})", cl.fixed_x, cl.fixed_y),
        _ => "Current cursor".to_string(),
    };
    ui.set_clicker_footer_sub(
        format!(
            "{} · {:.1} CPS · {}",
            ["Left", "Right", "Middle"][cl.button.min(2) as usize],
            eff,
            tgt_name
        )
        .into(),
    );

    // Macro
    let pb = &doc.playback;
    let (cycle_ms, segs) = compute_macro_cycle_ms(&doc);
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
            "{} steps · ~{} ms · anti-freeze {} ms",
            doc.steps.len(),
            cycle_ms,
            pb.min_safety_delay_ms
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
                1 => format!(
                    "{} click ({}, {})",
                    ["Left", "Right", "Mid"][s.button.min(2) as usize],
                    s.x,
                    s.y
                ),
                2 => format!("Key {}", format_hotkey(s.vk_code, s.modifiers)),
                3 => format!("Type \"{}\"", s.text),
                4 => format!("Scroll {}", s.scroll_delta),
                _ => "Step".into(),
            };
            let meta = if s.step_type == 0 {
                String::new()
            } else {
                let mut m = Vec::new();
                if s.repeat_count > 1 {
                    m.push(format!("×{}", s.repeat_count));
                }
                if s.hold_ms > 0 {
                    m.push(format!("{} ms", s.hold_ms));
                }
                m.push(if s.delay_after_ms >= 0 {
                    format!("+{} ms", s.delay_after_ms)
                } else {
                    "+auto".into()
                });
                m.join(" · ")
            };
            StepRow {
                enabled: s.enabled,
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
        if update_text_fields {
            ui.set_insp_delay_text(s.delay_ms.to_string().into());
            ui.set_insp_x_text(s.x.to_string().into());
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

    ui.set_macro_footer_top(format!("{} steps · ~{} ms/cycle", doc.steps.len(), cycle_ms).into());
    ui.set_macro_footer_sub(
        format!(
            "Gap {} ms · Hold {} ms · Loop {} ms",
            pb.default_step_delay_ms, pb.default_key_hold_ms, pb.loop_delay_ms
        )
        .into(),
    );

    // Settings
    ui.set_hk_clicker(format_hotkey(cfg.hotkeys.clicker_toggle.vk, cfg.hotkeys.clicker_toggle.modifiers).into());
    ui.set_hk_record(format_hotkey(cfg.hotkeys.macro_record.vk, cfg.hotkeys.macro_record.modifiers).into());
    ui.set_hk_play(format_hotkey(cfg.hotkeys.macro_play.vk, cfg.hotkeys.macro_play.modifiers).into());
    ui.set_hk_stop(format_hotkey(cfg.hotkeys.emergency_stop.vk, cfg.hotkeys.emergency_stop.modifiers).into());
    ui.set_hk_afk(format_hotkey(cfg.hotkeys.anti_afk_key.vk, cfg.hotkeys.anti_afk_key.modifiers).into());
    ui.set_rebinding_slot(st.rebinding_slot.map(|v| v as i32).unwrap_or(-1));
    ui.set_minimize_to_tray(cfg.safety.minimize_to_tray);
    ui.set_corner_failsafe(cfg.safety.corner_flick_failsafe);
    ui.set_target_window_title(
        if cfg.safety.target_title.is_empty() {
            "Click to cycle open windows".into()
        } else {
            cfg.safety.target_title.clone().into()
        },
    );
    ui.set_bg_mode(cfg.safety.background_window_mode);
    ui.set_afk_enabled(cfg.safety.anti_afk_enabled);
    if update_text_fields {
        ui.set_afk_sec_text(cfg.safety.anti_afk_interval_sec.to_string().into());
    }
    let saved: Vec<SavedMacroItem> = st
        .saved_macros
        .iter()
        .map(|n| {
            let step_count = storage::load_named_macro(n)
                .map(|m| m.steps.len())
                .unwrap_or(0);
            SavedMacroItem {
                name: n.clone().into(),
                meta: format!("{step_count} {}", if step_count == 1 { "step" } else { "steps" }).into(),
                active: doc.name == *n,
            }
        })
        .collect();
    let preset_lbl = if st.saved_macros.iter().any(|n| n == &doc.name) {
        format!("Preset: {}", doc.name)
    } else if st.saved_macros.is_empty() {
        "Load preset (none saved)".to_string()
    } else {
        format!("Load preset ({} saved)", st.saved_macros.len())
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
            format_hotkey(cfg.hotkeys.clicker_toggle.vk, cfg.hotkeys.clicker_toggle.modifiers)
                .into(),
        );
    }

    sync_live(ui, eng, st);
}

fn sync_live(ui: &MainWindow, eng: &Engine, st: &UiState) {
    let live = eng.live_stats();

    if let Ok(bench) = eng.bench.lock() {
        if bench.running {
            let rem = bench.live_remaining_sec();
            ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
            ui.set_bench_status_text(format!("Testing CPU & timer ({:.1}s left)", rem).into());
        }
    }

    ui.set_status_label(live.state_label().into());
    let kind = match live.state {
        STATE_CLICKING | STATE_PLAYING | STATE_BURST => 1,
        STATE_RECORDING => 2,
        STATE_COUNTDOWN => 3,
        _ => 0,
    };
    ui.set_status_kind(kind);

    let click_active = matches!(live.state, STATE_COUNTDOWN | STATE_CLICKING | STATE_BURST);
    ui.set_clicker_running(click_active);
    ui.set_clicker_cta_label(if click_active { "Stop" } else { "Start" }.into());

    let top_stats = if live.state == STATE_COUNTDOWN {
        format!("Starting in {} s", live.countdown_sec)
    } else {
        format!("{} clicks · {:.1} CPS", live.click_count, live.actual_cps)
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
        hud.set_status_kind(kind);
        let metrics = match (hud_cfg.show_clicks, hud_cfg.show_cps) {
            (true, true) => format!("{} clicks · {:.1} CPS", live.click_count, live.actual_cps),
            (true, false) => format!("{} clicks", live.click_count),
            (false, true) => format!("{:.1} CPS", live.actual_cps),
            (false, false) => String::new(),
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
                let hud_cfg = eng.config.lock().unwrap().hud;
                apply_hud_layout(&hud, &hud_cfg);
                hud.window().set_position(PhysicalPosition::new(40, 40));
                st.hud = Some(hud);
            }
        }
        if let Some(h) = st.hud.as_ref() {
            let hud_cfg = eng.config.lock().unwrap().hud;
            apply_hud_layout(h, &hud_cfg);
            let _ = h.show();
            apply_rounded_corners_to_own_windows();
        }
    } else if let Some(h) = st.hud.as_ref() {
        let _ = h.hide();
    }
}

fn main() {
    let cfg = storage::load_config();
    let hud_on_start = cfg.safety.hud_enabled;
    let doc = storage::load_last_macro();
    let eng = Engine::new(cfg, doc);

    let ui = MainWindow::new().expect("failed to create Slint MainWindow");
    let state = Rc::new(RefCell::new(UiState::new()));
    let tray = Rc::new(TrayHandle::spawn());

    sync_all(&ui, &eng, &state.borrow(), true);
    if hud_on_start {
        ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), true);
        sync_live(&ui, &eng, &state.borrow());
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
            if let Some(h) = st.borrow().hud.as_ref() {
                let _ = h.hide();
            }
            if to_tray {
                if let Some(u) = uw.upgrade() {
                    let _ = u.hide();
                }
            } else {
                tr.shutdown();
                let _ = slint::quit_event_loop();
            }
        });
    }

    // App closed = NO bar (and hide to tray when minimize_to_tray is enabled)
    {
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        ui.window().on_close_requested(move || {
            let to_tray = e.config.lock().unwrap().safety.minimize_to_tray;
            if let Some(h) = st.borrow().hud.as_ref() {
                let _ = h.hide();
            }
            if to_tray {
                CloseRequestResponse::HideWindow
            } else {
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
                {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = rec;
                    storage::save_config(&c);
                }
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), format!("Applied recommended {:.0} CPS", rec));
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
                    show_toast(&u, &mut st.borrow_mut(), "Keep at least one widget on the bar");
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
        let st = state.clone();
        ui.on_pick_fixed(move || {
            let mut s = st.borrow_mut();
            s.pick_mode = PickMode::FixedClick;
            s.pick_armed = false;
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Click anywhere on screen to pick (Esc to cancel)");
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_pick_multi(move || {
            let mut s = st.borrow_mut();
            s.pick_mode = PickMode::MultiClick;
            s.pick_armed = false;
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Click anywhere to add point (Esc to cancel)");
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
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_clicker(move || {
            let needs_grace = {
                let c = e.config.lock().unwrap();
                e.state.load(Ordering::Relaxed) == STATE_IDLE
                    && c.clicker.target_mode == 0
                    && c.clicker.start_delay_sec == 0
                    && !c.safety.background_window_mode
            };
            if needs_grace {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), "Move cursor to target — starting in 2s (or press F6)");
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
            e.suppress_hotkeys.store(s.is_capturing_any_key(), Ordering::Relaxed);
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
        let st = state.clone();
        ui.on_pick_macro_click(move || {
            let mut s = st.borrow_mut();
            s.pick_mode = PickMode::MacroClick;
            s.pick_armed = false;
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Click anywhere to add click step (Esc to cancel)");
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
            e.stop_all();
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.steps.clear();
                storage::save_last_macro(&d);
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
            s.selected_step = if s.selected_step == Some(i) { None } else { Some(i) };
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
                sync_all(&u, &e, &st.borrow(), false);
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
                sync_all(&u, &e, &st.borrow(), false);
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
            e.suppress_hotkeys.store(s.is_capturing_any_key(), Ordering::Relaxed);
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
                    step.hold_ms = hold.trim().parse::<u32>().unwrap_or(0).min(5_000);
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
        let e = eng.clone();
        ui.on_toggle_macro_play(move || e.toggle_macro_play());
    }

    // Wire Settings Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_rebind_hotkey(move |slot| {
            let mut s = st.borrow_mut();
            s.rebinding_slot = Some(slot as u8);
            s.capture_keys = false;
            s.rebind_step_key = false;
            s.snapshot_keys();
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, "Press any key or combo to bind");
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
        ui.on_toggle_bg_mode(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.safety.background_window_mode = !c.safety.background_window_mode;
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
        ui.on_toggle_afk(move || {
            {
                let mut c = e.config.lock().unwrap();
                c.safety.anti_afk_enabled = !c.safety.anti_afk_enabled;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_afk_sec(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.safety.anti_afk_interval_sec = v.clamp(5, 3600);
                storage::save_config(&c);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_save_macro(move |name| {
            let nm = if name.trim().is_empty() {
                "My Macro".to_string()
            } else {
                name.to_string()
            };
            let doc = e.macro_doc.lock().unwrap().clone();
            let saved = storage::save_named_macro(&nm, &doc);
            let mut s = st.borrow_mut();
            s.saved_macros = storage::list_named_macros();
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, format!("Saved macro \"{saved}\""));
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
            if let Some(name) = s.saved_macros.get(idx as usize).cloned() {
                if let Some(loaded) = storage::load_named_macro(&name) {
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
            if let Some(name) = s.saved_macros.get(idx as usize).cloned() {
                storage::delete_named_macro(&name);
                s.saved_macros = storage::list_named_macros();
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, format!("Deleted \"{name}\""));
                    sync_all(&u, &e, &s, false);
                }
            }
        });
    }

    // Periodic timer (25ms): tray events, live stats, pulse animation, coordinate pick, key capture, toast
    let timer = Timer::default();
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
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

            // 1. Toast expiration
            if let Some(until) = s.toast_until {
                if Instant::now() >= until {
                    s.toast_until = None;
                    u.set_toast_text("".into());
                }
            }

            // 2. Coordinate picking
            if s.pick_mode != PickMode::None {
                if is_vk_down(0x1B) {
                    s.pick_mode = PickMode::None;
                    s.pick_armed = false;
                    show_toast(&u, &mut s, "Coordinate pick cancelled");
                } else {
                    let down = is_vk_down(0x01);
                    if !s.pick_armed {
                        if !down {
                            s.pick_armed = true;
                        }
                    } else if down {
                        let (px, py) = get_cursor_pos();
                        let mode = s.pick_mode;
                        s.pick_mode = PickMode::None;
                        s.pick_armed = false;
                        match mode {
                            PickMode::FixedClick => {
                                {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 1;
                                    c.clicker.fixed_x = px;
                                    c.clicker.fixed_y = py;
                                    storage::save_config(&c);
                                }
                                show_toast(&u, &mut s, format!("Fixed target ({px}, {py})"));
                                sync_all(&u, &e, &s, true);
                            }
                            PickMode::MultiClick => {
                                let n = {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 2;
                                    c.clicker.multi_points.push((px, py));
                                    storage::save_config(&c);
                                    c.clicker.multi_points.len()
                                };
                                show_toast(&u, &mut s, format!("Added point #{n} ({px}, {py})"));
                                sync_all(&u, &e, &s, false);
                            }
                            PickMode::MacroClick => {
                                let idx = {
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
                                    d.steps.len() - 1
                                };
                                s.selected_step = Some(idx);
                                show_toast(&u, &mut s, format!("Added click ({px}, {py})"));
                                sync_all(&u, &e, &s, true);
                            }
                            PickMode::None => {}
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
                            if !(vk == 0x1B && mods == 0 && slot != 3) {
                                let bind = HotkeyBind { vk, modifiers: mods };
                                {
                                    let mut c = e.config.lock().unwrap();
                                    match slot {
                                        0 => c.hotkeys.clicker_toggle = bind,
                                        1 => c.hotkeys.macro_record = bind,
                                        2 => c.hotkeys.macro_play = bind,
                                        3 => c.hotkeys.emergency_stop = bind,
                                        _ => c.hotkeys.anti_afk_key = bind,
                                    }
                                    storage::save_config(&c);
                                }
                                show_toast(&u, &mut s, format!("Hotkey set to {}", format_hotkey(vk, mods)));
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
        });
    }

    // Apply rounded corners once the winit event loop has mapped the window
    let round_timer = Timer::default();
    round_timer.start(TimerMode::SingleShot, Duration::from_millis(60), || {
        apply_rounded_corners_to_own_windows();
    });

    let _ = ui.show();
    apply_rounded_corners_to_own_windows();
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
        win.set_size(PhysicalSize::new(760, 672));
        let clock_ms = Rc::new(std::cell::Cell::new(0u64));
        let _ = slint::platform::set_platform(Box::new(HeadlessPlatform {
            window: win.clone(),
            clock_ms: clock_ms.clone(),
        }));

        let mut cfg = types::AppConfig::default();
        cfg.clicker.target_mode = 2;
        cfg.clicker.multi_points = vec![(420, 310), (880, 520)];
        let mut doc = types::MacroDoc::default();
        doc.steps.push(MacroStep { step_type: 2, vk_code: 0x45, repeat_count: 2, ..Default::default() });
        doc.steps.push(MacroStep { step_type: 1, button: 0, x: 640, y: 400, delay_after_ms: 40, ..Default::default() });
        doc.steps.push(MacroStep { step_type: 0, delay_ms: 150, ..Default::default() });

        let eng = Engine::new(cfg, doc);
        {
            let mut b = eng.bench.lock().unwrap();
            b.done = true;
            b.recommended_cps = 65.0;
            b.avg_jitter_ms = 0.54;
            b.threads = 12;
        }
        let ui = MainWindow::new().unwrap();
        let mut st = UiState::new();
        st.selected_step = Some(0);
        sync_all(&ui, &eng, &st, true);

        // Verify real pointer click & hover interactions headless
        let clicker_toggles = Arc::new(AtomicUsize::new(0));
        let hud_toggles = Arc::new(AtomicUsize::new(0));
        let hud_widget_toggles = Arc::new(AtomicUsize::new(0));
        let win_minimizes = Arc::new(AtomicUsize::new(0));
        let win_closes = Arc::new(AtomicUsize::new(0));
        let win_drag_sum = Arc::new(std::sync::Mutex::new((0.0f32, 0.0f32)));
        {
            let c = clicker_toggles.clone();
            ui.on_toggle_clicker(move || { c.fetch_add(1, Ordering::Relaxed); });
        }
        {
            let h = hud_toggles.clone();
            ui.on_toggle_hud(move || { h.fetch_add(1, Ordering::Relaxed); });
        }
        {
            let hw = hud_widget_toggles.clone();
            ui.on_toggle_hud_widget(move |_| { hw.fetch_add(1, Ordering::Relaxed); });
        }
        {
            let m = win_minimizes.clone();
            ui.on_window_minimize(move || { m.fetch_add(1, Ordering::Relaxed); });
        }
        {
            let cl = win_closes.clone();
            ui.on_window_close(move || { cl.fetch_add(1, Ordering::Relaxed); });
        }
        {
            let d = win_drag_sum.clone();
            ui.on_window_drag(move |dx, dy| {
                let mut g = d.lock().unwrap();
                g.0 += dx;
                g.1 += dy;
            });
        }

        let mut buf = vec![Rgb8Pixel::default(); 760 * 672];
        let draw_into = |target: &mut [Rgb8Pixel], stride: usize| {
            // Advance headless animation clock past 150ms transitions so settled frame renders
            clock_ms.set(clock_ms.get() + 250);
            slint::platform::update_timers_and_animations();
            win.request_redraw();
            win.draw_if_needed(|r| { r.render(target, stride); });
        };
        let click_at = |x: f32, y: f32| {
            let pos = LogicalPosition::new(x, y);
            win.dispatch_event(WindowEvent::PointerMoved { position: pos });
            win.dispatch_event(WindowEvent::PointerPressed { position: pos, button: PointerEventButton::Left });
            win.dispatch_event(WindowEvent::PointerReleased { position: pos, button: PointerEventButton::Left });
        };

        // Initial layout pass so hit-testing geometry is computed
        draw_into(&mut buf, 760);

        // Drag custom topbar from (300, 16) to (360, 40) and verify delta
        win.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(300.0, 16.0) });
        win.dispatch_event(WindowEvent::PointerPressed { position: LogicalPosition::new(300.0, 16.0), button: PointerEventButton::Left });
        win.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(360.0, 40.0) });
        win.dispatch_event(WindowEvent::PointerReleased { position: LogicalPosition::new(360.0, 40.0), button: PointerEventButton::Left });
        {
            let (dx, dy) = *win_drag_sum.lock().unwrap();
            assert!((dx - 60.0).abs() < 1.0 && (dy - 24.0).abs() < 1.0, "Topbar drag delta mismatch: ({dx}, {dy})");
        }

        // Click custom topbar minimize (x=698, y=16) and close (x=738, y=16)
        click_at(698.0, 16.0);
        assert_eq!(win_minimizes.load(Ordering::Relaxed), 1, "Topbar minimize click did not fire");
        click_at(738.0, 16.0);
        assert_eq!(win_closes.load(Ordering::Relaxed), 1, "Topbar close click did not fire");

        // Click "Start [F6]" primary CTA in bottom-right footer (x=670, y=644)
        click_at(670.0, 644.0);
        assert_eq!(clicker_toggles.load(Ordering::Relaxed), 1, "Start CTA click did not fire");

        // Click "Floating bar" switch in sidebar footer (x=136, y=644)
        click_at(136.0, 644.0);
        assert_eq!(hud_toggles.load(Ordering::Relaxed), 1, "Floating bar switch click did not fire");

        // Click "Macro" sidebar row (x=86, y=94)
        click_at(86.0, 94.0);
        assert_eq!(ui.get_active_tab(), 1, "Macro sidebar click did not switch tab");

        // Click "Settings" sidebar row (x=86, y=130)
        click_at(86.0, 130.0);
        assert_eq!(ui.get_active_tab(), 2, "Settings sidebar click did not switch tab");
        draw_into(&mut buf, 760);

        // Click "Status" floating-bar widget toggle pill in Settings (x=226, y=524)
        click_at(226.0, 524.0);
        assert_eq!(hud_widget_toggles.load(Ordering::Relaxed), 1, "Floating bar widget toggle did not fire");

        // Click back to "Auto Clicker" sidebar row (x=86, y=58)
        click_at(86.0, 58.0);
        assert_eq!(ui.get_active_tab(), 0, "Clicker sidebar click did not switch tab");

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
                draw_into(&mut buf, 760);
                save_rgb_bmp(&p.join(name), 760, 672, &buf);
            }

            // 2. Live Clicker Running + ON green switch + Toast
            ui.set_active_tab(0);
            ui.set_status_kind(1);
            ui.set_status_label("Clicking".into());
            ui.set_clicker_running(true);
            ui.set_clicker_cta_label("Stop".into());
            ui.set_clicker_footer_top("142 clicks · 49.8 CPS".into());
            ui.set_click_humanize(true);
            ui.set_hud_enabled(true);
            ui.set_toast_text("Applied recommended 65 CPS".into());
            draw_into(&mut buf, 760);
            save_rgb_bmp(&p.join("mac_04_clicker_running.bmp"), 760, 672, &buf);

            // 3. Live Macro Recording + Freeze Warning
            ui.set_active_tab(1);
            ui.set_toast_text("".into());
            ui.set_status_kind(2);
            ui.set_status_label("Recording".into());
            ui.set_macro_recording(true);
            ui.set_macro_rec_label("Stop".into());
            ui.set_macro_freeze_warn(true);
            ui.set_capture_keys_active(true);
            draw_into(&mut buf, 760);
            save_rgb_bmp(&p.join("mac_05_macro_recording.bmp"), 760, 672, &buf);

            // 4. FloatingBarWindow: Idle, Running, Recording + click test
            let bw = 462u32;
            win.set_size(PhysicalSize::new(bw, 44));
            let bar = FloatingBarWindow::new().unwrap();
            bar.set_bar_width(bw as f32);
            let bar_clicks = Arc::new(AtomicUsize::new(0));
            {
                let bc = bar_clicks.clone();
                bar.on_toggle_clicker(move || { bc.fetch_add(1, Ordering::Relaxed); });
            }
            let mut bar_buf = vec![Rgb8Pixel::default(); (bw * 44) as usize];

            bar.set_metrics_text("11 clicks · 0.0 CPS".into());
            draw_into(&mut bar_buf, bw as usize);
            save_rgb_bmp(&p.join("mac_06_bar_idle.bmp"), bw, 44, &bar_buf);

            click_at(248.0, 22.0);
            assert_eq!(bar_clicks.load(Ordering::Relaxed), 1, "FloatingBar Start click did not fire");

            bar.set_status_kind(1);
            bar.set_is_running(true);
            bar.set_metrics_text("142 clicks · 49.8 CPS".into());
            draw_into(&mut bar_buf, bw as usize);
            save_rgb_bmp(&p.join("mac_07_bar_running.bmp"), bw, 44, &bar_buf);
        }
        eng.shutdown();
    }
}
