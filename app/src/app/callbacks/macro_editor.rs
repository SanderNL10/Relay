//! Macro tab: adding, editing, moving, recording and playing steps.

use crate::app::*;

/// Clamps macro gap preset values to the valid 0..=60_000 ms range.
fn clamp_gap_preset_ms(ms: i32) -> u32 {
    ms.clamp(0, 60_000) as u32
}

/// Validates and toggles step selection, rejecting negative and out-of-bounds indices.
fn resolve_select_step(current: Option<usize>, idx: i32, len: usize) -> Option<Option<usize>> {
    if idx < 0 {
        return None;
    }
    let i = idx as usize;
    if i >= len {
        return None;
    }
    Some(if current == Some(i) { None } else { Some(i) })
}

/// Moves one step to another slot; the selection stays on the same step.
pub(crate) fn move_step<T>(steps: &mut Vec<T>, selected: &mut Option<usize>, from: usize, to: usize) -> bool {
    if from == to || from >= steps.len() || to >= steps.len() {
        return false;
    }
    let step = steps.remove(from);
    steps.insert(to, step);
    *selected = selected.map(|i| match i {
        i if i == from => to,
        i if from < i && i <= to => i - 1,
        i if to <= i && i < from => i + 1,
        i => i,
    });
    true
}

/// Cancels any active key-capture or rebind mode and re-enables global hotkeys.
pub(crate) fn cancel_capture(s: &mut UiState, e: &Engine) {
    s.capture_keys = false;
    s.rebind_step_key = false;
    s.rebinding_slot = None;
    e.suppress_hotkeys
        .store(s.is_capturing_any_key(), Ordering::Relaxed);
}

