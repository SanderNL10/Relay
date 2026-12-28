//! Plays the steps of a macro.

use super::*;

pub(crate) fn whole_screen() -> crate::plugins::screen_trigger::Area {
    let vs = VirtualScreen::current();
    (vs.x, vs.y, vs.w, vs.h)
}

/// Finds text on screen, logging each new OCR problem once.
pub(crate) fn find_text_logged(
    scanner: &crate::plugins::screen_trigger::Scanner,
    area: crate::plugins::screen_trigger::Area,
    needle: &str,
    case_sensitive: bool,
    last_err: &mut Option<String>,
) -> Option<(i32, i32)> {
    match scanner.find_text(area, needle, case_sensitive) {
        Ok(hit) => {
            *last_err = None;
            hit
        }
        Err(err) => {
            if last_err.as_deref() != Some(err.as_str()) {
                eprintln!("[relay-ocr] {err}");
                *last_err = Some(err);
            }
            None
        }
    }
}

pub fn run_macro_loop(
    doc: &MacroDoc,
    corner_failsafe: bool,
    bg_hwnd: Option<isize>,
    stop: &AtomicBool,
    current_step: &AtomicI32,
    emit_input: bool,
) -> u32 {
    run_macro_loop_with_trigger(
        doc,
        corner_failsafe,
        bg_hwnd,
        stop,
        current_step,
        emit_input,
        true,
    )
}

pub fn run_macro_loop_with_trigger(
    doc: &MacroDoc,
    corner_failsafe: bool,
    bg_hwnd: Option<isize>,
    stop: &AtomicBool,
    current_step: &AtomicI32,
    emit_input: bool,
    screen_trigger_on: bool,
) -> u32 {
    let pb = &doc.playback;
    let speed = if pb.speed_multiplier.is_finite() {
        pb.speed_multiplier.clamp(0.1, 10.0)
    } else {
        1.0
    };
    let start = Instant::now();
    let mut loops_done: u32 = 0;
    let mut rng: u64 = if emit_input {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ 0xD1B5_4A32_D192_ED03)
            .unwrap_or(0xD1B5_4A32_D192_ED03)
    } else {
        0xD1B5_4A32_D192_ED03
    };

    let enabled_indices: Vec<usize> = doc
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.enabled)
        .map(|(i, _)| i)
        .collect();
    if enabled_indices.is_empty() {
        return 0;
    }

    let timed_limit = Duration::from_secs(pb.duration_sec.max(1) as u64);

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if pb.repeat_mode == 1 && loops_done >= pb.loop_count.max(1) {
            break;
        }
        if pb.repeat_mode == 2 && start.elapsed() >= timed_limit {
            break;
        }

        let loop_start = Instant::now();

        for (pos, &idx) in enabled_indices.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if pb.repeat_mode == 2 && start.elapsed() >= timed_limit {
                break;
            }
            if corner_failsafe && in_failsafe_corner() {
                stop.store(true, Ordering::SeqCst);
                break;
            }
            current_step.store(idx as i32, Ordering::Relaxed);
            let s = &doc.steps[idx];

            if s.step_type == 0 {
                let has_range = s.max_delay_ms > s.delay_ms;
                let raw_ms = if has_range {
                    rng = xorshift64(rng);
                    let span = (s.max_delay_ms - s.delay_ms) as u64 + 1;
                    s.delay_ms as u64 + (rng % span)
                } else {
                    s.delay_ms as u64
                };
                let wait = (raw_ms as f64 / speed).round().max(1.0) as u64;
                if !sleep_interruptible_checked(wait, stop, corner_failsafe) {
                    break;
                }
                continue;
            }

            // Wait for Screen step (step_type == 5): polls OCR text or saved template until match or timeout.
            if s.step_type == 5 {
                if !screen_trigger_on {
                    continue;
                }
                let timeout = Duration::from_millis(s.wait_screen_timeout_ms.clamp(500, 300_000) as u64);
                let deadline = Instant::now() + timeout;
                if emit_input {
                    let needle = s.wait_screen_text.trim().to_string();
                    let tmpl = if s.wait_screen_mode == 0 {
                        crate::plugins::screen_trigger::load_template()
                    } else {
                        None
                    };
                    let scanner = crate::plugins::screen_trigger::Scanner::new();
                    let mut last_wait_ocr_err: Option<String> = None;
                    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
                        if corner_failsafe && in_failsafe_corner() {
                            stop.store(true, Ordering::SeqCst);
                            break;
                        }
                        let matched = scanner.as_ref().is_some_and(|sc| {
                            if s.wait_screen_mode == 1 && !needle.is_empty() {
                                find_text_logged(sc, whole_screen(), &needle, false, &mut last_wait_ocr_err)
                                    .is_some()
                            } else {
                                tmpl.as_ref()
                                    .is_some_and(|t| sc.find_template(whole_screen(), t, 26).is_some())
                            }
                        });
                        if matched {
                            break;
                        }
                        if !sleep_interruptible_checked(100, stop, corner_failsafe) {
                            break;
                        }
                    }
                }
                continue;
            }

            let reps = s.repeat_count.clamp(1, 1000);
            let hold = if s.hold_ms > 0 {
                s.hold_ms
            } else {
                pb.default_key_hold_ms
            };
            let hold_scaled = (hold as f64 / speed).round() as u32;
            let next_is_delay = enabled_indices
                .get(pos + 1)
                .map(|&ni| doc.steps[ni].step_type == 0)
                .unwrap_or(false);
            let gap = if s.delay_after_ms >= 0 {
                s.delay_after_ms as u32
            } else if next_is_delay {
                0
            } else {
                pb.default_step_delay_ms
            };
            let gap_scaled = (gap as f64 / speed).round() as u64;

            for r in 0..reps {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if pb.repeat_mode == 2 && start.elapsed() >= timed_limit {
                    break;
                }
                if corner_failsafe && in_failsafe_corner() {
                    stop.store(true, Ordering::SeqCst);
                    break;
                }
                if emit_input {
                    match s.step_type {
                        1 if s.drag_to.is_some() => {
                            let (from, to) = ((s.x, s.y), s.drag_to.unwrap_or((s.x, s.y)));
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_drag(hwnd, s.button, from, to, hold_scaled, stop);
                            } else {
                                mouse_drag_checked(s.button, from, to, hold_scaled, stop, corner_failsafe);
                            }
                        }
                        1 => {
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_click(hwnd, s.button, s.x, s.y);
                            } else {
                                move_mouse_abs(s.x, s.y);
                                mouse_click_checked(s.button, hold_scaled, stop, corner_failsafe);
                            }
                        }
                        2 => {
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_key_combo(hwnd, s.vk_code, s.modifiers);
                            } else {
                                press_key_combo_checked(
                                    s.vk_code,
                                    s.modifiers,
                                    hold_scaled,
                                    stop,
                                    corner_failsafe,
                                );
                            }
                        }
                        3 => {
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_text(hwnd, &s.text, stop);
                            } else {
                                type_unicode_text(&s.text, stop);
                            }
                        }
                        4 => {
                            // Recorded scrolls know where they happened; (0, 0) means "at the cursor".
                            let at = ((s.x, s.y) != (0, 0)).then_some((s.x, s.y));
                            if let Some(hwnd) = bg_hwnd {
                                let (sx, sy) = at.unwrap_or_else(get_cursor_pos);
                                post_bg_scroll(hwnd, s.scroll_delta, sx, sy);
                            } else {
                                if let Some((x, y)) = at {
                                    move_mouse_abs(x, y);
                                }
                                mouse_scroll(s.scroll_delta);
                            }
                        }
                        _ => {}
                    }
                } else if hold_scaled > 0
                    && !sleep_interruptible_checked(hold_scaled as u64, stop, corner_failsafe)
                {
                    break;
                }

                if gap_scaled > 0
                    && (r + 1 < reps || !next_is_delay)
                    && !sleep_interruptible_checked(gap_scaled, stop, corner_failsafe)
                {
                    break;
                }
            }
        }

        loops_done += 1;
        let more_loops = match pb.repeat_mode {
            0 => true,
            1 => loops_done < pb.loop_count.max(1),
            2 => start.elapsed().as_secs() < pb.duration_sec.max(1) as u64,
            _ => false,
        };
        if more_loops && !stop.load(Ordering::Relaxed) {
            let loop_gap = (pb.loop_delay_ms as f64 / speed).round() as u64;
            let elapsed_loop = loop_start.elapsed().as_millis() as u64;
            let safety_floor = pb.min_safety_delay_ms as u64;
            let wait = loop_gap.max(safety_floor.saturating_sub(elapsed_loop));
            if wait > 0 && !sleep_interruptible_checked(wait, stop, corner_failsafe) {
                break;
            }
        }
    }
    loops_done
}

