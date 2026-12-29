//! Records mouse and keyboard input into macro steps.

use super::*;

/// Updates a recorded step's hold duration only if `step_idx` still holds the
/// exact step type and key/button recorded at press time.
pub(crate) fn apply_recorded_hold(
    steps: &mut [MacroStep],
    step_idx: usize,
    expected_type: u8,
    expected_code: u32,
    held_ms: u32,
    drag_to: Option<(i32, i32)>,
) -> bool {
    let Some(step) = steps.get_mut(step_idx) else {
        return false;
    };
    let matches = match expected_type {
        1 => step.step_type == 1 && step.button as u32 == expected_code,
        2 => step.step_type == 2 && step.vk_code == expected_code,
        _ => false,
    };
    if !matches {
        return false;
    }
    step.hold_ms = held_ms.min(60_000);
    step.drag_to = drag_to;
    true
}

/// Moving less than this between press and release is an unsteady hand, not a drag.
const DRAG_MIN_PX: u32 = 8;

/// Wheel turns closer together than this become one scroll step.
const SCROLL_MERGE_MS: u32 = 150;

/// Adds a recorded step after a wait for the time since the previous one. Returns its index, or
/// `None` when the macro is full.
pub(crate) fn push_recorded_step(steps: &mut Vec<MacroStep>, step: MacroStep, gap_ms: u32) -> Option<usize> {
    let wait = !steps.is_empty() && gap_ms >= 40;
    if steps.len() + 1 + usize::from(wait) > crate::data::storage::MAX_IMPORT_STEPS {
        return None;
    }
    if wait {
        steps.push(MacroStep { step_type: 0, delay_ms: gap_ms.min(60_000), ..Default::default() });
    }
    steps.push(step);
    Some(steps.len() - 1)
}

/// Adds a wheel turn, merged into the previous step while the wheel keeps turning the same way.
pub(crate) fn push_recorded_scroll(
    steps: &mut Vec<MacroStep>,
    delta: i32,
    at: (i32, i32),
    modifiers: u32,
    gap_ms: u32,
) -> bool {
    if let Some(last) = steps.last_mut() {
        if last.step_type == 4
            && last.modifiers == modifiers
            && gap_ms < SCROLL_MERGE_MS
            && last.scroll_delta.signum() == delta.signum()
        {
            last.scroll_delta = (last.scroll_delta + delta).clamp(-12_000, 12_000);
            return true;
        }
    }
    let step = MacroStep { step_type: 4, scroll_delta: delta, x: at.0, y: at.1, modifiers, ..Default::default() };
    push_recorded_step(steps, step, gap_ms).is_some()
}

