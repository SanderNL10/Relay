//! Watches the screen for the Screen Trigger and clicks or plays a macro on a match.

use super::*;

impl Engine {
    pub fn toggle_color_watch(self: &Arc<Self>) {
        if !lock_or_recover(&self.config)
            .plugins
            .is_enabled(crate::plugins::PLUGIN_SCREEN_TRIGGER)
        {
            return;
        }
        if self.state.load(Ordering::SeqCst) == STATE_WATCHING {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_color_worker();
    }

    pub fn resolve_color_macro(
        color_cfg: &crate::data::types::ColorConfig,
        current: &MacroDoc,
    ) -> Option<MacroDoc> {
        match color_cfg.macro_target_kind {
            1 => {
                if color_cfg.macro_target_name.trim().is_empty() {
                    None
                } else {
                    crate::data::storage::load_named_macro(&color_cfg.macro_target_name)
                }
            }
            2 => {
                if color_cfg.macro_target_name.trim().is_empty() {
                    None
                } else {
                    crate::data::storage::import_macro_from_path(std::path::Path::new(
                        &color_cfg.macro_target_name,
                    ))
                    .ok()
                }
            }
            _ => Some(current.clone()),
        }
    }

    fn start_color_worker(self: &Arc<Self>) {
        // Gate Screen Trigger strictly behind its plugin flag.
        let (color_cfg, safety, trigger_on) = {
            let c = lock_or_recover(&self.config);
            (
                c.color.clone(),
                c.safety.clone(),
                c.plugins.is_enabled(crate::plugins::PLUGIN_SCREEN_TRIGGER),
            )
        };
        if !trigger_on {
            return;
        }
        let is_ocr = color_cfg.trigger_kind == 1;
        let tmpl = if is_ocr {
            None
        } else {
            let t = lock_or_recover(&self.color_template).clone();
            if t.is_none() {
                return;
            }
            t
        };
        if is_ocr && color_cfg.ocr_text.trim().is_empty() {
            return;
        }
        if color_cfg.search_scope == 1 && !color_cfg.area_picked {
            return;
        }
        let doc = if color_cfg.action == 1 {
            let current_doc = lock_or_recover(&self.macro_doc).clone();
            let Some(resolved) = Self::resolve_color_macro(&color_cfg, &current_doc) else {
                return;
            };
            if resolved.steps.iter().all(|s| !s.enabled) {
                return;
            }
            resolved
        } else {
            MacroDoc::default()
        };

        let mut worker_guard = lock_or_recover(&self.worker);
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        if let Some(ev) = &self.stop_event {
            ev.reset();
        }
        self.color_hits.store(0, Ordering::Relaxed);
        self.state.store(STATE_WATCHING, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .spawn(move || {
                let _timer_guard = HighResTimerGuard::new();
                let Some(scanner) = crate::plugins::screen_trigger::Scanner::new() else {
                    eng.state.store(STATE_IDLE, Ordering::SeqCst);
                    eng.dirty_ui.store(true, Ordering::Relaxed);
                    return;
                };
                let poll_ms = color_cfg.poll_ms.clamp(20, 1000) as u64;
                let cooldown_ms = color_cfg.cooldown_ms.clamp(50, 10_000) as u64;
                let mut hits: u64 = 0;
                let mut last_ocr_err: Option<String> = None;

                while !eng.stop_flag.load(Ordering::Relaxed) {
                    if safety.corner_flick_failsafe && in_failsafe_corner() {
                        break;
                    }

                    let area = if color_cfg.search_scope == 1 {
                        (color_cfg.area_x, color_cfg.area_y, color_cfg.area_w, color_cfg.area_h)
                    } else {
                        whole_screen()
                    };
                    let matched_pos = if is_ocr {
                        let needle = color_cfg.ocr_text.trim();
                        find_text_logged(&scanner, area, needle, color_cfg.ocr_case_sensitive, &mut last_ocr_err)
                    } else {
                        tmpl.as_ref().and_then(|t| {
                            scanner.find_template(area, t, color_cfg.template_tolerance_value())
                        })
                    };

                    if let Some((hx, hy)) = matched_pos {
                        if !is_point_in_own_window(hx, hy) {
                            hits += 1;
                            eng.color_hits.store(hits, Ordering::Relaxed);
                            if color_cfg.action == 1 {
                                let bg_hwnd =
                                    if safety.background_window_mode && safety.target_hwnd != 0 {
                                        Some(safety.target_hwnd)
                                    } else {
                                        None
                                    };
                                run_macro_loop(
                                    &doc,
                                    safety.corner_flick_failsafe,
                                    bg_hwnd,
                                    &eng.stop_flag,
                                    &eng.current_macro_step,
                                    true,
                                );
                                eng.current_macro_step.store(-1, Ordering::Relaxed);
                            } else if color_cfg.action == 2 {
                                let (slot_cfg, slot_safety, slot_plugins) = {
                                    let c = lock_or_recover(&eng.config);
                                    let cc = if color_cfg.mouse_target_kind == 1
                                        && !color_cfg.mouse_target_name.trim().is_empty()
                                    {
                                        crate::data::storage::load_mouse_slot(&color_cfg.mouse_target_name)
                                            .map(|s| s.config)
                                            .unwrap_or_else(|| c.clicker.clone())
                                    } else {
                                        c.clicker.clone()
                                    };
                                    (cc, c.safety.clone(), c.plugins.clone())
                                };
                                let s = ClickerSettings::from_config_with_plugins(
                                    &slot_cfg,
                                    &slot_safety,
                                    &slot_plugins,
                                );
                                let rt = ClickerRuntime {
                                    state: Arc::clone(&eng.state),
                                    stop_flag: Arc::clone(&eng.stop_flag),
                                    click_count: Arc::clone(&eng.click_count),
                                    actual_cps_x10: Arc::clone(&eng.actual_cps_x10),
                                    countdown_sec: Arc::clone(&eng.countdown_sec),
                                    dirty_ui: Arc::clone(&eng.dirty_ui),
                                    stop_event: eng.stop_event.clone(),
                                };
                                crate::engine::clicker::run_clicker_engine(s, rt);
                                if !color_cfg.stop_after_match && !eng.stop_flag.load(Ordering::Relaxed) {
                                    eng.state.store(STATE_WATCHING, Ordering::SeqCst);
                                    eng.dirty_ui.store(true, Ordering::Relaxed);
                                }
                            } else if safety.background_window_mode && safety.target_hwnd != 0 {
                                post_bg_click(safety.target_hwnd, color_cfg.button, hx, hy);
                            } else {
                                // Instant OS SendInput move + brief frame settle + real press/release.
                                move_mouse_abs(hx, hy);
                                if !sleep_interruptible(15, &eng.stop_flag) {
                                    break;
                                }
                                mouse_click_checked(
                                    color_cfg.button,
                                    20,
                                    &eng.stop_flag,
                                    safety.corner_flick_failsafe,
                                );
                            }
                            if color_cfg.stop_after_match {
                                break;
                            }
                            if !sleep_interruptible(cooldown_ms, &eng.stop_flag) {
                                break;
                            }
                            continue;
                        }
                    }

                    if !sleep_interruptible(poll_ms, &eng.stop_flag) {
                        break;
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
