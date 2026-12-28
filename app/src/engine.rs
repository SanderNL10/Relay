use crate::clicker_engine::{ClickerRuntime, ClickerSettings, StopEvent};
use crate::types::{
    AppConfig, ClickerConfig, HotkeyBind, LiveStats, MacroDoc, MacroStep, STATE_BURST, STATE_CLICKING,
    STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING, STATE_WATCHING,
};
use crate::win32_input::{
    current_modifiers, get_cursor_pos, in_failsafe_corner, is_point_in_own_window, is_vk_down,
    mouse_click_checked, mouse_drag_checked, mouse_scroll, move_mouse_abs, post_bg_click,
    post_bg_drag, post_bg_key_combo, post_bg_scroll, post_bg_text, press_key_combo_checked, sleep_interruptible,
    sleep_interruptible_checked, system_cpu_times, type_unicode_text, HighResTimerGuard,
    VirtualScreen, WheelListener,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Locks `m`, recovering the inner value if a previous holder panicked so UI
/// callbacks and the hotkey monitor keep working instead of crashing.
pub(crate) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Updates a recorded step's hold duration only if `step_idx` still holds the
/// exact step type and key/button recorded at press time.
fn apply_recorded_hold(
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
fn push_recorded_step(steps: &mut Vec<MacroStep>, step: MacroStep, gap_ms: u32) -> Option<usize> {
    let wait = !steps.is_empty() && gap_ms >= 40;
    if steps.len() + 1 + usize::from(wait) > crate::storage::MAX_IMPORT_STEPS {
        return None;
    }
    if wait {
        steps.push(MacroStep { step_type: 0, delay_ms: gap_ms.min(60_000), ..Default::default() });
    }
    steps.push(step);
    Some(steps.len() - 1)
}

/// Adds a wheel turn, merged into the previous step while the wheel keeps turning the same way.
fn push_recorded_scroll(steps: &mut Vec<MacroStep>, delta: i32, at: (i32, i32), gap_ms: u32) -> bool {
    if let Some(last) = steps.last_mut() {
        if last.step_type == 4 && gap_ms < SCROLL_MERGE_MS && last.scroll_delta.signum() == delta.signum() {
            last.scroll_delta = (last.scroll_delta + delta).clamp(-12_000, 12_000);
            return true;
        }
    }
    let step = MacroStep { step_type: 4, scroll_delta: delta, x: at.0, y: at.1, ..Default::default() };
    push_recorded_step(steps, step, gap_ms).is_some()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BenchState {
    pub running: bool,
    pub started_at: Option<Instant>,
    pub remaining_sec: f32,
    pub recommended_cps: f64,
    pub avg_jitter_ms: f64,
    pub cpu_load_pct: f64,
    pub threads: usize,
    pub done: bool,
}

impl BenchState {
    pub fn live_remaining_sec(&self) -> f32 {
        if !self.running {
            return 0.0;
        }
        if let Some(t0) = self.started_at {
            ((2.4 - t0.elapsed().as_secs_f32()).max(0.0) * 10.0).round() / 10.0
        } else {
            self.remaining_sec
        }
    }
}

pub struct Engine {
    pub config: Arc<Mutex<AppConfig>>,
    pub macro_doc: Arc<Mutex<MacroDoc>>,
    pub bench: Arc<Mutex<BenchState>>,
    pub state: Arc<AtomicU8>,
    pub stop_flag: Arc<AtomicBool>,
    pub click_count: Arc<AtomicU64>,
    pub actual_cps_x10: Arc<AtomicU32>,
    pub current_macro_step: Arc<AtomicI32>,
    unopened_macro_steps: AtomicUsize,
    /// Message for the user from a background thread.
    notice: Mutex<Option<String>>,
    pub countdown_sec: Arc<AtomicU32>,
    pub countdown_is_macro: Arc<AtomicBool>,
    pub color_hits: Arc<AtomicU64>,
    pub color_template: Arc<Mutex<Option<Arc<crate::color_scan::ImageTemplate>>>>,
    pub dirty_ui: Arc<AtomicBool>,
    pub suppress_hotkeys: Arc<AtomicBool>,
    pub(crate) shutdown: Arc<AtomicBool>,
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
            bench: Arc::new(Mutex::new(BenchState::default())),
            state: Arc::new(AtomicU8::new(STATE_IDLE)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            click_count: Arc::new(AtomicU64::new(0)),
            actual_cps_x10: Arc::new(AtomicU32::new(0)),
            current_macro_step: Arc::new(AtomicI32::new(-1)),
            unopened_macro_steps: AtomicUsize::new(0),
            notice: Mutex::new(None),
            countdown_sec: Arc::new(AtomicU32::new(0)),
            countdown_is_macro: Arc::new(AtomicBool::new(false)),
            color_hits: Arc::new(AtomicU64::new(0)),
            color_template: Arc::new(Mutex::new(None)),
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
            unopened_macro_steps: self.unopened_macro_steps.load(Ordering::Relaxed),
            countdown_sec: self.countdown_sec.load(Ordering::Relaxed),
            countdown_is_macro: self.countdown_is_macro.load(Ordering::Relaxed),
        }
    }

    /// Shows `message` to the user the next time they look at Relay.
    pub fn notify(&self, message: String) {
        *lock_or_recover(&self.notice) = Some(message);
        crate::sfx::play(crate::sfx::Sound::Stop);
        self.dirty_ui.store(true, Ordering::Relaxed);
    }

    pub fn take_notice(&self) -> Option<String> {
        lock_or_recover(&self.notice).take()
    }

    pub fn stop_all(&self) {
        // Signal stop under the worker lock, then join only if the worker has
        // already exited. A worker wedged inside `SendInput` must never freeze
        // the UI or emergency-stop thread. Its handle stays in the slot and the
        // next stop/start reaps it once it finishes; starts refuse to replace a
        // live worker.
        let mut w = lock_or_recover(&self.worker);
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(ev) = &self.stop_event {
            ev.signal();
        }
        if w.as_ref().is_some_and(|h| h.is_finished()) {
            if let Some(h) = w.take() {
                let _ = h.join();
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
        let mut w = lock_or_recover(&self.worker);
        let _ = clear_finished_worker(&mut w, wait);
    }

    pub fn start_cpu_bench(self: &Arc<Self>) {
        {
            let mut b = lock_or_recover(&self.bench);
            if b.running {
                return;
            }
            b.running = true;
            b.started_at = Some(Instant::now());
            b.done = false;
            b.remaining_sec = 2.4;
        }
        self.dirty_ui.store(true, Ordering::Relaxed);
        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .spawn(move || {
                let (rec, avg_jitter, load_pct, threads) =
                    run_cpu_bench_probe(&eng.shutdown, |rem| {
                        // sync_live refreshes the bench label every 25 ms; avoid
                        // triggering heavy full sync_all calls mid-benchmark.
                        if let Ok(mut b) = eng.bench.lock() {
                            b.remaining_sec = rem;
                        }
                    });
                if eng.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(mut b) = eng.bench.lock() {
                    b.running = false;
                    b.started_at = None;
                    b.done = true;
                    b.remaining_sec = 0.0;
                    b.recommended_cps = rec;
                    b.avg_jitter_ms = avg_jitter;
                    b.cpu_load_pct = load_pct;
                    b.threads = threads;
                }
                eng.dirty_ui.store(true, Ordering::Relaxed);
            });
        if handle.is_err() {
            if let Ok(mut b) = self.bench.lock() {
                b.running = false;
                b.started_at = None;
            }
            self.dirty_ui.store(true, Ordering::Relaxed);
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
        let clicker = lock_or_recover(&self.config).clicker.clone();
        self.start_clicker_worker(clicker, min_delay_sec);
    }

    /// Runs a saved Mouse setup without changing the one shown in Relay.
    pub fn start_clicker_with(self: &Arc<Self>, clicker: ClickerConfig) {
        self.start_clicker_worker(clicker, 0);
    }

    /// Plays a saved macro without opening it. Returns whether it started.
    pub fn play_saved_macro(self: &Arc<Self>, doc: MacroDoc) -> bool {
        let steps = doc.steps.len();
        self.start_macro_worker(doc, steps, 0)
    }

    pub fn toggle_macro_play(self: &Arc<Self>) {
        let _ = self.toggle_macro_play_with_delay(0);
    }

    /// Toggles macro playback. Returns `true` only when a new playback worker
    /// was actually launched.
    pub fn toggle_macro_play_with_delay(self: &Arc<Self>, min_delay_sec: u32) -> bool {
        let cur = self.state.load(Ordering::SeqCst);
        let macro_counting = cur == STATE_COUNTDOWN
            && self.countdown_is_macro.load(Ordering::Relaxed);
        if cur == STATE_PLAYING || macro_counting {
            self.stop_all();
            return false;
        }
        self.stop_all();
        let doc = lock_or_recover(&self.macro_doc).clone();
        self.start_macro_worker(doc, 0, min_delay_sec)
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

    fn start_clicker_worker(self: &Arc<Self>, mut clicker: ClickerConfig, min_delay_sec: u32) {
        crate::win32_input::disable_power_throttling_once();
        let cfg = lock_or_recover(&self.config).clone();
        if min_delay_sec > 0 && clicker.target_mode == 0 && !cfg.safety.background_window_mode {
            clicker.start_delay_sec = clicker.start_delay_sec.max(min_delay_sec);
        }
        let safety = cfg.safety.clone();
        let settings = ClickerSettings::from_config_with_plugins(&clicker, &safety, &cfg.plugins);
        let runtime = ClickerRuntime {
            state: Arc::clone(&self.state),
            stop_flag: Arc::clone(&self.stop_flag),
            click_count: Arc::clone(&self.click_count),
            actual_cps_x10: Arc::clone(&self.actual_cps_x10),
            countdown_sec: Arc::clone(&self.countdown_sec),
            dirty_ui: Arc::clone(&self.dirty_ui),
            stop_event: self.stop_event.clone(),
        };

        let mut worker_guard = lock_or_recover(&self.worker);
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
        // Publish the initial state before the thread starts so a fast second
        // toggle/Start press sees the run and stops it instead of restarting.
        let initial_state = if settings.start_delay_sec > 0 {
            self.countdown_sec.store(settings.start_delay_sec, Ordering::Relaxed);
            STATE_COUNTDOWN
        } else if settings.is_burst {
            STATE_BURST
        } else {
            STATE_CLICKING
        };
        self.state.store(initial_state, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let handle = std::thread::Builder::new()
            .spawn(move || {
                crate::clicker_engine::run_clicker_engine(settings, runtime);
            });
        *worker_guard = match handle {
            Ok(h) => Some(h),
            Err(_) => {
                self.state.store(STATE_IDLE, Ordering::SeqCst);
                self.countdown_sec.store(0, Ordering::Relaxed);
                self.dirty_ui.store(true, Ordering::Relaxed);
                None
            }
        };
    }

    /// `unopened_steps` is 0 for the macro in the editor, else the step count of the saved one.
    fn start_macro_worker(self: &Arc<Self>, doc: MacroDoc, unopened_steps: usize, min_delay_sec: u32) -> bool {
        if doc.steps.iter().all(|s| !s.enabled) {
            return false;
        }
        let safety = lock_or_recover(&self.config).safety.clone();
        let screen_trigger_on = lock_or_recover(&self.config)
            .plugins
            .is_enabled(crate::plugins::PLUGIN_SCREEN_TRIGGER);
        let mut worker_guard = lock_or_recover(&self.worker);
        if !clear_finished_worker(&mut worker_guard, Duration::from_millis(20)) {
            return false;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        if let Some(ev) = &self.stop_event {
            ev.reset();
        }
        self.unopened_macro_steps.store(unopened_steps, Ordering::Relaxed);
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
                run_macro_loop_with_trigger(
                    &doc,
                    safety.corner_flick_failsafe,
                    bg_hwnd,
                    &eng.stop_flag,
                    &eng.current_macro_step,
                    true,
                    screen_trigger_on,
                );
                eng.state.store(STATE_IDLE, Ordering::SeqCst);
                eng.current_macro_step.store(-1, Ordering::Relaxed);
                eng.countdown_is_macro.store(false, Ordering::Relaxed);
                eng.dirty_ui.store(true, Ordering::Relaxed);
            });
        let started = handle.is_ok();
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
        started
    }

    fn start_record_worker(self: &Arc<Self>) {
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
                        if push_recorded_scroll(&mut doc.steps, turn.delta, (turn.x, turn.y), gap_ms) {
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
                let Some(scanner) = crate::color_scan::Scanner::new() else {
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
                                        crate::storage::load_mouse_slot(&color_cfg.mouse_target_name)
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
                                crate::clicker_engine::run_clicker_engine(s, rt);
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

    fn spawn_hotkey_monitor(eng: Arc<Self>) {
        let _ = std::thread::Builder::new()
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
                    let (hk, clicker_trig, trigger_on) = {
                        let c = lock_or_recover(&eng.config);
                        (
                            c.hotkeys.clone(),
                            c.clicker.trigger_mode,
                            c.plugins.is_enabled(crate::plugins::PLUGIN_SCREEN_TRIGGER),
                        )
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
                    let d_color = trigger_on && hit(hk.color_toggle);

                    if d_stop && !prev_stop {
                        eng.stop_all();
                        hold_active = false;
                    } else {
                        if clicker_trig == 1 {
                            if d_click && !prev_click {
                                if eng.state.load(Ordering::SeqCst) == STATE_IDLE {
                                    eng.toggle_clicker();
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

fn whole_screen() -> crate::color_scan::Area {
    let vs = VirtualScreen::current();
    (vs.x, vs.y, vs.w, vs.h)
}

/// Finds text on screen, logging each new OCR problem once.
fn find_text_logged(
    scanner: &crate::color_scan::Scanner,
    area: crate::color_scan::Area,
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
                        crate::color_scan::load_template()
                    } else {
                        None
                    };
                    let scanner = crate::color_scan::Scanner::new();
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

/// Real-time hardware & OS measurements collected during the benchmark (zero hardcoded CPU models).
#[derive(Clone, Copy, Debug)]
pub struct CpuProbeMetrics {
    pub free_threads: f64,  // logical_threads * (1.0 - live_cpu_load)
    pub p95_wake_ms: f64,   // 95th-percentile OS 1ms sleep wake latency (captures timer/DPC/load)
    pub click_path_us: f64, // measured Win32 kernel query + L3 cache round-trip cost (us)
    pub cpu_load_frac: f64, // live system-wide CPU utilization (0.0..=1.0)
}

/// Computes safe non-freezing CPS purely from measured OS wake latency, Win32/cache path cost,
/// and live free thread headroom — no hardcoded CPU reference models.
pub fn compute_safe_cps_from_metrics(m: CpuProbeMetrics) -> f64 {
    // 1. Scheduler non-bunching floor: interval must stay comfortably above p95 OS wake latency
    //    so clicks never pile up into game-freezing bursts.
    let wake_floor_ms = (m.p95_wake_ms.clamp(0.5, 25.0)) * 2.65;

    // 2. Win32 kernel + cache + foreground message-pump cost per click:
    //    SendInput + csrss + hook chain + game WM_LBUTTONDOWN/UP takes ~54x a single safe Win32+cache probe.
    let dispatch_cost_ms = (m.click_path_us.clamp(1.0, 2000.0) * 54.0) / 1000.0;

    // 3. Base safe interval is bounded by whichever bottleneck is slower (scheduler or kernel/cache).
    let base_interval_ms = wake_floor_ms.max(dispatch_cost_ms);

    // 4. Parallel headroom: games + DWM + OS need spare free threads; saturates sublinearly
    //    because Windows input dispatch has serial kernel stages.
    let free = m.free_threads.clamp(0.5, 64.0);
    let headroom = (free / (free + 4.0)).clamp(0.15, 0.94);

    // 5. Live CPU utilization reserve: scale down linearly when the system is already busy (e.g. game open).
    let load = m.cpu_load_frac.clamp(0.0, 0.95);
    let load_reserve = (1.0 - load).clamp(0.10, 1.0);

    let raw_cps = (1000.0 / base_interval_ms) * headroom * load_reserve;
    raw_cps.clamp(15.0, 300.0)
}

fn measure_live_cpu_load(stop: &AtomicBool, duration_ms: u64) -> f64 {
    let Some((i0, t0)) = system_cpu_times() else {
        return 0.0;
    };
    if !sleep_interruptible(duration_ms, stop) {
        return 0.0;
    }
    let Some((i1, t1)) = system_cpu_times() else {
        return 0.0;
    };
    let dt = t1.saturating_sub(t0);
    let di = i1.saturating_sub(i0);
    if dt == 0 {
        return 0.0;
    }
    (1.0 - (di as f64 / dt as f64)).clamp(0.0, 1.0)
}

/// Measures 95th-percentile OS 1ms sleep wake latency under `timeBeginPeriod(1)`.
/// Directly reflects current scheduler contention, DPC latency, power plan, and background load.
fn measure_os_p95_wake_ms(stop: &AtomicBool, samples: usize) -> f64 {
    let mut wakes = Vec::with_capacity(samples);
    for _ in 0..samples {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(1));
        wakes.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    if wakes.is_empty() {
        return 2.0;
    }
    wakes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((wakes.len() as f64 * 0.95) as usize).min(wakes.len() - 1);
    wakes[idx]
}

/// Measures real per-operation Win32 kernel transition + L3/RAM cache-line + ALU cost (in us).
/// Captures single-core IPC/clock, cache/RAM latency, and Windows kernel/VBS overhead with zero side effects.
fn measure_click_path_us(stop: &AtomicBool, duration_ms: u64) -> f64 {
    const LEN: usize = 512 * 1024; // 4 MB working set (exceeds L2, hits L3/RAM)
    const MASK: usize = LEN - 1;
    let mut buf: Vec<u64> = (0..LEN as u64)
        .map(|i| i.wrapping_mul(0x517C_C1B7_2722_0A95))
        .collect();
    let t0 = Instant::now();
    let mut idx: usize = 0;
    let mut acc: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut ops: u64 = 0;
    while t0.elapsed().as_millis() < duration_ms as u128 {
        if stop.load(Ordering::Relaxed) {
            return 50.0;
        }
        for _ in 0..32 {
            let (x, y) = get_cursor_pos();
            let _k = is_vk_down(0x1B);
            // 16 prime-strided cache touches per Win32 round-trip (models input hook + queue touch)
            for _ in 0..16 {
                let v = buf[idx];
                acc = xorshift64(acc ^ v ^ ((x as u64) << 16) ^ (y as u64));
                buf[idx] = acc;
                idx = (idx.wrapping_add(4099) ^ (v as usize & 31)) & MASK;
            }
            ops += 1;
        }
    }
    std::hint::black_box((acc, buf[idx]));
    let elapsed_us = t0.elapsed().as_secs_f64() * 1_000_000.0;
    if ops == 0 {
        50.0
    } else {
        elapsed_us / ops as f64
    }
}

/// First-principles CPU, OS latency, and live-load benchmark for safe non-freezing CPS.
/// Returns `(recommended_smooth_cps, mean_jitter_ms, cpu_load_pct, cpu_threads)`.
pub fn run_cpu_bench_probe(
    stop: &AtomicBool,
    mut on_progress: impl FnMut(f32),
) -> (f64, f64, f64, usize) {
    let _timer = HighResTimerGuard::new();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    const LOAD_STEP_MS: u64 = 400;
    const PATH_STEP_MS: u64 = 350;
    const PACER_STEP_MS: u64 = 400;
    const TOTAL_SEC: f32 = 2.4;

    // Phase 1 (0.4s): sample quiet system-wide CPU utilization via GetSystemTimes
    on_progress(TOTAL_SEC);
    let cpu_load_frac = measure_live_cpu_load(stop, LOAD_STEP_MS);
    let cpu_load_pct = (cpu_load_frac * 100.0).round();
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    // Phase 2 (~0.25s): measure real OS 1ms sleep p95 wake latency (scheduler + DPC + power plan)
    on_progress(TOTAL_SEC - 0.40);
    let p95_wake_ms = measure_os_p95_wake_ms(stop, 100);
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    // Phase 3 (0.35s): measure real Win32 kernel + L3 cache + ALU click-path cost
    on_progress(TOTAL_SEC - 0.70);
    let click_path_us = measure_click_path_us(stop, PATH_STEP_MS);
    if stop.load(Ordering::Relaxed) {
        return (60.0, 1.0, cpu_load_pct, threads);
    }

    let metrics = CpuProbeMetrics {
        free_threads: (threads as f64) * (1.0 - cpu_load_frac),
        p95_wake_ms,
        click_path_us,
        cpu_load_frac,
    };
    let est_cps = compute_safe_cps_from_metrics(metrics);

    // Phase 4 (1.2s): live 3-tier pacer verification at 60%, 85%, 100% of est_cps
    let tiers = [
        (est_cps * 0.60).clamp(15.0, 300.0),
        (est_cps * 0.85).clamp(15.0, 300.0),
        est_cps,
    ];
    let mut best_smooth_cps: f64 = (est_cps * 0.50).clamp(15.0, 300.0);
    let mut best_jitter_ms: f64 = 1.0;

    for (idx, &target_cps) in tiers.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return (best_smooth_cps, best_jitter_ms, cpu_load_pct, threads);
        }
        let rem = (TOTAL_SEC - 1.15 - (idx as f32) * (PACER_STEP_MS as f32) / 1000.0).max(0.0);
        on_progress(rem);

        let target_us = (1_000_000.0 / target_cps).round() as u64;
        let target_ms = 1000.0 / target_cps;
        let step_start = Instant::now();
        let mut next_tick = step_start;
        let mut last_tick = step_start;
        let mut ticks: u32 = 0;
        let mut jitter_sum_ms: f64 = 0.0;
        let mut stalls: u32 = 0;

        while step_start.elapsed().as_millis() < PACER_STEP_MS as u128 {
            if stop.load(Ordering::Relaxed) {
                return (best_smooth_cps, best_jitter_ms, cpu_load_pct, threads);
            }
            next_tick += Duration::from_micros(target_us);
            let now = Instant::now();
            if next_tick > now {
                let rem_us = (next_tick - now).as_micros() as u64;
                if rem_us > 400 {
                    std::thread::sleep(Duration::from_micros(rem_us - 250));
                }
                while Instant::now() < next_tick {
                    std::hint::spin_loop();
                }
            }
            let fired = Instant::now();
            let dt_ms = (fired - last_tick).as_secs_f64() * 1000.0;
            last_tick = fired;
            let err_ms = (dt_ms - target_ms).abs();
            jitter_sum_ms += err_ms;
            if dt_ms > target_ms * 2.5 + 1.5 {
                stalls += 1;
            }
            ticks += 1;
        }

        let elapsed_s = step_start.elapsed().as_secs_f64().max(0.05);
        let achieved_cps = ticks as f64 / elapsed_s;
        let mean_jitter = if ticks > 0 {
            jitter_sum_ms / ticks as f64
        } else {
            target_ms
        };

        let jitter_ok = mean_jitter <= (target_ms * 0.30).max(0.45);
        let stalls_ok = stalls <= (ticks / 25).max(1);
        let rate_ok = achieved_cps >= target_cps * 0.92;

        if rate_ok && jitter_ok && stalls_ok {
            best_smooth_cps = target_cps;
            best_jitter_ms = mean_jitter;
        } else {
            break;
        }
    }

    let rec = ((best_smooth_cps / 5.0).round() * 5.0).clamp(15.0, 300.0);
    (rec, best_jitter_ms, cpu_load_pct, threads)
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
    fn cpu_bench_measures_live_os_and_hardware_metrics() {
        let stop = AtomicBool::new(false);
        let (rec, jitter, load_pct, threads) = run_cpu_bench_probe(&stop, |_| {});
        assert!(threads >= 1);
        assert!(
            (0.0..=100.0).contains(&load_pct),
            "unexpected load {load_pct}%"
        );
        assert!(
            (0.0..20.0).contains(&jitter),
            "unexpected jitter {jitter}ms"
        );
        assert!((15.0..=300.0).contains(&rec), "unexpected rec CPS {rec}");
    }

    #[test]
    fn cpu_bench_responds_to_load_latency_and_headroom() {
        let idle = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 11.5,
            p95_wake_ms: 1.5,
            click_path_us: 15.0,
            cpu_load_frac: 0.03,
        });
        let busy_game = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 7.2,
            p95_wake_ms: 2.2,
            click_path_us: 18.0,
            cpu_load_frac: 0.40,
        });
        let weak_laptop = compute_safe_cps_from_metrics(CpuProbeMetrics {
            free_threads: 3.0,
            p95_wake_ms: 3.5,
            click_path_us: 45.0,
            cpu_load_frac: 0.25,
        });
        assert!(
            idle > busy_game,
            "busy game ({busy_game}) should recommend less than idle ({idle})"
        );
        assert!(
            busy_game > weak_laptop,
            "weak laptop ({weak_laptop}) should recommend less than busy desktop ({busy_game})"
        );
        assert!(
            (150.0..=200.0).contains(&idle),
            "idle mid-range desktop should land near ~180 CPS, got {idle}"
        );
        assert!(
            (15.0..=80.0).contains(&weak_laptop),
            "unexpected weak laptop CPS {weak_laptop}"
        );
    }

    #[test]
    fn cps_has_no_upper_cap() {
        use crate::types::{format_cps_value, format_interval_ms, ClickerConfig, FALLBACK_CPS};
        let mut cfg = ClickerConfig {
            cps: 500.0,
            ..Default::default()
        };
        assert!((cfg.effective_cps() - 500.0).abs() < 1e-6);
        assert_eq!(format_cps_value(500.0), "500");
        assert_eq!(format_interval_ms(500.0), "2.0");

        // Legacy 0, negative, and non-finite stored rates safely fall back to 10.0 CPS (100 ms).
        for raw in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            cfg.cps = raw;
            assert_eq!(cfg.effective_cps(), FALLBACK_CPS);
        }
        assert_eq!(format_cps_value(0.0), "10.0");
        assert_eq!(format_interval_ms(0.0), "100");

        // There is no upper cap: any positive rate is kept as entered.
        cfg.cps = 5000.0;
        assert!((cfg.effective_cps() - 5000.0).abs() < 1e-6);
        assert_eq!(format_cps_value(5000.0), "5000");
        assert_eq!(format_interval_ms(5000.0), "0.20");

        cfg.cps = 100_000.0;
        assert!((cfg.effective_cps() - 100_000.0).abs() < 1e-6);
        assert_eq!(format_cps_value(100_000.0), "100000");
        assert_eq!(format_interval_ms(100_000.0), "0.01");

        cfg.cps = 1_000_000.0;
        assert_eq!(format_interval_ms(1_000_000.0), "0.001");
        cfg.cps = 100_000_000.0;
        assert_eq!(format_interval_ms(100_000_000.0), "<0.0001");

        // The lowest rate is still clamped to MIN_CPS.
        cfg.cps = 0.01;
        assert!((cfg.effective_cps() - 0.1).abs() < 1e-9);

        // An optional Speed cap limits any rate, and can be set above 2000 too.
        cfg.cps = 5000.0;
        cfg.speed_cap_cps = 800.0;
        assert!((cfg.effective_cps() - 800.0).abs() < 1e-6);
        cfg.speed_cap_cps = 2500.0;
        assert!((cfg.effective_cps() - 2500.0).abs() < 1e-6);
        cfg.speed_cap_cps = 10_000.0;
        assert!((cfg.effective_cps() - 5000.0).abs() < 1e-6);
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

    #[test]
    fn lock_or_recover_survives_poisoned_mutex() {
        let m = Arc::new(Mutex::new(42u32));
        let m2 = Arc::clone(&m);
        let _ = std::thread::spawn(move || {
            let mut g = m2.lock().unwrap();
            *g = 7;
            panic!("intentional poison");
        })
        .join();
        assert!(m.is_poisoned());
        assert_eq!(*lock_or_recover(&m), 7);
    }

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
        assert!(push_recorded_scroll(&mut steps, -120, (5, 6), 900));
        assert!(push_recorded_scroll(&mut steps, -120, (5, 7), 60));
        assert!(push_recorded_scroll(&mut steps, 120, (5, 7), 60));
        let kinds: Vec<_> = steps.iter().map(|s| (s.step_type, s.scroll_delta, s.delay_ms)).collect();
        assert_eq!(kinds, [(4, -240, 100), (0, 0, 60), (4, 120, 100)]);
        assert_eq!((steps[0].x, steps[0].y), (5, 6));

        let max = crate::storage::MAX_IMPORT_STEPS;
        let mut full = vec![MacroStep::default(); max - 1];
        assert_eq!(push_recorded_step(&mut full, MacroStep::default(), 500), None);
        assert_eq!(push_recorded_step(&mut full, MacroStep::default(), 0), Some(max - 1));
        assert_eq!(full.len(), max);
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