pub(crate) fn wire_macro_editor(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_step_screen_mode(move |i| {
            sounds::play(sounds::Sound::Tap);
            if let Some(idx) = st.borrow().selected_step {
                if let Some(step) = lock_or_recover(&e.macro_doc).steps.get_mut(idx) {
                    step.wait_screen_mode = u8::from(i == 0);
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
        ui.on_add_macro_screen(move || {
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            if !lock_or_recover(&e.config)
                .plugins
                .is_enabled(plugins::PLUGIN_SCREEN_TRIGGER)
            {
                return;
            }
            sounds::play(sounds::Sound::Success);
            let idx = {
                let mut d = lock_or_recover(&e.macro_doc);
                d.steps.push(MacroStep {
                    step_type: 5,
                    enabled: true,
                    wait_screen_mode: 1,
                    wait_screen_text: "".to_string(),
                    wait_screen_timeout_ms: 10_000,
                    ..Default::default()
                });
                d.steps.len() - 1
            };
            let mut s = st.borrow_mut();
            s.selected_step = Some(idx);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, true);
            }
        });
    }
    // Wire Macro Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_macro_timing(move |gap, hold, lg, fl, spd, lc, ds| {
            {
                let mut d = lock_or_recover(&e.macro_doc);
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
                    if v.is_finite() {
                        d.playback.speed_multiplier = v.clamp(0.1, 10.0);
                    }
                }
                if let Ok(v) = lc.trim().parse::<u32>() {
                    d.playback.loop_count = v.clamp(1, 100_000);
                }
                if let Ok(v) = ds.trim().parse::<u32>() {
                    d.playback.duration_sec = v.clamp(1, 86_400);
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
        ui.on_set_macro_gap_preset(move |ms| {
            sounds::play(sounds::Sound::Tap);
            {
                let mut d = lock_or_recover(&e.macro_doc);
                d.playback.default_step_delay_ms = clamp_gap_preset_ms(ms);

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
            sounds::play(sounds::Sound::Tap);
            {
                let mut d = lock_or_recover(&e.macro_doc);
                d.playback.repeat_mode = v.clamp(0, 2) as u8;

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
            if !lock_or_recover(&e.config)
                .plugins
                .is_enabled(plugins::PLUGIN_HUMANIZE)
            {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut d = lock_or_recover(&e.macro_doc);
                d.playback.humanize = !d.playback.humanize;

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
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            s.capture_keys = !s.capture_keys;
            s.rebind_step_key = false;
            s.rebinding_slot = None;
            s.snapshot_keys();
            e.suppress_hotkeys
                .store(s.is_capturing_any_key(), Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                if s.capture_keys {
                    show_toast(&u, &mut s, Note::Key, i18n::t("macro_toast_capture_keys"));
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
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                cancel_capture(&mut s, &e);
                e.stop_all();
                start_pick(&u, &e, &mut s, PickMode::MacroClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_add_macro_wait(move || {
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Success);
            let idx = {
                let mut d = lock_or_recover(&e.macro_doc);
                d.steps.push(MacroStep {
                    step_type: 0,
                    enabled: true,
                    delay_ms: 150,
                    ..Default::default()
                });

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
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Success);
            let idx = {
                let mut d = lock_or_recover(&e.macro_doc);
                d.steps.push(MacroStep {
                    step_type: 3,
                    enabled: true,
                    text: "Hello".into(),
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                });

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
        ui.on_undo_macro(move || {
            if e.state.load(Ordering::Relaxed) != STATE_IDLE {
                return;
            }
            let undone = {
                let s = st.borrow();
                let mut history = s.undo.borrow_mut();
                history.undo(&mut lock_or_recover(&e.macro_doc))
            };
            if !undone {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            s.selected_step = None;
            cancel_capture(&mut s, &e);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_clear_macro(move || {
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let count = lock_or_recover(&e.macro_doc).steps.len();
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
                    let unit = if count == 1 {
                        i18n::t("common_step_one")
                    } else {
                        i18n::t("common_step_many")
                    };
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        Note::Question,
                        i18n::tf("macro_toast_clear_confirm", &[&count.to_string(), unit]),
                    );
                }
                return;
            }
            e.stop_all_and_wait(Duration::from_millis(250));
            {
                let mut d = lock_or_recover(&e.macro_doc);
                d.steps.clear();
                d.name = "Untitled".into();

            }
            {
                let mut s = st.borrow_mut();
                s.selected_step = None;
                s.macro_baseline = None;
                s.pending_macro_load = None;
                cancel_capture(&mut s, &e);
            }
            if let Some(u) = uw.upgrade() {
                u.set_clear_macro_armed(false);
                show_toast(&u, &mut st.borrow_mut(), Note::Done, i18n::t("macro_toast_cleared"));
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_step_enabled(move |idx| {
            if idx < 0 {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut d = lock_or_recover(&e.macro_doc);
                if let Some(s) = d.steps.get_mut(idx as usize) {
                    s.enabled = !s.enabled;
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
        ui.on_select_step(move |idx| {
            let len = lock_or_recover(&e.macro_doc).steps.len();
            let mut s = st.borrow_mut();
            let Some(next) = resolve_select_step(s.selected_step, idx, len) else {
                return;
            };
            sounds::play(sounds::Sound::Tap);
            s.selected_step = next;
            s.rebind_step_key = false;
            e.suppress_hotkeys
                .store(s.is_capturing_any_key(), Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, true);
            }
        });
    }
    // Up, down and drag-and-drop are the same move; `to` of None means off the list.
    let reorder = {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        move |from: i32, to: Option<i32>| {
            let (Ok(from), Some(Ok(to))) = (usize::try_from(from), to.map(usize::try_from)) else {
                return;
            };
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            {
                let mut s = st.borrow_mut();
                let mut d = lock_or_recover(&e.macro_doc);
                if !move_step(&mut d.steps, &mut s.selected_step, from, to) {
                    return;
                }
            }
            sounds::play(sounds::Sound::Tap);
            // Sealed on both sides so Ctrl+Z reverts this move alone, not a recent edit too.
            st.borrow().undo.borrow_mut().seal();
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
            st.borrow().undo.borrow_mut().seal();
        }
    };
    let up = reorder.clone();
    ui.on_move_step_up(move |idx| up(idx, idx.checked_sub(1)));
    let down = reorder.clone();
    ui.on_move_step_down(move |idx| down(idx, idx.checked_add(1)));
    ui.on_move_step(move |from, to| reorder(from, Some(to)));
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_duplicate_selected_step(move || {
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let new_idx = {
                let mut s = st.borrow_mut();
                if let Some(idx) = s.selected_step {
                    let mut d = lock_or_recover(&e.macro_doc);
                    if idx < d.steps.len() {
                        let cloned = d.steps[idx].clone();
                        d.steps.insert(idx + 1, cloned);

                        s.selected_step = Some(idx + 1);
                        s.rebind_step_key = false;
                        e.suppress_hotkeys
                            .store(s.is_capturing_any_key(), Ordering::Relaxed);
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
                    show_toast(&u, &mut st.borrow_mut(), Note::Done, i18n::t("macro_toast_duplicated"));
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
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            if let Some(idx) = st.borrow().selected_step {
                let mut d = lock_or_recover(&e.macro_doc);
                if let Some(step) = d.steps.get_mut(idx) {
                    step.hold_ms = (ms.max(0) as u32).min(60_000);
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
        ui.on_set_step_after_preset(move |ms| {
            if e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            if let Some(idx) = st.borrow().selected_step {
                let mut d = lock_or_recover(&e.macro_doc);
                if let Some(step) = d.steps.get_mut(idx) {
                    step.delay_after_ms = ms.clamp(0, 60_000);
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
        ui.on_delete_step(move |idx| {
            if idx < 0 || e.state.load(Ordering::Relaxed) == STATE_RECORDING {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let i = idx as usize;
            let removed = {
                let mut d = lock_or_recover(&e.macro_doc);
                let ok = i < d.steps.len();
                if ok {
                    d.steps.remove(i);
                }
                ok
            };
            if !removed {
                return;
            }
            let mut s = st.borrow_mut();
            s.selected_step = match s.selected_step {
                Some(sel) if sel == i => None,
                Some(sel) if sel > i => Some(sel - 1),
                other => other,
            };
            s.rebind_step_key = false;
            e.suppress_hotkeys
                .store(s.is_capturing_any_key(), Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_close_inspector(move || {
            sounds::play(sounds::Sound::Tap);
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
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            s.rebind_step_key = true;
            s.capture_keys = false;
            s.rebinding_slot = None;
            s.snapshot_keys();
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, Note::Key, i18n::t("macro_toast_rebind_step"));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_cycle_step_btn(move || {
            sounds::play(sounds::Sound::Tap);
            if let Some(idx) = st.borrow().selected_step {
                let mut d = lock_or_recover(&e.macro_doc);
                if let Some(step) = d.steps.get_mut(idx) {
                    step.button = (step.button + 1) % 3;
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
        {
            let uw = uw.clone();
            let e = e.clone();
            let st = st.clone();
            ui.on_rename_step(move |name| {
                if let Some(idx) = st.borrow().selected_step {
                    let mut d = lock_or_recover(&e.macro_doc);
                    if let Some(step) = d.steps.get_mut(idx) {
                        step.name = name.trim().chars().take(40).collect();
                    }

                }
                if let Some(u) = uw.upgrade() {
                    sync_all(&u, &e, &st.borrow(), false);
                }
            });
        }
        ui.on_apply_inspector(move |delay, x, y, txt, hold, after, rep, max_delay| {
            if let Some(idx) = st.borrow().selected_step {
                let mut d = lock_or_recover(&e.macro_doc);
                if let Some(step) = d.steps.get_mut(idx).filter(|s| s.step_type == 5) {
                    if let Ok(sec) = delay.trim().parse::<u32>() {
                        step.wait_screen_timeout_ms = sec.clamp(1, 300) * 1000;
                    }
                    step.wait_screen_text = txt.chars().take(256).collect();
                } else if let Some(step) = d.steps.get_mut(idx) {
                    if let Ok(v) = delay.trim().parse::<u32>() {
                        step.delay_ms = v.clamp(1, 60_000);
                    }
                    let max_raw = max_delay.trim();
                    step.max_delay_ms = match max_raw.parse::<u32>() {
                        Ok(v) if v > step.delay_ms => v.min(60_000),
                        Ok(_) => 0,
                        Err(_) if max_raw.is_empty() => 0,
                        Err(_) => step.max_delay_ms,
                    };
                    if let Ok(v) = x.trim().parse::<i32>() {
                        step.x = v.clamp(-32768, 32767);
                    }
                    if let Ok(v) = y.trim().parse::<i32>() {
                        step.y = v.clamp(-32768, 32767);
                    }
                    step.text = txt.chars().take(4096).collect();
                    let hold_raw = hold.trim();
                    step.hold_ms = if hold_raw.is_empty() {
                        0
                    } else if let Ok(v) = hold_raw.parse::<u32>() {
                        v.min(60_000)
                    } else {
                        step.hold_ms
                    };
                    let after_raw = after.trim();
                    step.delay_after_ms = if after_raw.is_empty() {
                        -1
                    } else if let Ok(v) = after_raw.parse::<i32>() {
                        v.clamp(-1, 60_000)
                    } else {
                        step.delay_after_ms
                    };
                    if let Ok(v) = rep.trim().parse::<u32>() {
                        step.repeat_count = v.clamp(1, 1000);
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
        ui.on_toggle_macro_record(move || {
            let starting = e.state.load(Ordering::Relaxed) != STATE_RECORDING;
            if starting {
                let was_capturing = {
                    let mut s = st.borrow_mut();
                    let c = s.is_capturing_any_key();
                    if c {
                        cancel_capture(&mut s, &e);
                    }
                    c
                };
                if was_capturing {
                    if let Some(u) = uw.upgrade() {
                        sync_all(&u, &e, &st.borrow(), false);
                    }
                }
            }
            e.toggle_macro_record();
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_macro_play(move || {
            let was_capturing = {
                let mut s = st.borrow_mut();
                let c = s.is_capturing_any_key();
                if c {
                    cancel_capture(&mut s, &e);
                }
                c
            };
            if was_capturing {
                if let Some(u) = uw.upgrade() {
                    sync_all(&u, &e, &st.borrow(), false);
                }
            }
            let cur = e.state.load(Ordering::Relaxed);
            if cur == STATE_IDLE {
                let has_enabled = lock_or_recover(&e.macro_doc)
                    .steps
                    .iter()
                    .any(|s| s.enabled);
                if !has_enabled {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("macro_toast_need_step"));
                    }
                    return;
                }
            }
            let started = e.toggle_macro_play_with_delay(2);
            if started {
                let hk = {
                    let c = lock_or_recover(&e.config);
                    format_hotkey(c.hotkeys.macro_play.vk, c.hotkeys.macro_play.modifiers)
                };
                if let Some(u) = uw.upgrade() {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        Note::Time,
                        i18n::tf("macro_toast_play_grace", &[&hk]),
                    );
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_step_click(move || {
            sounds::play(sounds::Sound::Tap);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_preset_clamps_both_bounds() {
        assert_eq!(clamp_gap_preset_ms(-5), 0);
        assert_eq!(clamp_gap_preset_ms(0), 0);
        assert_eq!(clamp_gap_preset_ms(120), 120);
        assert_eq!(clamp_gap_preset_ms(999_999), 60_000);
    }

    #[test]
    fn move_step_reorders_and_keeps_the_selected_step() {
        for from in 0..4 {
            for to in 0..4 {
                for sel in 0..4 {
                    let mut v = vec![0, 1, 2, 3];
                    let mut selected = Some(sel);
                    assert_eq!(move_step(&mut v, &mut selected, from, to), from != to);
                    assert_eq!(v[to], from);
                    assert_eq!(v[selected.unwrap()], sel);
                }
            }
        }
        let mut v = vec![0, 1];
        let mut selected = None;
        assert!(!move_step(&mut v, &mut selected, 2, 0));
        assert!(!move_step(&mut v, &mut selected, 0, 2));
        assert!(!move_step(&mut Vec::<u8>::new(), &mut selected, 0, 0));
        assert_eq!((v, selected), (vec![0, 1], None));
    }

    #[test]
    fn select_step_rejects_negative_and_oob_indices() {
        assert_eq!(resolve_select_step(None, -1, 3), None);
        assert_eq!(resolve_select_step(Some(1), -10, 3), None);
        assert_eq!(resolve_select_step(None, 3, 3), None);
        assert_eq!(resolve_select_step(None, 0, 0), None);
        assert_eq!(resolve_select_step(None, 1, 3), Some(Some(1)));
        assert_eq!(resolve_select_step(Some(1), 1, 3), Some(None));
    }
}
