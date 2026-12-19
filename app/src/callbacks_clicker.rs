use crate::types::{format_cps_value, format_interval_ms};
use crate::*;

pub(crate) fn wire_clicker(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Wire Clicker Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_cps(move |s| {
            let trimmed = s.trim();
            let parsed = if trimmed.eq_ignore_ascii_case("max") {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok().filter(|v| v.is_finite())
            };
            if let Some(v) = parsed {
                let cps = if v <= 0.0 { 0.0 } else { v.max(0.1) };
                {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = cps;
                    storage::save_config(&c);
                }
                if let Some(u) = uw.upgrade() {
                    u.set_interval_ms_text(format_interval_ms(cps).into());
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
                if !ms.is_finite() {
                    return;
                }
                let cps = if ms <= 0.0 {
                    0.0
                } else {
                    (1000.0 / ms).max(0.1)
                };
                {
                    let mut c = e.config.lock().unwrap();
                    c.clicker.cps = cps;
                    storage::save_config(&c);
                }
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
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.clicker.cps = if v <= 0 { 0.0 } else { v as f64 };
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
            let v = s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
                .max(0.0);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Stop);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
                if u.global::<Fx>().get_on() {
                    u.set_test_pad_flash(true);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_reset_test_pad(move || {
            sfx::play(sfx::Sound::Tap);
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

}
