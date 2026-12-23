use crate::clicker_engine::{ClickerRuntime, ClickerSettings, StopEvent};
use crate::storage;
use crate::types::{
    AppConfig, HotkeyBind, LiveStats, MacroDoc, MacroStep, STATE_BURST, STATE_CLICKING,
    STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING, STATE_WATCHING,
};
use crate::win32_input::{
    current_modifiers, get_cursor_pos, is_point_in_own_window, is_vk_down, mouse_click, mouse_scroll,
    move_mouse_abs, post_bg_click, post_bg_key, press_key_combo, sleep_interruptible,
    type_unicode_text, HighResTimerGuard,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Engine {
    pub config: Arc<Mutex<AppConfig>>,
    pub macro_doc: Arc<Mutex<MacroDoc>>,
    pub state: Arc<AtomicU8>,
    pub stop_flag: Arc<AtomicBool>,
    pub click_count: Arc<AtomicU64>,
    pub actual_cps_x10: Arc<AtomicU32>,
    pub current_macro_step: Arc<AtomicI32>,
    pub countdown_sec: Arc<AtomicU32>,
    pub countdown_is_macro: Arc<AtomicBool>,
    pub color_hits: Arc<AtomicU64>,
    pub color_template: Arc<Mutex<Option<Arc<crate::color_scan::ImageTemplate>>>>,
    pub dirty_ui: Arc<AtomicBool>,
    pub suppress_hotkeys: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    stop_event: Option<Arc<StopEvent>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// Joins and clears `slot` only when the worker finishes within `wait`. Returns
/// false while an old worker is still alive (for example, wedged in `SendInput`).
fn clear_finished_worker(
    slot: &mut Option<std::thread::JoinHandle<()>>,
    wait: Duration,
) -> bool {
    if let Some(h) = slot.as_ref() {
        let deadline = Instant::now().checked_add(wait).unwrap_or_else(Instant::now);
        while !h.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        if !h.is_finished() {
            return false;
        }
    }
    if let Some(h) = slot.take() {
        let _ = h.join();
    }
    true
}

impl Engine {
    pub fn new(config: AppConfig, macro_doc: MacroDoc) -> Arc<Self> {
        crate::win32_input::disable_power_throttling_once();
        let eng = Arc::new(Self {
            config: Arc::new(Mutex::new(config)),
            macro_doc: Arc::new(Mutex::new(macro_doc)),
            state: Arc::new(AtomicU8::new(STATE_IDLE)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            click_count: Arc::new(AtomicU64::new(0)),
            actual_cps_x10: Arc::new(AtomicU32::new(0)),
            current_macro_step: Arc::new(AtomicI32::new(-1)),
            countdown_sec: Arc::new(AtomicU32::new(0)),
            countdown_is_macro: Arc::new(AtomicBool::new(false)),
            color_hits: Arc::new(AtomicU64::new(0)),
            color_template: Arc::new(Mutex::new(
                crate::color_scan::load_template().map(Arc::new),
            )),
            dirty_ui: Arc::new(AtomicBool::new(false)),
            suppress_hotkeys: Arc::new(AtomicBool::new(false)),
            shutdown: Arc::new(AtomicBool::new(false)),
            stop_event: StopEvent::new().map(Arc::new),
            worker: Mutex::new(None),
        });
        Self::spawn_hotkey_monitor(Arc::clone(&eng));
        eng
    }

    pub fn live_stats(&self) -> LiveStats {
        LiveStats {
            state: self.state.load(Ordering::Relaxed),
            click_count: self.click_count.load(Ordering::Relaxed),
            actual_cps: self.actual_cps_x10.load(Ordering::Relaxed) as f64 / 10.0,
            current_macro_step: self.current_macro_step.load(Ordering::Relaxed),
            countdown_sec: self.countdown_sec.load(Ordering::Relaxed),
            countdown_is_macro: self.countdown_is_macro.load(Ordering::Relaxed),
        }
    }

    pub fn stop_all(&self) {
        // Signal stop under the worker lock, then join only if the worker has
        // already exited. A worker wedged inside `SendInput` must never freeze
        // the UI or emergency-stop thread. Its handle stays in the slot and the
        // next stop/start reaps it once it finishes; starts refuse to replace a
        // live worker.
        if let Ok(mut w) = self.worker.lock() {
            self.stop_flag.store(true, Ordering::SeqCst);
            if let Some(ev) = &self.stop_event {
                ev.signal();
            }
            if w.as_ref().is_some_and(|h| h.is_finished()) {
                if let Some(h) = w.take() {
                    let _ = h.join();
                }
            }
        } else {
            self.stop_flag.store(true, Ordering::SeqCst);
            if let Some(ev) = &self.stop_event {
                ev.signal();
            }
        }
        self.state.store(STATE_IDLE, Ordering::SeqCst);
        self.current_macro_step.store(-1, Ordering::Relaxed);
        self.countdown_is_macro.store(false, Ordering::Relaxed);
        self.actual_cps_x10.store(0, Ordering::Relaxed);
        self.dirty_ui.store(true, Ordering::Relaxed);
    }

    /// Stops and waits up to `wait` for the worker to exit. Use before mutating
    /// shared state that a lingering worker could still write to.
    pub fn stop_all_and_wait(&self, wait: Duration) {
        self.stop_all();
        if let Ok(mut w) = self.worker.lock() {
            let _ = clear_finished_worker(&mut w, wait);
        }
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.stop_all();
        // Bounded join on exit so Hold mode and partial clicks always release
        // the mouse button before the process exits, without hanging forever
        // if the worker is wedged inside SendInput.
        if let Ok(mut w) = self.worker.lock() {
            let _ = clear_finished_worker(&mut w, Duration::from_millis(500));
        }
    }

    pub fn toggle_clicker(self: &Arc<Self>) {
        self.toggle_clicker_with_min_delay(0);
    }

    /// Starts or stops the clicker. When triggered from a UI button in Current-cursor mode
    /// with 0s delay, `min_delay_sec` gives the user a brief grace window to move off the Stop button.
    pub fn toggle_clicker_with_min_delay(self: &Arc<Self>, min_delay_sec: u32) {
        let cur = self.state.load(Ordering::SeqCst);
        let clicker_counting = cur == STATE_COUNTDOWN
            && !self.countdown_is_macro.load(Ordering::Relaxed);
        if matches!(cur, STATE_CLICKING | STATE_BURST) || clicker_counting {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_clicker_worker(min_delay_sec);
    }

    pub fn toggle_macro_play(self: &Arc<Self>) {
        self.toggle_macro_play_with_delay(0);
    }

    pub fn toggle_macro_play_with_delay(self: &Arc<Self>, min_delay_sec: u32) {
        let cur = self.state.load(Ordering::SeqCst);
        let macro_counting = cur == STATE_COUNTDOWN
            && self.countdown_is_macro.load(Ordering::Relaxed);
        if cur == STATE_PLAYING || macro_counting {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_macro_worker(min_delay_sec);
    }

    pub fn toggle_macro_record(self: &Arc<Self>) {
        let cur = self.state.load(Ordering::SeqCst);
        if cur == STATE_RECORDING {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_record_worker();
    }

    fn start_clicker_worker(self: &Arc<Self>, min_delay_sec: u32) {
        crate::win32_input::disable_power_throttling_once();
        let cfg = self.config.lock().unwrap().clone();
        let mut clicker = cfg.clicker.clone();
        if min_delay_sec > 0 && clicker.target_mode == 0 && !cfg.safety.background_window_mode {
            clicker.start_delay_sec = clicker.start_delay_sec.max(min_delay_sec);
        }
        let safety = cfg.safety.clone();
        let settings = ClickerSettings::from_config(&clicker, &safety);
        let runtime = ClickerRuntime {
            state: Arc::clone(&self.state),
            stop_flag: Arc::clone(&self.stop_flag),
            click_count: Arc::clone(&self.click_count),
            actual_cps_x10: Arc::clone(&self.actual_cps_x10),
            countdown_sec: Arc::clone(&self.countdown_sec),
            dirty_ui: Arc::clone(&self.dirty_ui),
            stop_event: self.stop_event.clone(),
        };

        let mut worker_guard = self.worker.lock().unwrap();
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        if let Some(ev) = &self.stop_event {
            ev.reset();
        }
        self.click_count.store(0, Ordering::Relaxed);
        self.actual_cps_x10.store(0, Ordering::Relaxed);
        self.countdown_sec.store(0, Ordering::Relaxed);
        self.countdown_is_macro.store(false, Ordering::Relaxed);

        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                crate::clicker_engine::run_clicker_engine(settings, runtime);
            });
        *worker_guard = handle.ok();
    }

    fn start_macro_worker(self: &Arc<Self>, min_delay_sec: u32) {
        let doc = self.macro_doc.lock().unwrap().clone();
        if doc.steps.iter().all(|s| !s.enabled) {
            return;
        }
        let safety = self.config.lock().unwrap().safety.clone();
        let mut worker_guard = self.worker.lock().unwrap();
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        self.countdown_is_macro.store(min_delay_sec > 0, Ordering::Relaxed);
        self.state.store(
            if min_delay_sec > 0 {
                STATE_COUNTDOWN
            } else {
                STATE_PLAYING
            },
            Ordering::SeqCst,
        );
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let _timer = HighResTimerGuard::new();
                if min_delay_sec > 0 {
                    for rem in (1..=min_delay_sec).rev() {
                        eng.countdown_sec.store(rem, Ordering::Relaxed);
                        eng.dirty_ui.store(true, Ordering::Relaxed);
                        if !sleep_interruptible(1000, &eng.stop_flag) {
                            eng.state.store(STATE_IDLE, Ordering::SeqCst);
                            eng.countdown_sec.store(0, Ordering::Relaxed);
                            eng.countdown_is_macro.store(false, Ordering::Relaxed);
                            eng.dirty_ui.store(true, Ordering::Relaxed);
                            return;
                        }
                    }
                    eng.countdown_sec.store(0, Ordering::Relaxed);
                    eng.countdown_is_macro.store(false, Ordering::Relaxed);
                    eng.state.store(STATE_PLAYING, Ordering::SeqCst);
                    eng.dirty_ui.store(true, Ordering::Relaxed);
                }
                let bg_hwnd = if safety.background_window_mode && safety.target_hwnd != 0 {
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
                eng.state.store(STATE_IDLE, Ordering::SeqCst);
                eng.current_macro_step.store(-1, Ordering::Relaxed);
                eng.countdown_is_macro.store(false, Ordering::Relaxed);
                eng.dirty_ui.store(true, Ordering::Relaxed);
            });
        *worker_guard = match handle {
            Ok(h) => Some(h),
            Err(_) => {
                self.state.store(STATE_IDLE, Ordering::SeqCst);
                self.countdown_sec.store(0, Ordering::Relaxed);
                self.countdown_is_macro.store(false, Ordering::Relaxed);
                self.dirty_ui.store(true, Ordering::Relaxed);
                None
            }
        };
    }

    fn start_record_worker(self: &Arc<Self>) {
        let mut worker_guard = self.worker.lock().unwrap();
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        self.state.store(STATE_RECORDING, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let rec_hk = eng.config.lock().unwrap().hotkeys.macro_record;
                let stop_hk = eng.config.lock().unwrap().hotkeys.emergency_stop;
                let mut prev_down = [false; 256];
                let mut down_at: [Option<(Instant, usize)>; 256] = [None; 256];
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
                            if let Some((t0, step_idx)) = down_at[vk as usize].take() {
                                let held_ms = t0.elapsed().as_millis() as u32;
                                if held_ms >= 40 {
                                    if let Ok(mut doc) = eng.macro_doc.lock() {
                                        if let Some(step) = doc.steps.get_mut(step_idx) {
                                            step.hold_ms = held_ms.min(60_000);
                                        }
                                    }
                                    eng.dirty_ui.store(true, Ordering::Relaxed);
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
                            last_event = Instant::now();

                            let step = if matches!(vk, 0x01 | 0x02 | 0x04) {
                                let (x, y) = get_cursor_pos();
                                // Ignore clicks inside Relay's own windows so clicking Stop isn't recorded
                                if is_point_in_own_window(x, y) {
                                    continue;
                                }
                                let btn = match vk {
                                    0x02 => 1,
                                    0x04 => 2,
                                    _ => 0,
                                };
                                MacroStep {
                                    step_type: 1,
                                    enabled: true,
                                    button: btn,
                                    x,
                                    y,
                                    delay_after_ms: -1,
                                    repeat_count: 1,
                                    ..Default::default()
                                }
                            } else {
                                MacroStep {
                                    step_type: 2,
                                    enabled: true,
                                    vk_code: vk,
                                    modifiers: mods,
                                    delay_after_ms: -1,
                                    repeat_count: 1,
                                    ..Default::default()
                                }
                            };

                            if let Ok(mut doc) = eng.macro_doc.lock() {
                                if !doc.steps.is_empty() && gap_ms >= 40 {
                                    doc.steps.push(MacroStep {
                                        step_type: 0,
                                        enabled: true,
                                        delay_ms: gap_ms.min(60_000),
                                        ..Default::default()
                                    });
                                }
                                let step_idx = doc.steps.len();
                                doc.steps.push(step);
                                down_at[vk as usize] = Some((Instant::now(), step_idx));
                            }
                            eng.dirty_ui.store(true, Ordering::Relaxed);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                if let Ok(doc) = eng.macro_doc.lock() {
                    storage::save_last_macro(&doc);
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

    pub fn toggle_color_watch(self: &Arc<Self>) {
        if self.state.load(Ordering::SeqCst) == STATE_WATCHING {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_color_worker();
    }

    pub fn resolve_color_macro(
        color_cfg: &crate::types::ColorConfig,
        current: &MacroDoc,
    ) -> Option<MacroDoc> {
        match color_cfg.macro_target_kind {
            1 => {
                if color_cfg.macro_target_name.trim().is_empty() {
                    None
                } else {
                    crate::storage::load_named_macro(&color_cfg.macro_target_name)
                }
            }
            2 => {
                if color_cfg.macro_target_name.trim().is_empty() {
                    None
                } else {
                    crate::storage::import_macro_from_path(std::path::Path::new(
                        &color_cfg.macro_target_name,
                    ))
                    .ok()
                }
            }
            _ => Some(current.clone()),
        }
    }

    fn start_color_worker(self: &Arc<Self>) {
        let (color_cfg, safety, current_doc, tmpl) = {
            let c = self.config.lock().unwrap();
            let d = self.macro_doc.lock().unwrap().clone();
            let t = self.color_template.lock().unwrap().clone();
            (c.color.clone(), c.safety.clone(), d, t)
        };
        let Some(tmpl) = tmpl else {
            return;
        };
        if color_cfg.search_scope == 1 && !color_cfg.area_picked {
            return;
        }
        let doc = if color_cfg.action == 1 {
            let Some(resolved) = Self::resolve_color_macro(&color_cfg, &current_doc) else {
                return;
            };
            if resolved.steps.iter().all(|s| !s.enabled) {
                return;
            }
            resolved
        } else {
            current_doc
        };

        let mut worker_guard = self.worker.lock().unwrap();
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        self.color_hits.store(0, Ordering::Relaxed);
        self.state.store(STATE_WATCHING, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .spawn(move || {
                let _timer_guard = HighResTimerGuard::new();
                let Some(mut scanner) = crate::color_scan::PixelScanner::new() else {
                    eng.state.store(STATE_IDLE, Ordering::SeqCst);
                    eng.dirty_ui.store(true, Ordering::Relaxed);
                    return;
                };
                let poll_ms = color_cfg.poll_ms.clamp(20, 1000) as u64;
                let cooldown_ms = color_cfg.cooldown_ms.clamp(50, 10_000) as u64;
                let mut hits: u64 = 0;

                while !eng.stop_flag.load(Ordering::Relaxed) {
                    if safety.corner_flick_failsafe {
                        let (cx, cy) = get_cursor_pos();
                        if cx <= 4 && cy <= 4 {
                            break;
                        }
                    }

                    let (sx, sy, sw, sh) = if color_cfg.search_scope == 1 {
                        (
                            color_cfg.area_x,
                            color_cfg.area_y,
                            color_cfg.area_w,
                            color_cfg.area_h,
                        )
                    } else {
                        crate::color_scan::virtual_screen_bounds()
                    };
                    let matched_pos = scanner.find_template(
                        sx,
                        sy,
                        sw,
                        sh,
                        &tmpl,
                        color_cfg.template_tolerance_value(),
                    );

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
                            } else if safety.background_window_mode && safety.target_hwnd != 0 {
                                post_bg_click(safety.target_hwnd, color_cfg.button, hx, hy);
                            } else {
                                // Instant OS SendInput move + brief frame settle + real press/release.
                                move_mouse_abs(hx, hy);
                                if !sleep_interruptible(15, &eng.stop_flag) {
                                    break;
                                }
                                mouse_click(color_cfg.button, 20, &eng.stop_flag);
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

    fn spawn_hotkey_monitor(eng: Arc<Self>) {
        let _ = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let mut prev_click = false;
                let mut prev_rec = false;
                let mut prev_play = false;
                let mut prev_stop = false;
                let mut prev_color = false;
                let mut hold_active = false;

                while !eng.shutdown.load(Ordering::Relaxed) {
                    if eng.suppress_hotkeys.load(Ordering::Relaxed) {
                        prev_click = false;
                        prev_rec = false;
                        prev_play = false;
                        prev_stop = false;
                        prev_color = false;
                        hold_active = false;
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }

                    // Copy only scalar fields — zero heap allocation per poll
                    let (hk, clicker_trig) = {
                        let c = eng.config.lock().unwrap();
                        (c.hotkeys.clone(), c.clicker.trigger_mode)
                    };
                    let mods = current_modifiers();

                    let hit =
                        |b: HotkeyBind| b.vk != 0 && is_vk_down(b.vk as i32) && mods == b.modifiers;
                    // Emergency stop triggers even if unrelated modifiers (e.g. Ctrl) are also held
                    let hit_stop = |b: HotkeyBind| {
                        b.vk != 0 && is_vk_down(b.vk as i32) && (mods & b.modifiers) == b.modifiers
                    };

                    let d_stop = hit_stop(hk.emergency_stop);
                    let d_click = hit(hk.clicker_toggle);
                    let d_rec = hit(hk.macro_record);
                    let d_play = hit(hk.macro_play);
                    let d_color = hit(hk.color_toggle);

                    if d_stop && !prev_stop {
                        eng.stop_all();
                        hold_active = false;
                    } else {
                        if clicker_trig == 1 {
                            if d_click && !prev_click {
                                if eng.state.load(Ordering::SeqCst) == STATE_IDLE {
                                    eng.start_clicker_worker(0);
                                    hold_active = true;
                                }
                            } else if !d_click && prev_click && hold_active {
                                eng.stop_all();
                                hold_active = false;
                            }
                        } else {
                            hold_active = false;
                            if d_click && !prev_click {
                                eng.toggle_clicker();
                            }
                        }

                        if d_rec && !prev_rec {
                            eng.toggle_macro_record();
                        }
                        if d_play && !prev_play {
                            eng.toggle_macro_play();
                        }
                        if d_color && !prev_color {
                            eng.toggle_color_watch();
                        }
                    }

                    prev_stop = d_stop;
                    prev_click = d_click;
                    prev_rec = d_rec;
                    prev_play = d_play;
                    prev_color = d_color;

                    std::thread::sleep(Duration::from_millis(15));
                }
            });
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
    let pb = &doc.playback;
    let speed = pb.speed_multiplier.clamp(0.1, 10.0);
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

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if pb.repeat_mode == 1 && loops_done >= pb.loop_count.max(1) {
            break;
        }
        if pb.repeat_mode == 2 && start.elapsed().as_secs() >= pb.duration_sec.max(1) as u64 {
            break;
        }

        let loop_start = Instant::now();

        for (pos, &idx) in enabled_indices.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if corner_failsafe {
                let (cx, cy) = get_cursor_pos();
                if cx <= 4 && cy <= 4 {
                    stop.store(true, Ordering::SeqCst);
                    break;
                }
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
                let mut wait = (raw_ms as f64 / speed).round() as u64;
                if !has_range && pb.humanize && wait >= 10 {
                    rng = xorshift64(rng);
                    let jitter = ((rng % 21) as i64 - 10) * wait as i64 / 100;
                    wait = (wait as i64 + jitter).max(1) as u64;
                }
                if !sleep_interruptible(wait, stop) {
                    break;
                }
                continue;
            }

            let reps = s.repeat_count.clamp(1, 1000);
            let hold = if s.hold_ms > 0 {
                s.hold_ms
            } else {
                pb.default_key_hold_ms
            };
            let mut hold_scaled = (hold as f64 / speed).round() as u32;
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
            let mut gap_scaled = (gap as f64 / speed).round() as u64;
            if pb.humanize {
                if hold_scaled >= 10 {
                    rng = xorshift64(rng);
                    let j = ((rng % 21) as i64 - 10) * hold_scaled as i64 / 100;
                    hold_scaled = (hold_scaled as i64 + j).max(1) as u32;
                }
                if gap_scaled >= 10 {
                    rng = xorshift64(rng);
                    let j = ((rng % 21) as i64 - 10) * gap_scaled as i64 / 100;
                    gap_scaled = (gap_scaled as i64 + j).max(1) as u64;
                }
            }

            for r in 0..reps {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if emit_input {
                    match s.step_type {
                        1 => {
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_click(hwnd, s.button, s.x, s.y);
                            } else {
                                move_mouse_abs(s.x, s.y);
                                mouse_click(s.button, hold_scaled, stop);
                            }
                        }
                        2 => {
                            if let Some(hwnd) = bg_hwnd {
                                post_bg_key(hwnd, s.vk_code);
                            } else {
                                press_key_combo(s.vk_code, s.modifiers, hold_scaled, stop);
                            }
                        }
                        3 => type_unicode_text(&s.text, stop),
                        4 => mouse_scroll(s.scroll_delta),
                        _ => {}
                    }
                } else if hold_scaled > 0 && !sleep_interruptible(hold_scaled as u64, stop) {
                    break;
                }

                if gap_scaled > 0
                    && (r + 1 < reps || !next_is_delay)
                    && !sleep_interruptible(gap_scaled, stop)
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
            if wait > 0 && !sleep_interruptible(wait, stop) {
                break;
            }
        }
    }
    loops_done
}

#[inline]
fn xorshift64(mut x: u64) -> u64 {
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
    fn cps_is_sanitized_and_clamped_to_safe_max() {
        use crate::types::{format_cps_value, format_interval_ms, ClickerConfig, MAX_CPS};
        let mut cfg = ClickerConfig {
            cps: 500.0,
            ..Default::default()
        };
        assert!((cfg.effective_cps() - 500.0).abs() < 1e-6);
        assert_eq!(format_cps_value(500.0), "500");
        assert_eq!(format_interval_ms(500.0), "2.0");

        // Legacy uncapped value (0) maps to the safe maximum rate, never infinity.
        cfg.cps = 0.0;
        assert_eq!(cfg.effective_cps(), MAX_CPS);
        assert_eq!(format_cps_value(0.0), "2000");
        assert_eq!(format_interval_ms(0.0), "0.50");

        // Extreme input clamps to the safe maximum rate.
        cfg.cps = 5000.0;
        assert_eq!(cfg.effective_cps(), MAX_CPS);
        assert_eq!(format_cps_value(5000.0), "2000");
        assert_eq!(format_interval_ms(5000.0), "0.50");

        // Speed cap still applies below the maximum.
        cfg.cps = 5000.0;
        cfg.speed_cap_cps = 800.0;
        assert!((cfg.effective_cps() - 800.0).abs() < 1e-6);
        cfg.speed_cap_cps = 2500.0;
        assert_eq!(cfg.effective_cps(), MAX_CPS);
    }

    #[test]
    fn worker_reap_never_blocks_on_a_live_thread() {
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel::<()>();
        let mut slot = Some(std::thread::spawn(move || {
            let _ = rx.recv();
        }));
        let t0 = Instant::now();
        assert!(!clear_finished_worker(&mut slot, Duration::from_millis(10)));
        assert!(t0.elapsed() < Duration::from_millis(150));
        assert!(slot.is_some());
        tx.send(()).unwrap();
        assert!(clear_finished_worker(&mut slot, Duration::from_millis(200)));
        assert!(slot.is_none());
    }
}
