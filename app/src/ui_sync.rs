use crate::types::{format_cps_value, format_interval_ms};
use crate::*;

pub(crate) fn show_toast(ui: &MainWindow, st: &mut UiState, msg: impl Into<String>) {
    ui.set_toast_text(SharedString::from(msg.into()));
    st.toast_until = Some(Instant::now() + Duration::from_millis(2600));
}

/// Content used to tell whether the loaded macro differs from its saved copy.
/// Hotkeys and floating bar layout are global settings and are not part of a macro.
pub(crate) fn macro_signature(doc: &crate::types::MacroDoc) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.name.trim().hash(&mut h);
    doc.steps.len().hash(&mut h);
    for s in &doc.steps {
        s.step_type.hash(&mut h);
        s.enabled.hash(&mut h);
        s.delay_ms.hash(&mut h);
        s.max_delay_ms.hash(&mut h);
        s.button.hash(&mut h);
        s.x.hash(&mut h);
        s.y.hash(&mut h);
        s.scroll_delta.hash(&mut h);
        s.vk_code.hash(&mut h);
        s.modifiers.hash(&mut h);
        s.text.hash(&mut h);
        s.hold_ms.hash(&mut h);
        s.delay_after_ms.hash(&mut h);
        s.repeat_count.hash(&mut h);
        s.name.hash(&mut h);
    }
    let pb = &doc.playback;
    pb.repeat_mode.hash(&mut h);
    pb.loop_count.hash(&mut h);
    pb.duration_sec.hash(&mut h);
    pb.speed_multiplier.to_bits().hash(&mut h);
    pb.default_step_delay_ms.hash(&mut h);
    pb.default_key_hold_ms.hash(&mut h);
    pb.loop_delay_ms.hash(&mut h);
    pb.min_safety_delay_ms.hash(&mut h);
    pb.humanize.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Why the Start button cannot run the clicker right now (None = it can run).
pub(crate) fn clicker_start_block_reason(cfg: &crate::types::AppConfig) -> Option<String> {
    let c = &cfg.clicker;
    if c.trigger_mode == 1 {
        let hk = format_hotkey(
            cfg.hotkeys.clicker_toggle.vk,
            cfg.hotkeys.clicker_toggle.modifiers,
        );
        return Some(i18n::tf("clicker_block_hold", &[&hk]));
    }
    let multi_on = cfg.plugins.is_enabled(plugins::PLUGIN_MULTI_SPOT);
    let target_mode = if c.target_mode == 2 && !multi_on {
        0
    } else {
        c.target_mode
    };
    if target_mode == 2 && c.multi_points.is_empty() {
        return Some(i18n::t("clicker_block_multi").to_string());
    }
    if cfg.safety.background_window_mode && cfg.safety.target_hwnd == 0 {
        return Some(i18n::t("clicker_block_bg_window").to_string());
    }
    None
}

