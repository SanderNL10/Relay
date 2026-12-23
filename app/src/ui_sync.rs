use crate::types::{format_cps_value, format_interval_ms, MAX_CPS, MIN_CPS};
use crate::*;

pub(crate) fn show_toast(ui: &MainWindow, st: &mut UiState, msg: impl Into<String>) {
    ui.set_toast_text(SharedString::from(msg.into()));
    st.toast_until = Some(Instant::now() + Duration::from_millis(2600));
}

/// Content used to tell whether the loaded macro differs from its saved copy.
/// Hotkeys and floating bar layout are global settings and are not part of a macro.
pub(crate) fn macro_signature(doc: &crate::types::MacroDoc) -> String {
    #[derive(serde::Serialize)]
    struct MacroSignature<'a> {
        name: &'a str,
        steps: &'a [crate::types::MacroStep],
        playback: &'a crate::types::MacroPlayback,
    }
    serde_json::to_string(&MacroSignature {
        name: doc.name.trim(),
        steps: &doc.steps,
        playback: &doc.playback,
    })
    .unwrap_or_default()
}

/// Why the Start button cannot run the clicker right now (None = it can run).
pub(crate) fn clicker_start_block_reason(cfg: &crate::types::AppConfig) -> Option<String> {
    let c = &cfg.clicker;
    if c.trigger_mode == 1 {
        let hk = format_hotkey(
            cfg.hotkeys.clicker_toggle.vk,
            cfg.hotkeys.clicker_toggle.modifiers,
        );
        return Some(format!(
            "Hold mode: press and hold {hk} to click, or switch to On / Off"
        ));
    }
    if c.target_mode == 2 && c.multi_points.is_empty() {
        return Some("Add at least 1 Multi-spot point to start".to_string());
    }
    if cfg.safety.background_window_mode && cfg.safety.target_hwnd == 0 {
        return Some("Pick a Target window in Settings > General to start".to_string());
    }
    None
}