#[inline]
pub(crate) fn xorshift64(mut x: u64) -> u64 {
    if x == 0 {
        x = 0x5EED_CAFE_BABE_1234;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anti_freeze_floor_prevents_zero_ms_spin() {
        let mut doc = MacroDoc::default();
        doc.playback.repeat_mode = 1;
        doc.playback.loop_count = 4;
        doc.playback.default_step_delay_ms = 0;
        doc.playback.default_key_hold_ms = 0;
        doc.playback.loop_delay_ms = 0;
        doc.playback.min_safety_delay_ms = 12;
        doc.steps.push(MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 0x41,
            delay_after_ms: 0,
            hold_ms: 0,
            repeat_count: 1,
            ..Default::default()
        });

        let stop = AtomicBool::new(false);
        let cur = AtomicI32::new(-1);
        let t0 = Instant::now();
        let loops = run_macro_loop(&doc, false, None, &stop, &cur, false);
        let elapsed = t0.elapsed().as_millis();
        assert_eq!(loops, 4);
        assert!(
            elapsed >= 25,
            "expected anti-freeze floor pacing >=25ms, got {elapsed}ms"
        );
    }

    #[test]
    fn timed_macro_exits_mid_loop_when_duration_expires() {
        let mut doc = MacroDoc::default();
        doc.playback.repeat_mode = 2; // Timed
        doc.playback.duration_sec = 1;
        doc.playback.loop_delay_ms = 0;
        doc.playback.min_safety_delay_ms = 0;
        for _ in 0..10 {
            doc.steps.push(MacroStep {
                step_type: 0,
                enabled: true,
                delay_ms: 500,
                ..Default::default()
            });
        }
        let stop = AtomicBool::new(false);
        let cur = AtomicI32::new(-1);
        let t0 = Instant::now();
        let loops = run_macro_loop(&doc, false, None, &stop, &cur, false);
        let elapsed = t0.elapsed();
        assert_eq!(loops, 1);
        assert!(
            elapsed < Duration::from_millis(2200),
            "expected timed macro to stop mid-loop near ~1s, took {elapsed:?}"
        );
    }
}
