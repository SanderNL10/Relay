use crate::*;

pub(crate) fn wire_macro(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            e.stop_all_and_wait(Duration::from_millis(250));
            {
                let mut d = e.macro_doc.lock().unwrap();
                d.steps.clear();
                d.name = "Untitled".into();
                storage::save_last_macro(&d);
            }
            {
                let mut s = st.borrow_mut();
                s.selected_step = None;
                s.macro_baseline = None;
                s.pending_macro_load = None;
            }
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
        ui.on_apply_inspector(move |delay, x, y, txt, hold, after, rep, max_delay| {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    if let Ok(v) = delay.trim().parse::<u32>() {
                        step.delay_ms = v.clamp(1, 60_000);
                    }
                    step.max_delay_ms = match max_delay.trim().parse::<u32>() {
                        Ok(v) if v > step.delay_ms => v.min(60_000),
                        _ => 0,
                    };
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

}