pub(crate) fn sync_all(ui: &MainWindow, eng: &Engine, st: &UiState, update_text_fields: bool) {
    let cfg = eng.config.lock().unwrap().clone();
    let doc = eng.macro_doc.lock().unwrap().clone();
    let live = eng.live_stats();

    ui.set_hud_enabled(cfg.safety.hud_enabled);
    ui.set_app_version(format!("v{}", updater::CURRENT_VERSION).into());
    ui.set_update_notify_enabled(cfg.safety.update_notifications);
    ui.set_whats_new_after_update(cfg.safety.show_whats_new_after_update);
    ui.set_windows_app_registered(cfg.safety.windows_app_registered);
    // Trigger sync
    let col = &cfg.color;
    ui.set_color_search_scope(col.search_scope.min(1) as i32);
    if let Ok(tmpl_guard) = eng.color_template.lock() {
        if let Some(ref tmpl) = *tmpl_guard {
            ui.set_color_image_captured(true);
            ui.set_color_image_text(format!("Captured {}×{}", tmpl.w, tmpl.h).into());
            ui.set_color_image_sub("Clicks center on match".into());
            let rgba = tmpl.to_rgba8();
            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &rgba,
                tmpl.w as u32,
                tmpl.h as u32,
            );
            ui.set_color_image_preview(slint::Image::from_rgba8(buf));
        } else {
            ui.set_color_image_captured(false);
            ui.set_color_image_text("No image captured".into());
            ui.set_color_image_sub("Capture any button or popup".into());
        }
    }
    ui.set_color_area_text(
        if col.area_picked {
            format!("{}x{} at ({}, {})", col.area_w, col.area_h, col.area_x, col.area_y)
        } else {
            "No area picked".to_string()
        }
        .into(),
    );
    ui.set_color_tol_preset(col.tolerance_preset.min(2) as i32);
    ui.set_color_action(col.action.min(1) as i32);
    let macro_label = match col.macro_target_kind {
        1 if !col.macro_target_name.trim().is_empty() => format!("Saved: {}", col.macro_target_name),
        2 if !col.macro_target_name.trim().is_empty() => {
            let fname = std::path::Path::new(&col.macro_target_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&col.macro_target_name);
            format!("File: {fname}")
        }
        _ => "Current loaded macro".to_string(),
    };
    ui.set_color_macro_label(macro_label.into());
    ui.set_color_button(col.button.min(2) as i32);
    ui.set_color_after_match(if col.stop_after_match { 1 } else { 0 });
    if update_text_fields {
        ui.set_color_cooldown_text(col.cooldown_ms.to_string().into());
    }
    ui.set_hk_color(format_hotkey(cfg.hotkeys.color_toggle.vk, cfg.hotkeys.color_toggle.modifiers).into());

    sync_update_ui(ui, st);

    // Smooth Speed Test
    let bench = *eng.bench.lock().unwrap();
    ui.set_bench_running(bench.running);
    if bench.running {
        let rem = bench.live_remaining_sec();
        ui.set_bench_btn_label(format!("{:.1}s...", rem).into());
        ui.set_bench_status_text(format!("Testing your CPU ({:.1}s left)", rem).into());
        ui.set_bench_rec_cps(0);
    } else if bench.done {
        ui.set_bench_btn_label("Run test".into());
        ui.set_bench_status_text(format!("Smooth max {:.0} clicks/s", bench.recommended_cps).into());
        ui.set_bench_rec_cps(bench.recommended_cps as i32);
    } else {
        ui.set_bench_btn_label("Run test".into());
        ui.set_bench_status_text("Find your fastest smooth clicks/s".into());
        ui.set_bench_rec_cps(0);
    }

    // Clicker
    let cl = &cfg.clicker;
    let eff = cl.effective_cps();
    ui.set_hero_cps(format_cps_value(eff).into());
    ui.set_hero_sub(
        format!(
            "every {} ms · {}",
            format_interval_ms(eff),
            if cl.humanize {
                "Natural pace"
            } else {
                "Steady"
            }
        )
        .into(),
    );

    if update_text_fields {
        ui.set_cps_text(format_cps_value(cl.cps).into());
        ui.set_interval_ms_text(format_interval_ms(cl.cps).into());
        ui.set_speed_cap_text(
            if cl.speed_cap_cps > 0.0 {
                format!("{:.0}", cl.speed_cap_cps.clamp(MIN_CPS, MAX_CPS))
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
        .find(|&p| (eff - p as f64).abs() < 0.05)
        .unwrap_or(-1);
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
        .map(|(i, (x, y))| MultiPointItem {
            label: format!("#{} {x},{y}", i + 1).into(),
        })
        .collect();
    ui.set_multi_points(ModelRc::new(VecModel::from(pts)));
    let mp_len = cl.multi_points.len();
    ui.set_multi_points_label(
        format!("{mp_len} {}", if mp_len == 1 { "spot" } else { "spots" }).into(),
    );

    ui.set_clicker_cta_disabled(clicker_start_block_reason(&cfg).is_some());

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
                0 if s.max_delay_ms > s.delay_ms => {
                    format!("Wait {}–{} ms", s.delay_ms, s.max_delay_ms)
                }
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
                    m.push(format!("×{}", s.repeat_count));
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
            ui.set_insp_max_delay_text(
                if s.max_delay_ms > s.delay_ms {
                    s.max_delay_ms.to_string()
                } else {
                    String::new()
                }
                .into(),
            );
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

    let enabled_any = doc.steps.iter().any(|s| s.enabled);
    ui.set_macro_can_play(enabled_any);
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
        if !enabled_any {
            if doc.steps.is_empty() {
                "Add or record a step to play".to_string()
            } else {
                "Enable at least one step to play".to_string()
            }
        } else {
            format!(
                "Gap {} ms · Hold {} ms · Loop {} ms",
                pb.default_step_delay_ms, pb.default_key_hold_ms, pb.loop_delay_ms
            )
        }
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
        .map(|(n, step_count, _key)| SavedMacroItem {
            name: n.clone().into(),
            meta: format!(
                "{step_count} {}",
                if *step_count == 1 { "step" } else { "steps" }
            )
            .into(),
            active: doc.name == *n,
        })
        .collect();
    let macro_is_saved = st.saved_macros.iter().any(|(n, ..)| n == &doc.name);
    let macro_sig = macro_signature(&doc);
    let macro_edited = macro_is_saved && st.macro_baseline.as_deref() != Some(macro_sig.as_str());
    ui.set_macro_is_saved(macro_is_saved);
    ui.set_macro_edited(macro_edited);
    ui.set_macro_saved_name(
        if macro_is_saved {
            doc.name.clone()
        } else {
            String::new()
        }
        .into(),
    );
    ui.set_macro_pending_load(match st.pending_macro_load {
        Some((idx, until)) if Instant::now() < until => idx,
        _ => -2,
    });
    let preset_lbl = if macro_is_saved {
        if macro_edited {
            format!("{} · Edited", doc.name)
        } else {
            doc.name.clone()
        }
    } else if doc.steps.is_empty() {
        "Default (empty slot)".to_string()
    } else {
        "Unsaved".to_string()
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
        hud.global::<Fx>().set_on(cfg.safety.effects);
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

pub(crate) fn sync_update_ui(ui: &MainWindow, st: &UiState) {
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
    let items: Vec<ChangelogItem> = updater::grouped_rows(&list)
        .into_iter()
        .map(|(kind, label, detail)| ChangelogItem {
            kind,
            label: label.into(),
            detail: detail.into(),
        })
        .collect();
    ui.set_changelog_items(ModelRc::new(VecModel::from(items)));
}

/// Overlay banner line and the spots to mark for a pick mode.
pub(crate) fn pick_overlay_content(e: &Engine, mode: PickMode, placed: usize) -> (String, Vec<(i32, i32)>) {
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
                format!("{}. Right-click a spot to delete, Enter to finish", plural(n, "spot"))
            };
            (line, c.clicker.multi_points.clone())
        }
        PickMode::MacroClick if placed > 0 => (
            format!("{} added. Enter to finish", plural(placed, "click")),
            vec![],
        ),
        PickMode::MacroClick => ("Click to add click steps".into(), vec![]),
        PickMode::ColorArea => ("Hold and drag a box for the search area. Esc to cancel".into(), vec![]),
        PickMode::ColorImage => (
            "Click an object to auto-select, or drag a box  ·  Esc to cancel".into(),
            vec![],
        ),
        _ => ("Click the new spot. Esc to cancel".into(), vec![]),
    }
}

/// Returns the index of the closest spot within `radius` pixels of `(x, y)`.
pub(crate) fn find_spot_near(spots: &[(i32, i32)], x: i32, y: i32, radius: i32) -> Option<usize> {
    let r2 = i64::from(radius) * i64::from(radius);
    spots
        .iter()
        .enumerate()
        .filter_map(|(i, &(sx, sy))| {
            let dx = i64::from(sx - x);
            let dy = i64::from(sy - y);
            let d2 = dx * dx + dy * dy;
            (d2 <= r2).then_some((i, d2))
        })
        .min_by_key(|&(_, d2)| d2)
        .map(|(i, _)| i)
}

pub(crate) fn start_pick(u: &MainWindow, e: &Engine, s: &mut UiState, mode: PickMode) {
    s.pick_mode = mode;
    s.pick_armed = false;
    s.pick_r_armed = false;
    s.pick_placed = 0;
    s.color_area_first = None;
    s.color_drag_cur = None;
    s.color_hover_pt = None;
    s.color_hover_rect = None;
    s.pick_minimized = true;
    s.pick_hid_main = false;
    u.window().set_minimized(true);
    if s.pick_overlay.is_none() {
        s.pick_overlay = overlay::PickOverlay::show();
    }
    refresh_pick_overlay(e, s);
}

pub(crate) fn refresh_pick_overlay(e: &Engine, s: &UiState) {
    if let Some(o) = &s.pick_overlay {
        let (mut title, spots) = pick_overlay_content(e, s.pick_mode, s.pick_placed);
        let mut drag_rect = None;
        if matches!(s.pick_mode, PickMode::ColorArea | PickMode::ColorImage) {
            if let (Some((x0, y0)), Some((x1, y1))) = (s.color_area_first, s.color_drag_cur) {
                let (l, t, r, b) = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
                let (w, h) = (r - l, b - t);
                if s.pick_mode == PickMode::ColorImage && w < 8 && h < 8 {
                    drag_rect = s.color_hover_rect;
                    if let Some((hl, ht, hr, hb)) = drag_rect {
                        title = format!(
                            "Click to capture {}×{}  ·  or drag a box  ·  Esc to cancel",
                            hr - hl,
                            hb - ht
                        );
                    }
                } else {
                    title = format!("{w}×{h}  ·  release to capture, Esc to cancel");
                    drag_rect = Some((l, t, r, b));
                }
            } else if s.pick_mode == PickMode::ColorImage {
                drag_rect = s.color_hover_rect;
                if let Some((hl, ht, hr, hb)) = drag_rect {
                    title = format!(
                        "Click to capture {}×{}  ·  or drag a box  ·  Esc to cancel",
                        hr - hl,
                        hb - ht
                    );
                }
            }
        }
        o.update(&title, &spots, drag_rect);
    }
}

pub(crate) struct PickCleanup {
    overlay: Option<overlay::PickOverlay>,
    restore_hud: bool,
    show_main: bool,
    unminimize_main: bool,
}

impl PickCleanup {
    /// Runs Win32/Slint window teardown & restore AFTER any `RefCell<UiState>` borrow is dropped.
    pub(crate) fn finish(self, u: &MainWindow, st: &RefCell<UiState>) {
        drop(self.overlay);
        if self.restore_hud {
            let hud_clone = st.borrow().hud.as_ref().map(|h| h.as_weak());
            if let Some(hw) = hud_clone {
                if let Some(h) = hw.upgrade() {
                    let _ = h.show();
                }
            }
        }
        if self.show_main {
            let _ = u.show();
            win32_input::set_own_windows_transitions_disabled(false);
        } else if self.unminimize_main {
            u.window().set_minimized(false);
            let _ = u.show();
        }
    }
}

pub(crate) fn take_pick_cleanup(s: &mut UiState) -> PickCleanup {
    s.pick_mode = PickMode::None;
    s.pick_armed = false;
    s.pick_r_armed = false;
    s.color_area_first = None;
    s.color_drag_cur = None;
    s.color_hover_pt = None;
    s.color_hover_rect = None;
    let overlay = s.pick_overlay.take();
    s.color_snapshot.take();
    let restore_hud = std::mem::replace(&mut s.pick_hid_hud, false);
    let show_main = std::mem::replace(&mut s.pick_hid_main, false);
    let unminimize_main = std::mem::replace(&mut s.pick_minimized, false);
    PickCleanup {
        overlay,
        restore_hud,
        show_main,
        unminimize_main,
    }
}

pub(crate) fn end_pick(u: &MainWindow, s: &mut UiState) {
    let c = take_pick_cleanup(s);
    drop(c.overlay);
    if c.restore_hud {
        if let Some(h) = s.hud.as_ref() {
            let _ = h.show();
        }
    }
    if c.show_main {
        let _ = u.show();
        win32_input::set_own_windows_transitions_disabled(false);
    } else if c.unminimize_main {
        u.window().set_minimized(false);
        let _ = u.show();
    }
}

pub(crate) fn sync_live(ui: &MainWindow, eng: &Engine, st: &UiState) {
    let live = eng.live_stats();
    let cfg = eng.config.lock().unwrap().clone();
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
            ui.set_bench_status_text(format!("Testing your CPU ({:.1}s left)", rem).into());
        }
    }

    let click_countdown = live.state == STATE_COUNTDOWN && !live.countdown_is_macro;
    let click_active = matches!(live.state, STATE_CLICKING | STATE_BURST) || click_countdown;
    ui.set_clicker_running(click_active);
    ui.set_clicker_cta_label(if click_active { "Stop" } else { "Start" }.into());

    let watching = live.state == STATE_WATCHING;
    ui.set_is_watching(watching);
    if watching {
        let hits = eng.color_hits.load(Ordering::Relaxed);
        ui.set_color_footer_sub(format!("Watching · {hits} {}", if hits == 1 { "match" } else { "matches" }).into());
    } else {
        let hits = eng.color_hits.load(Ordering::Relaxed);
        if hits > 0 {
            ui.set_color_footer_sub(format!("Stopped · {hits} {}", if hits == 1 { "match" } else { "matches" }).into());
        } else {
            ui.set_color_footer_sub("Ready".into());
        }
    }

    let top_stats = if click_countdown {
        format!("Starting in {} s", live.countdown_sec)
    } else {
        format!("{} clicks, {:.1}/s", live.click_count, live.actual_cps)
    };
    ui.set_clicker_footer_top(top_stats.into());

    // Clicker footer: live status, or the exact reason Start is disabled.
    let cl = &cfg.clicker;
    let eff = cl.effective_cps();
    let tgt_name = match cl.target_mode {
        2 => format!("{} spots", cl.multi_points.len()),
        1 => format!("One spot ({}, {})", cl.fixed_x, cl.fixed_y),
        _ => "At mouse".to_string(),
    };
    let details = format!(
        "{} click · {}/s · {}",
        ["Left", "Right", "Middle"][cl.button.min(2) as usize],
        format_cps_value(eff),
        tgt_name
    );
    let click_block = clicker_start_block_reason(&cfg);
    let hk_clicker = format_hotkey(
        cfg.hotkeys.clicker_toggle.vk,
        cfg.hotkeys.clicker_toggle.modifiers,
    );
    let click_sub = if live.state == STATE_COUNTDOWN && live.countdown_is_macro {
        format!("Macro starts in {} s", live.countdown_sec)
    } else {
        match live.state {
            STATE_COUNTDOWN => format!(
                "Starting in {} s · press {} to cancel",
                live.countdown_sec, hk_clicker
            ),
            STATE_CLICKING | STATE_BURST => format!("Clicking · {details}"),
            STATE_PLAYING => "Macro is playing".to_string(),
            STATE_RECORDING => "Macro is recording".to_string(),
            STATE_WATCHING => "Trigger is watching".to_string(),
            _ => match &click_block {
                Some(reason) => reason.clone(),
                None => format!("Ready · {details}"),
            },
        }
    };
    ui.set_clicker_footer_sub(click_sub.into());
    ui.set_clicker_cta_disabled(click_block.is_some());

    let rec = live.state == STATE_RECORDING;
    let macro_counting = live.state == STATE_COUNTDOWN && live.countdown_is_macro;
    let play = live.state == STATE_PLAYING || macro_counting;
    ui.set_macro_recording(rec);
    ui.set_macro_playing(play);
    ui.set_macro_rec_label(if rec { "Stop" } else { "Record" }.into());
    ui.set_macro_play_label(if play { "Stop" } else { "Play" }.into());

    // Macro footer: live playback/recording status. Base text comes from sync_all.
    let hk_play = format_hotkey(cfg.hotkeys.macro_play.vk, cfg.hotkeys.macro_play.modifiers);
    let hk_record = format_hotkey(
        cfg.hotkeys.macro_record.vk,
        cfg.hotkeys.macro_record.modifiers,
    );
    if macro_counting {
        ui.set_macro_footer_top(format!("Starting in {} s", live.countdown_sec).into());
        ui.set_macro_footer_sub(format!("Press {} to cancel", hk_play).into());
    } else if rec {
        let n = eng.macro_doc.lock().map(|d| d.steps.len()).unwrap_or(0);
        ui.set_macro_footer_top(
            format!("Recording · {n} {}", if n == 1 { "step" } else { "steps" }).into(),
        );
        ui.set_macro_footer_sub(format!("Press {} or Stop to finish", hk_record).into());
    } else if live.state == STATE_PLAYING {
        let (total, current) = eng
            .macro_doc
            .lock()
            .map(|d| {
                let total = d.steps.len().max(1);
                let cur = ((live.current_macro_step + 1).max(1) as usize).min(total);
                (total, cur)
            })
            .unwrap_or((1, 1));
        ui.set_macro_footer_top(format!("Playing step {current} of {total}").into());
        ui.set_macro_footer_sub(format!("Press {} to stop", hk_play).into());
    }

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