pub(crate) fn sync_all(ui: &MainWindow, eng: &Engine, st: &UiState, update_text_fields: bool) {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static LAST_MODEL_HASHES: RefCell<[Option<u64>; 5]> = const { RefCell::new([None; 5]) };
    }
    let model_changed = |slot: usize, h: u64| -> bool {
        LAST_MODEL_HASHES.with(|cell| {
            let mut arr = cell.borrow_mut();
            if arr[slot] == Some(h) {
                false
            } else {
                arr[slot] = Some(h);
                true
            }
        })
    };
    let locale_code = i18n::current_meta().code;

    let cfg = eng.config.lock().unwrap().clone();
    let doc = eng.macro_doc.lock().unwrap().clone();
    let live = eng.live_stats();

    ui.set_hud_enabled(cfg.safety.hud_enabled);
    ui.set_update_notify_enabled(cfg.safety.update_notifications);
    ui.set_whats_new_after_update(cfg.safety.show_whats_new_after_update);
    ui.set_windows_app_registered(cfg.safety.windows_app_registered);
    // Trigger sync
    if cfg.plugins.is_enabled(plugins::PLUGIN_SCREEN_TRIGGER) {
        let col = &cfg.color;
        ui.set_color_search_scope(col.search_scope.min(1) as i32);
        if let Ok(tmpl_guard) = eng.color_template.lock() {
            if let Some(ref tmpl) = *tmpl_guard {
                ui.set_color_image_captured(true);
                // Converting the template to RGBA and uploading a Slint image is
                // costly, so only redo it when the captured template changed.
                let preview_changed = {
                    let cached = st.preview_tmpl.borrow();
                    !cached
                        .as_ref()
                        .is_some_and(|old| Arc::ptr_eq(old, tmpl))
                };
                if preview_changed {
                    let rgba = tmpl.to_rgba8();
                    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &rgba,
                        tmpl.w as u32,
                        tmpl.h as u32,
                    );
                    ui.set_color_image_preview(slint::Image::from_rgba8(buf));
                    *st.preview_tmpl.borrow_mut() = Some(Arc::clone(tmpl));
                }
                ui.set_color_image_text(
                    i18n::tf("trigger_captured", &[&tmpl.w.to_string(), &tmpl.h.to_string()]).into(),
                );
                ui.set_color_image_sub(i18n::t("trigger_captured_sub").into());
            } else {
                *st.preview_tmpl.borrow_mut() = None;
                ui.set_color_image_captured(false);
                ui.set_color_image_text(i18n::t("trigger_no_image").into());
                ui.set_color_image_sub(i18n::t("trigger_no_image_sub").into());
            }
        }
        ui.set_color_area_text(
            if col.area_picked {
                i18n::tf(
                    "trigger_area_val",
                    &[
                        &col.area_w.to_string(),
                        &col.area_h.to_string(),
                        &col.area_x.to_string(),
                        &col.area_y.to_string(),
                    ],
                )
            } else {
                i18n::t("trigger_no_area").to_string()
            }
            .into(),
        );
        ui.set_color_tol_preset(col.tolerance_preset.min(2) as i32);
        ui.set_color_action(col.action.min(1) as i32);
        let (macro_label, is_current_macro) = match col.macro_target_kind {
            1 if !col.macro_target_name.trim().is_empty() => (
                i18n::tf("trigger_saved_macro", &[&col.macro_target_name]),
                false,
            ),
            2 if !col.macro_target_name.trim().is_empty() => {
                let fname = std::path::Path::new(&col.macro_target_name)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&col.macro_target_name);
                (i18n::tf("trigger_file_macro", &[fname]), false)
            }
            _ => (i18n::t("trigger_current_macro").to_string(), true),
        };
        ui.set_color_macro_label(macro_label.into());
        ui.set_color_macro_is_current(is_current_macro);
        ui.set_color_button(col.button.min(2) as i32);
        ui.set_color_after_match(if col.stop_after_match { 1 } else { 0 });
        if update_text_fields {
            ui.set_color_cooldown_text(col.cooldown_ms.to_string().into());
        }
        ui.set_hk_color(format_hotkey(cfg.hotkeys.color_toggle.vk, cfg.hotkeys.color_toggle.modifiers).into());
    }

    sync_update_ui(ui, st);

    // Smooth Speed Test
    let bench = *eng.bench.lock().unwrap();
    ui.set_bench_running(bench.running);
    if bench.running {
        let rem = format!("{:.1}", bench.live_remaining_sec());
        ui.set_bench_btn_label(format!("{rem}s...").into());
        ui.set_bench_status_text(i18n::tf("clicker_bench_testing", &[&rem]).into());
        ui.set_bench_rec_cps(0);
        ui.set_bench_apply_label("".into());
    } else if bench.done {
        let rec_s = format!("{:.0}", bench.recommended_cps);
        ui.set_bench_btn_label(i18n::t("clicker_bench_run").into());
        ui.set_bench_status_text(i18n::tf("clicker_bench_result", &[&rec_s]).into());
        ui.set_bench_rec_cps(bench.recommended_cps as i32);
        ui.set_bench_apply_label(i18n::tf("clicker_bench_use", &[&rec_s]).into());
    } else {
        ui.set_bench_btn_label(i18n::t("clicker_bench_run").into());
        ui.set_bench_status_text(i18n::t("clicker_bench_idle").into());
        ui.set_bench_rec_cps(0);
        ui.set_bench_apply_label("".into());
    }

    // Clicker
    let cl = &cfg.clicker;
    let humanize_on = cl.humanize && cfg.plugins.is_enabled(crate::plugins::PLUGIN_HUMANIZE);
    let eff = cl.effective_cps();
    ui.set_hero_cps(format_cps_value(eff).into());
    ui.set_hero_sub(
        i18n::tf(
            "clicker_hero_sub",
            &[
                &format_interval_ms(eff),
                if humanize_on {
                    i18n::t("clicker_natural_pace")
                } else {
                    i18n::t("clicker_steady")
                },
            ],
        )
        .into(),
    );

    if update_text_fields {
        ui.set_cps_text(format_cps_value(cl.cps).into());
        ui.set_interval_ms_text(format_interval_ms(cl.cps).into());
        ui.set_speed_cap_text(
            if cl.speed_cap_cps > 0.0 {
                format_cps_value(cl.speed_cap_cps)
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
    let multi_on = cfg.plugins.is_enabled(plugins::PLUGIN_MULTI_SPOT);
    let eff_target_mode = if cl.target_mode == 2 && !multi_on {
        0
    } else {
        cl.target_mode
    };
    ui.set_click_target_mode(eff_target_mode.min(2) as i32);
    ui.set_click_trig_mode(cl.trigger_mode.min(2) as i32);
    ui.set_click_humanize(humanize_on);

    let mut mp_hasher = std::collections::hash_map::DefaultHasher::new();
    multi_on.hash(&mut mp_hasher);
    if multi_on {
        cl.multi_points.len().hash(&mut mp_hasher);
        for &(x, y) in &cl.multi_points {
            x.hash(&mut mp_hasher);
            y.hash(&mut mp_hasher);
        }
        if model_changed(0, mp_hasher.finish()) {
            let pts: Vec<MultiPointItem> = cl
                .multi_points
                .iter()
                .enumerate()
                .map(|(i, (x, y))| MultiPointItem {
                    label: format!("#{} {x},{y}", i + 1).into(),
                })
                .collect();
            ui.set_multi_points(ModelRc::new(VecModel::from(pts)));
        }
        let mp_len = cl.multi_points.len();
        ui.set_multi_points_label(
            i18n::tf(
                "clicker_spots_count",
                &[
                    &mp_len.to_string(),
                    if mp_len == 1 {
                        i18n::t("common_spot_one")
                    } else {
                        i18n::t("common_spot_many")
                    },
                ],
            )
            .into(),
        );
    } else if model_changed(0, mp_hasher.finish()) {
        ui.set_multi_points(ModelRc::default());
        ui.set_multi_points_label("".into());
    }

    ui.set_clicker_cta_disabled(clicker_start_block_reason(&cfg).is_some());

    // Macro
    let pb = &doc.playback;
    let (cycle_ms, segs) = compute_macro_cycle_ms(&doc);
    let dur_str = if cycle_ms >= 1000 {
        format!("{:.1}s", cycle_ms as f64 / 1000.0)
    } else {
        format!("{cycle_ms} ms")
    };
    ui.set_macro_header_meta(
        i18n::tf(
            "macro_header_meta",
            &[
                &doc.steps.len().to_string(),
                if doc.steps.len() == 1 {
                    i18n::t("common_step_one")
                } else {
                    i18n::t("common_step_many")
                },
                &dur_str,
            ],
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

    let mut tl_hasher = std::collections::hash_map::DefaultHasher::new();
    segs.len().hash(&mut tl_hasher);
    for &(k, ms) in &segs {
        k.hash(&mut tl_hasher);
        ms.max(1.0).to_bits().hash(&mut tl_hasher);
    }
    if model_changed(1, tl_hasher.finish()) {
        let tl: Vec<TimelineSegItem> = segs
            .into_iter()
            .map(|(k, ms)| TimelineSegItem {
                kind: k as i32,
                weight: ms.max(1.0),
            })
            .collect();
        ui.set_timeline_segs(ModelRc::new(VecModel::from(tl)));
    }

    let mut ms_hasher = std::collections::hash_map::DefaultHasher::new();
    locale_code.hash(&mut ms_hasher);
    doc.steps.len().hash(&mut ms_hasher);
    st.selected_step.hash(&mut ms_hasher);
    let is_playing_now = live.state == STATE_PLAYING;
    is_playing_now.hash(&mut ms_hasher);
    if is_playing_now {
        live.current_macro_step.hash(&mut ms_hasher);
    }
    for s in &doc.steps {
        s.enabled.hash(&mut ms_hasher);
        s.step_type.hash(&mut ms_hasher);
        s.delay_ms.hash(&mut ms_hasher);
        s.max_delay_ms.hash(&mut ms_hasher);
        s.name.hash(&mut ms_hasher);
        s.button.hash(&mut ms_hasher);
        s.x.hash(&mut ms_hasher);
        s.y.hash(&mut ms_hasher);
        s.vk_code.hash(&mut ms_hasher);
        s.modifiers.hash(&mut ms_hasher);
        s.text.hash(&mut ms_hasher);
        s.scroll_delta.hash(&mut ms_hasher);
        s.repeat_count.hash(&mut ms_hasher);
    }
    if model_changed(2, ms_hasher.finish()) {
        let rows: Vec<StepRow> = doc
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let desc = match s.step_type {
                    0 if s.max_delay_ms > s.delay_ms => i18n::tf(
                        "macro_step_wait_range",
                        &[&s.delay_ms.to_string(), &s.max_delay_ms.to_string()],
                    ),
                    0 => i18n::tf("macro_step_wait", &[&s.delay_ms.to_string()]),
                    1 if !s.name.is_empty() => i18n::tf("macro_step_click_named", &[&s.name]),
                    1 => {
                        let btn_key = match s.button.min(2) {
                            1 => "macro_step_right_click",
                            2 => "macro_step_middle_click",
                            _ => "macro_step_left_click",
                        };
                        i18n::tf(
                            "macro_step_click_at",
                            &[i18n::t(btn_key), &s.x.to_string(), &s.y.to_string()],
                        )
                    }
                    2 => i18n::tf("macro_step_press", &[&format_hotkey(s.vk_code, s.modifiers)]),
                    3 => i18n::tf("macro_step_type", &[&s.text]),
                    4 => i18n::tf("macro_step_scroll", &[&s.scroll_delta.to_string()]),
                    _ => i18n::t("macro_step_generic").into(),
                };
                let meta = if s.step_type == 0 {
                    String::new()
                } else {
                    let mut m = Vec::new();
                    if s.repeat_count > 1 {
                        m.push(format!("×{}", s.repeat_count));
                    }
                    m.join(" ")
                };
                StepRow {
                    enabled: s.enabled,
                    step_kind: s.step_type as i32,
                    index_label: format!("{}", i + 1).into(),
                    desc: desc.into(),
                    meta: meta.into(),
                    selected: st.selected_step == Some(i),
                    playing: is_playing_now && live.current_macro_step == i as i32,
                }
            })
            .collect();
        ui.set_macro_steps(ModelRc::new(VecModel::from(rows)));
    }

    if let Some(idx) = st.selected_step.filter(|&i| i < doc.steps.len()) {
        let s = &doc.steps[idx];
        ui.set_inspector_open(true);
        ui.set_insp_title(i18n::tf("macro_step_title", &[&(idx + 1).to_string()]).into());
        ui.set_insp_type(s.step_type as i32);
        ui.set_insp_key_label(format_hotkey(s.vk_code, s.modifiers).into());
        ui.set_insp_key_listening(st.rebind_step_key);
        let btn_lbl = match s.button.min(2) {
            1 => i18n::t("common_right"),
            2 => i18n::t("common_mid"),
            _ => i18n::t("common_left"),
        };
        ui.set_insp_btn_label(btn_lbl.into());
        let hold_ph = pb.default_key_hold_ms.to_string();
        ui.set_insp_hold_placeholder(hold_ph.as_str().into());
        ui.set_insp_hold_auto_label(i18n::tf("macro_insp_auto_hold", &[&hold_ph]).into());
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
        i18n::tf(
            "macro_footer_top",
            &[
                &doc.steps.len().to_string(),
                if doc.steps.len() == 1 {
                    i18n::t("common_step_one")
                } else {
                    i18n::t("common_step_many")
                },
                &dur_str,
            ],
        )
        .into(),
    );
    ui.set_macro_footer_sub(
        if !enabled_any {
            if doc.steps.is_empty() {
                i18n::t("macro_footer_empty").to_string()
            } else {
                i18n::t("macro_footer_none_enabled").to_string()
            }
        } else {
            i18n::tf(
                "macro_footer_timing",
                &[
                    &pb.default_step_delay_ms.to_string(),
                    &pb.default_key_hold_ms.to_string(),
                    &pb.loop_delay_ms.to_string(),
                ],
            )
        }
        .into(),
    );

    let hk_rec_str = format_hotkey(
        cfg.hotkeys.macro_record.vk,
        cfg.hotkeys.macro_record.modifiers,
    );
    ui.set_macro_empty_title(i18n::tf("macro_empty_title", &[&hk_rec_str]).into());

    // Settings
    let cur_lang = i18n::current_meta();
    ui.set_current_lang_flag(cur_lang.flag_emoji.into());
    ui.set_current_lang_flag_icon(i18n::flags::flag_image(cur_lang.code));
    ui.set_current_lang_name(
        if cur_lang.native_name == cur_lang.english_name {
            cur_lang.native_name.to_string()
        } else {
            format!("{} ({})", cur_lang.native_name, cur_lang.english_name)
        }
        .into(),
    );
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
        i18n::t("settings_any_window").into()
    } else {
        cfg.safety.target_title.clone().into()
    });
    ui.set_bg_mode(cfg.safety.background_window_mode);
    let mut sm_hasher = std::collections::hash_map::DefaultHasher::new();
    locale_code.hash(&mut sm_hasher);
    st.saved_macros.len().hash(&mut sm_hasher);
    for (n, step_count, _key) in &st.saved_macros {
        n.hash(&mut sm_hasher);
        step_count.hash(&mut sm_hasher);
        (doc.name == *n).hash(&mut sm_hasher);
    }
    let sm_changed = model_changed(3, sm_hasher.finish());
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
    ui.set_macro_update_btn_label(
        i18n::tf("macro_update_btn", &[&doc.name]).into(),
    );
    ui.set_macro_pending_load(match st.pending_macro_load {
        Some((idx, until)) if Instant::now() < until => idx,
        _ => -2,
    });
    let preset_lbl = if macro_is_saved {
        if macro_edited {
            i18n::tf("macro_preset_edited", &[&doc.name])
        } else {
            doc.name.clone()
        }
    } else if doc.steps.is_empty() {
        String::new()
    } else {
        i18n::t("macro_preset_unsaved").to_string()
    };
    ui.set_active_preset_label(preset_lbl.into());
    if sm_changed {
        let saved: Vec<SavedMacroItem> = st
            .saved_macros
            .iter()
            .map(|(n, step_count, _key)| SavedMacroItem {
                name: n.clone().into(),
                meta: format!(
                    "{step_count} {}",
                    if *step_count == 1 {
                        i18n::t("common_step_one")
                    } else {
                        i18n::t("common_step_many")
                    }
                )
                .into(),
                active: doc.name == *n,
            })
            .collect();
        ui.set_saved_macros(ModelRc::new(VecModel::from(saved)));
    }
    if cfg.plugins.is_enabled(plugins::PLUGIN_FLOATING_BAR) {
        ui.set_hud_show_status(cfg.hud.show_status);
        ui.set_hud_show_clicks(cfg.hud.show_clicks);
        ui.set_hud_show_cps(cfg.hud.show_cps);
        ui.set_hud_show_clicker_btn(cfg.hud.show_clicker_btn);
        ui.set_hud_show_play_btn(cfg.hud.show_play_btn);
        ui.set_hud_show_rec_btn(cfg.hud.show_rec_btn);
        ui.set_hud_show_open_btn(cfg.hud.show_open_btn);
    }

    let p_count = cfg.plugins.enabled_count();
    ui.set_plugins_enabled_count(p_count as i32);
    ui.set_plugins_status_text(crate::plugins::plugin_status_text(p_count).into());
    // Skip building plugin cards & scanning plugin cache dirs unless Plugins tab is active.
    if ui.get_active_tab() == crate::plugins::TAB_PLUGINS {
        let p_query = ui.get_plugin_search_text().to_string();
        let p_filter = ui.get_plugin_filter();
        let plugin_items: Vec<PluginItem> = crate::plugins::build_plugin_items(&cfg.plugins, &p_query)
            .into_iter()
            .filter(|it| match p_filter {
                1 => it.enabled,
                2 => !it.enabled,
                _ => true,
            })
            .collect();
    let mut pl_hasher = std::collections::hash_map::DefaultHasher::new();
    use slint::Model;
    plugin_items.len().hash(&mut pl_hasher);
    for item in &plugin_items {
        item.id.as_str().hash(&mut pl_hasher);
        item.name.as_str().hash(&mut pl_hasher);
        item.desc.as_str().hash(&mut pl_hasher);
        item.icon_kind.hash(&mut pl_hasher);
        item.enabled.hash(&mut pl_hasher);
        let sc = item.settings.row_count();
        sc.hash(&mut pl_hasher);
        for si in 0..sc {
            if let Some(s) = item.settings.row_data(si) {
                s.key.as_str().hash(&mut pl_hasher);
                s.label.as_str().hash(&mut pl_hasher);
                s.kind.hash(&mut pl_hasher);
                s.value.as_str().hash(&mut pl_hasher);
                s.placeholder.as_str().hash(&mut pl_hasher);
                s.action_label.as_str().hash(&mut pl_hasher);
            }
        }
    }
    if model_changed(4, pl_hasher.finish()) {
        ui.set_plugins(ModelRc::new(VecModel::from(plugin_items)));
    }
    }

    if let Some(hud) = st.hud.as_ref() {
        hud.global::<Fx>().set_on(cfg.safety.effects);
        apply_hud_layout(hud, &cfg.hud, false);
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

    let (bench_running, bench_rem) = eng
        .bench
        .lock()
        .map(|b| (b.running, if b.running { b.live_remaining_sec() } else { 0.0 }))
        .unwrap_or((false, 0.0));
    invalidate_live_cache();
    sync_live(ui, eng, st, bench_running, bench_rem);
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
    ui.set_update_busy(st.update_checking || st.update_downloading);
    ui.set_update_confirm_armed(armed);
    let status_text = st
        .update_status
        .as_deref()
        .unwrap_or_else(|| i18n::t("update_status_up_to_date"));
    ui.set_update_status_text(status_text.into());
    let btn_label = if st.update_downloading {
        i18n::t("update_btn_downloading").to_string()
    } else if st.update_checking {
        i18n::t("update_btn_checking").to_string()
    } else if armed {
        i18n::t("update_btn_confirm").to_string()
    } else if let Some(info) = st.update_available.as_ref() {
        i18n::tf("update_btn_install", &[&info.tag])
    } else {
        i18n::t("update_btn_check").to_string()
    };
    ui.set_update_btn_label(btn_label.into());

    let notes = st
        .update_available
        .as_ref()
        .map(|r| r.changelog.clone())
        .unwrap_or_else(updater::current_version_changelog);
    let heading = if has_upd {
        i18n::tf("update_heading_before", &[&notes.version])
    } else {
        i18n::tf("update_heading_current", &[&notes.version])
    };
    ui.set_changelog_heading(heading.into());
    ui.set_whats_new_version(notes.version.clone().into());
    let detail_mode = ui.get_changelog_detail_mode();
    let notes_version = notes.version;
    let list = if detail_mode == 1 {
        notes.advanced
    } else {
        notes.simple
    };
    let list_len = list.len();
    let locale_code = i18n::current_code().to_string();
    thread_local! {
        static LAST_CHANGELOG: RefCell<Option<(String, String, i32, usize)>> = const { RefCell::new(None) };
    }
    let needs_rebuild = LAST_CHANGELOG.with(|cell| {
        let key = (locale_code.clone(), notes_version.clone(), detail_mode, list_len);
        let mut guard = cell.borrow_mut();
        if guard.as_ref() == Some(&key) {
            false
        } else {
            *guard = Some(key);
            true
        }
    });
    if !needs_rebuild {
        return;
    }
    let mut current_sec = 2i32;
    let items: Vec<ChangelogItem> = updater::grouped_rows(&list)
        .into_iter()
        .map(|(kind, label, detail)| {
            if kind == 0 {
                current_sec = match label.as_str() {
                    "New" => 1,
                    "Fixed" => 3,
                    _ => 2,
                };
                let loc = match current_sec {
                    1 => i18n::t("update_sec_new"),
                    3 => i18n::t("update_sec_fixed"),
                    _ => i18n::t("update_sec_improved"),
                };
                ChangelogItem {
                    kind,
                    section_kind: current_sec,
                    label: loc.into(),
                    detail: detail.into(),
                }
            } else {
                ChangelogItem {
                    kind,
                    section_kind: current_sec,
                    label: label.into(),
                    detail: detail.into(),
                }
            }
        })
        .collect();
    ui.set_changelog_items(ModelRc::new(VecModel::from(items)));
}

/// Overlay banner line and the spots to mark for a pick mode.
pub(crate) fn pick_overlay_content(e: &Engine, mode: PickMode, placed: usize) -> (String, Vec<(i32, i32)>) {
    let c = e.config.lock().unwrap();
    match mode {
        PickMode::FixedClick if c.clicker.target_mode == 1 => (
            i18n::t("pick_fixed_set").into(),
            vec![(c.clicker.fixed_x, c.clicker.fixed_y)],
        ),
        PickMode::FixedClick => (i18n::t("pick_fixed_empty").into(), vec![]),
        PickMode::MultiClick => {
            let n = c.clicker.multi_points.len();
            let line = if n == 0 {
                i18n::t("pick_multi_empty").to_string()
            } else {
                let unit = if n == 1 {
                    i18n::t("common_spot_one")
                } else {
                    i18n::t("common_spot_many")
                };
                i18n::tf("pick_multi_set", &[&n.to_string(), unit])
            };
            (line, c.clicker.multi_points.clone())
        }
        PickMode::MacroClick if placed > 0 => {
            let unit = if placed == 1 {
                i18n::t("common_click")
            } else {
                i18n::t("common_clicks")
            };
            (i18n::tf("pick_macro_set", &[&placed.to_string(), unit]), vec![])
        }
        PickMode::MacroClick => (i18n::t("pick_macro_empty").into(), vec![]),
        PickMode::ColorArea => (i18n::t("pick_color_area").into(), vec![]),
        PickMode::ColorImage => (i18n::t("pick_color_image").into(), vec![]),
        _ => (i18n::t("pick_default").into(), vec![]),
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
    // A running clicker, macro, or color watcher injects input that the picker
    // would read as real user clicks; stop everything before picking.
    e.stop_all();
    // Every picker also cancels key capture/rebind so typed keys cannot edit macro steps.
    crate::callbacks_macro::cancel_capture(s, e);
    s.capture_gen = s.capture_gen.wrapping_add(1);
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
        let selected_spot = if s.pick_mode == PickMode::MultiClick && s.dragging_spot.is_none() {
            s.selected_spot
        } else {
            None
        };
        o.update_with_spot_bar(&title, &spots, drag_rect, selected_spot);
    }
}

pub(crate) struct PickCleanup {
    overlay: Option<overlay::PickOverlay>,
    spot_gear: Option<SpotGearWindow>,
    restore_hud: bool,
    show_main: bool,
    unminimize_main: bool,
}

impl PickCleanup {
    /// Runs Win32/Slint window teardown & restore AFTER any `RefCell<UiState>` borrow is dropped.
    pub(crate) fn finish(self, u: &MainWindow, st: &RefCell<UiState>) {
        if let Some(sg) = self.spot_gear {
            let _ = sg.hide();
        }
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
    s.capture_gen = s.capture_gen.wrapping_add(1);
    s.pick_mode = PickMode::None;
    s.pick_armed = false;
    s.pick_r_armed = false;
    s.color_area_first = None;
    s.color_drag_cur = None;
    s.color_hover_pt = None;
    s.color_hover_rect = None;
    s.selected_spot = None;
    s.dragging_spot = None;
    let spot_gear = s.spot_gear.take();
    let overlay = s.pick_overlay.take();
    s.color_snapshot.take();
    let restore_hud = std::mem::replace(&mut s.pick_hid_hud, false);
    let show_main = std::mem::replace(&mut s.pick_hid_main, false);
    let unminimize_main = std::mem::replace(&mut s.pick_minimized, false);
    PickCleanup {
        overlay,
        spot_gear,
        restore_hud,
        show_main,
        unminimize_main,
    }
}

pub(crate) fn end_pick(u: &MainWindow, s: &mut UiState) {
    let c = take_pick_cleanup(s);
    if let Some(sg) = c.spot_gear {
        let _ = sg.hide();
    }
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

#[derive(Clone, PartialEq)]
struct LiveCache {
    state: u8,
    click_count: u64,
    actual_cps_tenths: i64,
    countdown_sec: u32,
    countdown_is_macro: bool,
    current_macro_step: i32,
    macro_steps_len: usize,
    color_hits: u64,
    bench_running: bool,
    bench_tenths: i64,
    clicker_eff_bits: u64,
    clicker_button: u8,
    clicker_target_mode: u8,
    clicker_fixed_x: i32,
    clicker_fixed_y: i32,
    multi_len: usize,
    hk_click_bind: (u32, u32),
    hk_play_bind: (u32, u32),
    hk_rec_bind: (u32, u32),
    click_block: Option<String>,
    hud_present: bool,
    hud_show_clicks: bool,
    hud_show_cps: bool,
}

thread_local! {
    static LIVE_CACHE: RefCell<Option<LiveCache>> = const { RefCell::new(None) };
}

fn invalidate_live_cache() {
    LIVE_CACHE.with(|c| {
        *c.borrow_mut() = None;
    });
}

pub(crate) fn sync_live(
    ui: &MainWindow,
    eng: &Engine,
    st: &UiState,
    bench_running: bool,
    bench_rem: f32,
) {
    let live = eng.live_stats();
    let prev = st.last_live_state.replace(live.state);
    if prev != live.state {
        match (prev, live.state) {
            (_, STATE_IDLE) => sfx::play(sfx::Sound::Stop),
            (STATE_IDLE, _) => sfx::play(sfx::Sound::Start),
            _ => {}
        }
    }

    // Copy only the fields this 25 ms tick needs instead of cloning all of
    // AppConfig (which holds several Strings and Vecs) on every tick.
    let (
        clicker_eff,
        clicker_button,
        clicker_target_mode,
        clicker_fixed_x,
        clicker_fixed_y,
        multi_len,
        hk_click_bind,
        hk_play_bind,
        hk_rec_bind,
        click_block,
        hud_cfg,
        screen_trigger_on,
    ) = {
        let c = eng.config.lock().unwrap();
        let multi_on = c.plugins.is_enabled(plugins::PLUGIN_MULTI_SPOT);
        let eff_target = if c.clicker.target_mode == 2 && !multi_on {
            0
        } else {
            c.clicker.target_mode
        };
        let block = clicker_start_block_reason(&c);
        let hud = if st.hud.is_some() { Some(c.hud) } else { None };
        (
            c.clicker.effective_cps(),
            c.clicker.button,
            eff_target,
            c.clicker.fixed_x,
            c.clicker.fixed_y,
            if multi_on { c.clicker.multi_points.len() } else { 0 },
            c.hotkeys.clicker_toggle,
            c.hotkeys.macro_play,
            c.hotkeys.macro_record,
            block,
            hud,
            c.plugins.is_enabled(plugins::PLUGIN_SCREEN_TRIGGER),
        )
    };

    let color_hits = eng.color_hits.load(Ordering::Relaxed);
    let macro_steps_len = if matches!(live.state, STATE_RECORDING | STATE_PLAYING) {
        eng.macro_doc.lock().map(|d| d.steps.len()).unwrap_or(0)
    } else {
        0
    };
    let next_cache = LiveCache {
        state: live.state,
        click_count: live.click_count,
        actual_cps_tenths: (live.actual_cps * 10.0).round() as i64,
        countdown_sec: live.countdown_sec,
        countdown_is_macro: live.countdown_is_macro,
        current_macro_step: live.current_macro_step,
        macro_steps_len,
        color_hits,
        bench_running,
        bench_tenths: if bench_running {
            (bench_rem * 10.0).round() as i64
        } else {
            0
        },
        clicker_eff_bits: clicker_eff.to_bits(),
        clicker_button,
        clicker_target_mode,
        clicker_fixed_x,
        clicker_fixed_y,
        multi_len,
        hk_click_bind: (hk_click_bind.vk, hk_click_bind.modifiers),
        hk_play_bind: (hk_play_bind.vk, hk_play_bind.modifiers),
        hk_rec_bind: (hk_rec_bind.vk, hk_rec_bind.modifiers),
        click_block: click_block.clone(),
        hud_present: hud_cfg.is_some(),
        hud_show_clicks: hud_cfg.map_or(false, |h| h.show_clicks),
        hud_show_cps: hud_cfg.map_or(false, |h| h.show_cps),
    };
    let unchanged = LIVE_CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if guard.as_ref() == Some(&next_cache) {
            true
        } else {
            *guard = Some(next_cache);
            false
        }
    });
    if unchanged {
        return;
    }

    if bench_running {
        let rem = format!("{:.1}", bench_rem);
        ui.set_bench_btn_label(format!("{rem}s...").into());
        ui.set_bench_status_text(i18n::tf("clicker_bench_testing", &[&rem]).into());
    }

    let click_countdown = live.state == STATE_COUNTDOWN && !live.countdown_is_macro;
    let click_active = matches!(live.state, STATE_CLICKING | STATE_BURST) || click_countdown;
    ui.set_clicker_running(click_active);
    ui.set_clicker_cta_label(
        if click_active {
            i18n::t("common_stop")
        } else {
            i18n::t("common_start")
        }
        .into(),
    );

    if screen_trigger_on {
        let watching = live.state == STATE_WATCHING;
        ui.set_is_watching(watching);
        if watching {
            let unit = if color_hits == 1 {
                i18n::t("common_match_one")
            } else {
                i18n::t("common_match_many")
            };
            ui.set_color_footer_sub(
                i18n::tf("trigger_footer_watching", &[&color_hits.to_string(), unit]).into(),
            );
        } else if color_hits > 0 {
            let unit = if color_hits == 1 {
                i18n::t("common_match_one")
            } else {
                i18n::t("common_match_many")
            };
            ui.set_color_footer_sub(
                i18n::tf("trigger_footer_stopped", &[&color_hits.to_string(), unit]).into(),
            );
        } else {
            ui.set_color_footer_sub(i18n::t("trigger_footer_ready").into());
        }
    }

    let top_stats = if click_countdown {
        i18n::tf("clicker_footer_countdown", &[&live.countdown_sec.to_string()])
    } else {
        i18n::tf(
            "clicker_footer_stats",
            &[
                &live.click_count.to_string(),
                &format!("{:.1}", live.actual_cps),
            ],
        )
    };
    ui.set_clicker_footer_top(top_stats.into());

    // Clicker footer: live status, or the exact reason Start is disabled.
    let tgt_name = match clicker_target_mode {
        2 => i18n::tf("clicker_tgt_multi", &[&multi_len.to_string()]),
        1 => i18n::tf(
            "clicker_tgt_one_spot",
            &[&clicker_fixed_x.to_string(), &clicker_fixed_y.to_string()],
        ),
        _ => i18n::t("clicker_tgt_at_mouse").to_string(),
    };
    let btn_name = match clicker_button.min(2) {
        1 => i18n::t("common_right"),
        2 => i18n::t("common_middle"),
        _ => i18n::t("common_left"),
    };
    let details = i18n::tf(
        "clicker_footer_details",
        &[btn_name, &format_cps_value(clicker_eff), &tgt_name],
    );
    let click_sub = if live.state == STATE_COUNTDOWN && live.countdown_is_macro {
        i18n::tf(
            "clicker_footer_macro_countdown",
            &[&live.countdown_sec.to_string()],
        )
    } else {
        match live.state {
            STATE_COUNTDOWN => {
                let hk_clicker = format_hotkey(hk_click_bind.vk, hk_click_bind.modifiers);
                i18n::tf(
                    "clicker_footer_countdown_sub",
                    &[&live.countdown_sec.to_string(), &hk_clicker],
                )
            }
            STATE_CLICKING | STATE_BURST => i18n::tf("clicker_footer_clicking", &[&details]),
            STATE_PLAYING => i18n::t("clicker_status_macro_playing").to_string(),
            STATE_RECORDING => i18n::t("clicker_status_macro_recording").to_string(),
            STATE_WATCHING => i18n::t("clicker_status_trigger_watching").to_string(),
            _ => match &click_block {
                Some(reason) => reason.clone(),
                None => i18n::tf("clicker_footer_ready", &[&details]),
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
    ui.set_macro_rec_label(
        if rec {
            i18n::t("common_stop")
        } else {
            i18n::t("common_record")
        }
        .into(),
    );
    ui.set_macro_play_label(
        if play {
            i18n::t("common_stop")
        } else {
            i18n::t("common_play")
        }
        .into(),
    );

    // Macro footer: live playback/recording status. Base text comes from sync_all.
    if macro_counting {
        let hk_play = format_hotkey(hk_play_bind.vk, hk_play_bind.modifiers);
        ui.set_macro_footer_top(
            i18n::tf("clicker_footer_countdown", &[&live.countdown_sec.to_string()]).into(),
        );
        ui.set_macro_footer_sub(i18n::tf("macro_footer_countdown_sub", &[&hk_play]).into());
    } else if rec {
        let hk_record = format_hotkey(hk_rec_bind.vk, hk_rec_bind.modifiers);
        let unit = if macro_steps_len == 1 {
            i18n::t("common_step_one")
        } else {
            i18n::t("common_step_many")
        };
        ui.set_macro_footer_top(
            i18n::tf(
                "macro_footer_recording",
                &[&macro_steps_len.to_string(), unit],
            )
            .into(),
        );
        ui.set_macro_footer_sub(i18n::tf("macro_footer_recording_sub", &[&hk_record]).into());
    } else if live.state == STATE_PLAYING {
        let hk_play = format_hotkey(hk_play_bind.vk, hk_play_bind.modifiers);
        let total = macro_steps_len.max(1);
        let cur = ((live.current_macro_step + 1).max(1) as usize).min(total);
        ui.set_macro_footer_top(
            i18n::tf("macro_footer_playing", &[&cur.to_string(), &total.to_string()]).into(),
        );
        ui.set_macro_footer_sub(i18n::tf("macro_footer_playing_sub", &[&hk_play]).into());
    }

    if let (Some(hud), Some(hud_cfg)) = (st.hud.as_ref(), hud_cfg) {
        let kind = match live.state {
            STATE_CLICKING | STATE_PLAYING | STATE_BURST => 1,
            STATE_RECORDING => 2,
            STATE_COUNTDOWN => 3,
            _ => 0,
        };
        hud.set_status_kind(kind);
        let metrics = if live.state == STATE_COUNTDOWN {
            i18n::tf("clicker_footer_countdown", &[&live.countdown_sec.to_string()])
        } else if live.state == STATE_RECORDING {
            let unit = if macro_steps_len == 1 {
                i18n::t("common_step_one")
            } else {
                i18n::t("common_step_many")
            };
            i18n::tf("hud_recording", &[&macro_steps_len.to_string(), unit])
        } else if live.state == STATE_PLAYING {
            let cur = (live.current_macro_step + 1).max(1);
            i18n::tf(
                "hud_playing",
                &[&cur.to_string(), &macro_steps_len.to_string()],
            )
        } else {
            match (hud_cfg.show_clicks, hud_cfg.show_cps) {
                (true, true) => i18n::tf(
                    "clicker_footer_stats",
                    &[
                        &live.click_count.to_string(),
                        &format!("{:.1}", live.actual_cps),
                    ],
                ),
                (true, false) => format!("{} {}", live.click_count, i18n::t("common_clicks")),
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

pub(crate) fn apply_hud_layout(hud: &FloatingBarWindow, cfg: &types::HudConfig, force: bool) {
    let w = cfg.bar_width();
    let show_metrics = cfg.show_clicks || cfg.show_cps;
    // Re-applying size + DWM rounding on every sync_all is expensive and the
    // layout only changes when a HUD widget toggles or on first creation.
    let changed = force
        || (hud.get_bar_width() - w).abs() > 0.01
        || hud.get_show_status() != cfg.show_status
        || hud.get_show_metrics() != show_metrics
        || hud.get_show_clicker_btn() != cfg.show_clicker_btn
        || hud.get_show_play_btn() != cfg.show_play_btn
        || hud.get_show_rec_btn() != cfg.show_rec_btn
        || hud.get_show_open_btn() != cfg.show_open_btn;
    if !changed {
        return;
    }
    hud.set_show_status(cfg.show_status);
    hud.set_show_metrics(show_metrics);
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
                let uw_rec = ui_weak.clone();
                hud.on_toggle_record(move || {
                    if let Some(m) = uw_rec.upgrade() {
                        m.invoke_toggle_macro_record();
                    }
                });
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
                i18n::apply_to_hud(&hud);
                hud.global::<Fx>().set_on(fx_on);
                apply_hud_layout(&hud, &hud_cfg, true);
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
            i18n::apply_to_hud(h);
            apply_hud_layout(h, &hud_cfg, true);
            let _ = h.show();
            apply_rounded_corners_to_own_windows();
        }
    } else if let Some(h) = st.hud.take() {
        let _ = h.hide();
        drop(h);
    }
}

