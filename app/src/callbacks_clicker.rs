use crate::callbacks_macro::cancel_capture;
use crate::types::{format_cps_value, format_interval_ms, AppConfig, MIN_CPS};
use crate::*;

fn update_config(eng: &Engine, f: impl FnOnce(&mut AppConfig)) {
    let snapshot = {
        let mut c = eng.config.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut c);
        c.clone()
    };
    storage::save_config(&snapshot);
}

pub(crate) fn wire_clicker(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Wire Clicker Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps(move |s| {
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
                u.set_interval_ms_text(format_interval_ms(cps).into());
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_interval_ms(move |s| {
            if let Ok(ms) = s.trim().parse::<f64>() {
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
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps_preset(move |v| {
            if v <= 0 {
                return;
            }
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
            update_config(&e, |c| c.clicker.target_mode = v.clamp(0, 2) as u8);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Stop);
            let snapshot = {
                let mut c = e.config.lock().unwrap_or_else(|e| e.into_inner());
                if idx >= 0 && (idx as usize) < c.clicker.multi_points.len() {
                    c.clicker.multi_points.remove(idx as usize);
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
            sfx::play(sfx::Sound::Tap);
            update_config(&e, |c| c.clicker.multi_points.clear());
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
                let (trig, target_mode, mp_empty, bg_no_win, needs_grace, hk_str) = {
                    let c = e.config.lock().unwrap_or_else(|e| e.into_inner());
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
                            i18n::tf("clicker_toast_hold", &[&hk_str]),
                        );
                    }
                    return;
                }
                if target_mode == 2 && mp_empty {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), i18n::t("clicker_toast_multi"));
                    }
                    return;
                }
                if bg_no_win {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            i18n::t("clicker_toast_bg_window"),
                        );
                    }
                    return;
                }
                if needs_grace {
                    if let Some(u) = uw.upgrade() {
                        show_toast(
                            &u,
                            &mut st.borrow_mut(),
                            i18n::tf("clicker_toast_grace", &[&hk_str]),
                        );
                    }
                }
            }
            e.toggle_clicker_with_min_delay(2);
        });
    }

}