pub(crate) fn apply_hud_layout(hud: &FloatingBarWindow, cfg: &types::HudConfig) {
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

pub(crate) fn ensure_hud(ui_weak: slint::Weak<MainWindow>, eng: Arc<Engine>, st: &mut UiState, show: bool) {
    if show {
        if st.hud.is_none() {
            if let Ok(hud) = FloatingBarWindow::new() {
                let uw_clk = ui_weak.clone();
                hud.on_toggle_clicker(move || {
                    if let Some(m) = uw_clk.upgrade() {
                        m.invoke_toggle_clicker();
                    }
                });
                let uw_play = ui_weak.clone();
                hud.on_toggle_play(move || {
                    if let Some(m) = uw_play.upgrade() {
                        m.invoke_toggle_macro_play();
                    }
                });
                let e2 = eng.clone();
                hud.on_toggle_record(move || e2.toggle_macro_record());
                let uw = ui_weak.clone();
                hud.on_open_main(move || {
                    sfx::play(sfx::Sound::Tap);
                    if let Some(m) = uw.upgrade() {
                        m.window().set_minimized(false);
                        if m.global::<Fx>().get_on() {
                            m.set_win_reveal(0.0);
                            let uw2 = uw.clone();
                            Timer::single_shot(Duration::from_millis(20), move || {
                                if let Some(m2) = uw2.upgrade() {
                                    m2.set_win_reveal(1.0);
                                }
                            });
                        } else {
                            m.set_win_reveal(1.0);
                        }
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
                let (hud_cfg, fx_on) = {
                    let c = eng.config.lock().unwrap();
                    (c.hud, c.safety.effects)
                };
                hud.global::<Fx>().set_on(fx_on);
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
            let (hud_cfg, fx_on) = {
                let c = eng.config.lock().unwrap();
                (c.hud, c.safety.effects)
            };
            h.global::<Fx>().set_on(fx_on);
            apply_hud_layout(h, &hud_cfg);
            let _ = h.show();
            apply_rounded_corners_to_own_windows();
        }
    } else if let Some(h) = st.hud.take() {
        let _ = h.hide();
        drop(h);
    }
}

