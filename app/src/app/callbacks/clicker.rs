//! Auto Clicker tab.

use crate::app::callbacks::macro_editor::cancel_capture;
use crate::data::types::{format_cps_value, format_interval, AppConfig, INTERVAL_UNITS_MS, MIN_CPS};
use crate::app::*;

fn update_config(eng: &Engine, f: impl FnOnce(&mut AppConfig)) {
    let snapshot = {
        let mut c = eng.config.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut c);
        c.clone()
    };
    storage::save_config(&snapshot);
}

pub(crate) fn wire_clicker(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_mode(move |m| {
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.mode = m.clamp(0, 1) as u8);
            if let Some(u) = uw.upgrade() {
                u.set_click_mode(m.clamp(0, 1));
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_scroll_dir(move |d| {
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.scroll_dir = d.clamp(0, 1) as u8);
            if let Some(u) = uw.upgrade() {
                u.set_scroll_dir(d.clamp(0, 1));
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_scroll_amount(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                update_config(&e, |c| c.clicker.scroll_amount = v.clamp(1, 20));
            }
        });
    }
    // Wire Clicker Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps(move |s| {
            // The shown rate is rounded; confirming it unchanged must not change a slow interval.
            if s.trim() == format_cps_value(lock_or_recover(&e.config).clicker.cps) {
                return;
            }
            let Some(v) = s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
            else {
                return;
            };
            // No upper cap: keep any positive rate as entered.
            let cps = v.max(MIN_CPS);
            update_config(&e, |c| c.clicker.cps = cps);
            if let Some(u) = uw.upgrade() {
                let (text, unit) = format_interval(cps);
                u.set_interval_ms_text(text.into());
                u.set_interval_unit(unit as i32);
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_interval_ms(move |s| {
            let unit = uw.upgrade().map_or(0, |u| u.get_interval_unit()).clamp(0, 2) as usize;
            if let Ok(v) = s.trim().replace(',', ".").parse::<f64>() {
                let ms = v * INTERVAL_UNITS_MS[unit];
                if !ms.is_finite() || ms <= 0.0 {
                    return;
                }
                let cps = 1000.0 / ms;
                if !cps.is_finite() {
                    return;
                }
                let cps = cps.max(MIN_CPS);
                update_config(&e, |c| c.clicker.cps = cps);
                if let Some(u) = uw.upgrade() {
                    u.set_cps_text(format_cps_value(cps).into());
                    sync_all(&u, &e, &st.borrow(), false);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_set_interval_unit(move |unit| {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_interval_unit(unit);
                u.invoke_set_interval_ms(u.get_interval_ms_text());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps_preset(move |v| {
            if v <= 0 {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.cps = (v as f64).max(MIN_CPS));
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
            let trimmed = s.trim();
            let v = if trimmed.is_empty() {
                0.0
            } else {
                match trimmed.parse::<f64>() {
                    Ok(v) if v.is_finite() && v >= 0.0 => {
                        if v > 0.0 {
                            v.max(MIN_CPS)
                        } else {
                            0.0
                        }
                    }
                    // Invalid text keeps the current cap instead of turning it off.
                    _ => return,
                }
            };
            update_config(&e, |c| c.clicker.speed_cap_cps = v);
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
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.button = v.clamp(0, 2) as u8);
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
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| {
                c.clicker.action = if v == 2 { 3 } else { v.clamp(0, 1) as u8 };
            });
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
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.repeat_mode = v.clamp(0, 2) as u8);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_click_rep_count(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                update_config(&e, |c| c.clicker.repeat_count = v.clamp(1, 1_000_000));
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_click_rep_sec(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                update_config(&e, |c| c.clicker.repeat_seconds = v.clamp(1, 86_400));
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_click_target_mode(move |v| {
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| {
                let mut mode = v.clamp(0, 2) as u8;
                if mode == 2 && !c.plugins.is_enabled(crate::plugins::PLUGIN_MULTI_SPOT) {
                    mode = 0;
                }
                c.clicker.target_mode = mode;
            });
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_fixed_x(move |s| {
            if let Ok(v) = s.trim().parse::<i32>() {
                update_config(&e, |c| c.clicker.fixed_x = v.clamp(-100_000, 100_000));
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_fixed_y(move |s| {
            if let Ok(v) = s.trim().parse::<i32>() {
                update_config(&e, |c| c.clicker.fixed_y = v.clamp(-100_000, 100_000));
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_fixed(move || {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                cancel_capture(&mut s, &e);
                e.stop_all();
                start_pick(&u, &e, &mut s, PickMode::FixedClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_multi(move || {
            let multi_on = e
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plugins
                .is_enabled(crate::plugins::PLUGIN_MULTI_SPOT);
            if !multi_on {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                cancel_capture(&mut s, &e);
                e.stop_all();
                start_pick(&u, &e, &mut s, PickMode::MultiClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_remove_multi(move |idx| {
            let multi_on = e
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plugins
                .is_enabled(crate::plugins::PLUGIN_MULTI_SPOT);
            if !multi_on {
                return;
            }
            sounds::play(sounds::Sound::Stop);
            let snapshot = {
                let mut c = e.config.lock().unwrap_or_else(|e| e.into_inner());
                if idx >= 0 && (idx as usize) < c.clicker.multi_points.len() {
                    let i = idx as usize;
                    c.clicker.multi_points.remove(i);
                    if i < c.clicker.multi_spots.len() {
                        c.clicker.multi_spots.remove(i);
                    }
                    c.clicker.sync_multi_points_from_spots();
                    Some(c.clone())
                } else {
                    None
                }
            };
            if let Some(cfg) = snapshot {
                storage::save_config(&cfg);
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
            let multi_on = e
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plugins
                .is_enabled(crate::plugins::PLUGIN_MULTI_SPOT);
            if !multi_on {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| {
                c.clicker.multi_points.clear();
                c.clicker.multi_spots.clear();
            });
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
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.trigger_mode = v.clamp(0, 2) as u8);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_burst_count(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                update_config(&e, |c| c.clicker.burst_count = v.clamp(1, 1000));
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_start_delay(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                update_config(&e, |c| c.clicker.start_delay_sec = v.clamp(0, 60));
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_click_humanize(move || {
            let plugin_on = e
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plugins
                .is_enabled(crate::plugins::PLUGIN_HUMANIZE);
            if !plugin_on {
                update_config(&e, |c| {
                    if c.clicker.humanize {
                        c.clicker.humanize = false;
                    }
                });
                if let Some(u) = uw.upgrade() {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        Note::Warning,
                        i18n::tf("plugin_enable_first", &[i18n::t("plugin_humanize_name")]),
                    );
                    sync_all(&u, &e, &st.borrow(), false);
                }
                return;
            }
            sounds::play(sounds::Sound::Tap);
            update_config(&e, |c| c.clicker.humanize = !c.clicker.humanize);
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
            let idle = e.state.load(Ordering::Relaxed) == STATE_IDLE;
            if idle {
                let (trig, target_mode, mp_empty, needs_grace, hk_str) = {
                    let c = e.config.lock().unwrap_or_else(|e| e.into_inner());
                    let multi_on = c.plugins.is_enabled(crate::plugins::PLUGIN_MULTI_SPOT);
                    let eff_target = if c.clicker.target_mode == 2 && !multi_on {
                        0
                    } else {
                        c.clicker.target_mode
                    };
                    (
                        c.clicker.trigger_mode,
                        eff_target,
                        c.clicker.multi_points.is_empty(),
                        eff_target == 0 && c.clicker.start_delay_sec == 0,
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
                            Note::Key,
                            i18n::tf("clicker_toast_hold", &[&hk_str]),
                        );
                    }
                    return;
                }
                if target_mode == 2 && mp_empty {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("clicker_toast_multi"));
                    }
                    return;
                }
                if needs_grace {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            Note::Time,
                            i18n::tf("clicker_toast_grace", &[&hk_str]),
                        );
                    }
                }
            }
            e.toggle_clicker_with_min_delay(2);
        });
    }

    // Wire Smooth Speed Test & Apply Recommended Speed
    {
        let e = eng.clone();
        ui.on_run_cpu_bench(move || {
            let was_running = e.bench.lock().unwrap().running;
            if !was_running {
                sounds::play(sounds::Sound::Start);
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
                sounds::play(sounds::Sound::Success);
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
                    show_toast(&u, &mut st.borrow_mut(), Note::Done, msg);
                    sync_all(&u, &e, &st.borrow(), true);
                }
            }
        });
    }
}