impl Engine {
    pub(super) fn start_record_worker(self: &Arc<Self>) {
        let mut worker_guard = lock_or_recover(&self.worker);
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        if let Some(ev) = &self.stop_event {
            ev.reset();
        }
        self.state.store(STATE_RECORDING, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .spawn(move || {
                // The wheel wait below is a message wait, which needs the 1 ms timer to stay 8 ms.
                let _timer = HighResTimerGuard::new();
                let (rec_hk, stop_hk) = {
                    let c = lock_or_recover(&eng.config);
                    (c.hotkeys.macro_record, c.hotkeys.emergency_stop)
                };
                let mut prev_down = [false; 256];
                let mut down_at: [Option<(Instant, usize, u8, u32)>; 256] = [None; 256];
                let wheel = WheelListener::new();
                // Snapshot currently held keys so hotkey release isn't recorded
                for (vk, prev) in prev_down.iter_mut().enumerate().take(255).skip(1) {
                    *prev = is_vk_down(vk as i32);
                }
                let mut last_event = Instant::now();

                while !eng.stop_flag.load(Ordering::Relaxed) {
                    let mods = current_modifiers();
                    for vk in 1..255u32 {
                        // Skip modifier-only VKs (Ctrl/Shift/Alt) and record/stop hotkeys
                        if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5) {
                            continue;
                        }
                        let down = is_vk_down(vk as i32);
                        let was = prev_down[vk as usize];
                        prev_down[vk as usize] = down;

                        if !down && was {
                            // Record real hold duration on key/mouse release (>= 40ms)
                            if let Some((t0, step_idx, expected_type, expected_code)) =
                                down_at[vk as usize].take()
                            {
                                let held_ms = t0.elapsed().as_millis() as u32;
                                let pos = get_cursor_pos();
                                let drag_to = (expected_type == 1 && {
                                    let doc = lock_or_recover(&eng.macro_doc);
                                    doc.steps.get(step_idx).is_some_and(|s| {
                                        pos.0.abs_diff(s.x).max(pos.1.abs_diff(s.y)) >= DRAG_MIN_PX
                                    })
                                })
                                .then_some(pos);
                                if held_ms >= 40 || drag_to.is_some() {
                                    let mut doc = lock_or_recover(&eng.macro_doc);
                                    if apply_recorded_hold(
                                        &mut doc.steps,
                                        step_idx,
                                        expected_type,
                                        expected_code,
                                        held_ms,
                                        drag_to,
                                    ) {
                                        eng.dirty_ui.store(true, Ordering::Relaxed);
                                    }
                                }
                                last_event = Instant::now();
                            }
                        } else if down && !was {
                            if (vk == rec_hk.vk && mods == rec_hk.modifiers)
                                || (vk == stop_hk.vk && mods == stop_hk.modifiers)
                            {
                                continue;
                            }
                            let gap_ms = last_event.elapsed().as_millis() as u32;

                            let (step, expected_type, expected_code) =
                                if matches!(vk, 0x01 | 0x02 | 0x04..=0x06) {
                                    let (x, y) = get_cursor_pos();
                                    // Ignore clicks inside Relay's own windows so clicking Stop isn't recorded
                                    if is_point_in_own_window(x, y) {
                                        continue;
                                    }
                                    last_event = Instant::now();
                                    let btn = match vk {
                                        0x02 => 1,
                                        0x04 => 2,
                                        0x05 => 3,
                                        0x06 => 4,
                                        _ => 0,
                                    };
                                    (
                                        MacroStep {
                                            step_type: 1,
                                            enabled: true,
                                            button: btn,
                                            x,
                                            y,
                                            modifiers: mods,
                                            delay_after_ms: -1,
                                            repeat_count: 1,
                                            ..Default::default()
                                        },
                                        1,
                                        btn as u32,
                                    )
                                } else {
                                    last_event = Instant::now();
                                    (
                                        MacroStep {
                                            step_type: 2,
                                            enabled: true,
                                            vk_code: vk,
                                            modifiers: mods,
                                            delay_after_ms: -1,
                                            repeat_count: 1,
                                            ..Default::default()
                                        },
                                        2,
                                        vk,
                                    )
                                };

                            {
                                let mut doc = lock_or_recover(&eng.macro_doc);
                                let Some(step_idx) = push_recorded_step(&mut doc.steps, step, gap_ms) else {
                                    continue;
                                };
                                down_at[vk as usize] =
                                    Some((Instant::now(), step_idx, expected_type, expected_code));
                            }
                            eng.dirty_ui.store(true, Ordering::Relaxed);
                        }
                    }
                    for turn in wheel.wait(8) {
                        if turn.delta == 0 || is_point_in_own_window(turn.x, turn.y) {
                            continue;
                        }
                        let gap_ms = last_event.elapsed().as_millis() as u32;
                        let mut doc = lock_or_recover(&eng.macro_doc);
                        if push_recorded_scroll(&mut doc.steps, turn.delta, (turn.x, turn.y), mods, gap_ms) {
                            last_event = Instant::now();
                            eng.dirty_ui.store(true, Ordering::Relaxed);
                        }
                    }
                }
                eng.state.store(STATE_IDLE, Ordering::SeqCst);
                eng.dirty_ui.store(true, Ordering::Relaxed);
            });
        *worker_guard = match handle {
            Ok(h) => Some(h),
            Err(_) => {
                self.state.store(STATE_IDLE, Ordering::SeqCst);
                self.dirty_ui.store(true, Ordering::Relaxed);
                None
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_stale_index_guard_skips_mismatched_step() {
        let mut steps = vec![
            MacroStep {
                step_type: 2,
                enabled: true,
                vk_code: 0x41, // 'A'
                hold_ms: 0,
                ..Default::default()
            },
            MacroStep {
                step_type: 0, // Wait
                enabled: true,
                delay_ms: 150,
                hold_ms: 0,
                ..Default::default()
            },
        ];
        // Simulate deleting step 0 while key A was held: Wait shifts to index 0.
        steps.remove(0);
        assert!(!apply_recorded_hold(&mut steps, 0, 2, 0x41, 250, None));
        assert_eq!(steps[0].hold_ms, 0);

        // Matching key step still updates hold_ms.
        let mut ok_steps = vec![MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 0x42,
            hold_ms: 0,
            ..Default::default()
        }];
        assert!(apply_recorded_hold(&mut ok_steps, 0, 2, 0x42, 180, None));
        assert_eq!(ok_steps[0].hold_ms, 180);
    }

    #[test]
    fn recorder_merges_scrolls_and_keeps_waits_and_limits() {
        let mut steps = Vec::new();
        assert!(push_recorded_scroll(&mut steps, -120, (5, 6), 0, 900));
        assert!(push_recorded_scroll(&mut steps, -120, (5, 7), 0, 60));
        assert!(push_recorded_scroll(&mut steps, 120, (5, 7), 0, 60));
        let kinds: Vec<_> = steps.iter().map(|s| (s.step_type, s.scroll_delta, s.delay_ms)).collect();
        assert_eq!(kinds, [(4, -240, 100), (0, 0, 60), (4, 120, 100)]);
        assert_eq!((steps[0].x, steps[0].y), (5, 6));
        // Ctrl+wheel zooms, so it never joins a plain scroll.
        assert!(push_recorded_scroll(&mut steps, 120, (5, 7), 1, 10));
        assert_eq!((steps.len(), steps[3].modifiers), (4, 1));

        let max = crate::data::storage::MAX_IMPORT_STEPS;
        let mut full = vec![MacroStep::default(); max - 1];
        assert_eq!(push_recorded_step(&mut full, MacroStep::default(), 500), None);
        assert_eq!(push_recorded_step(&mut full, MacroStep::default(), 0), Some(max - 1));
        assert_eq!(full.len(), max);
    }
}
