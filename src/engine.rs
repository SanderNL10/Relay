use crate::types::{
    AppConfig, HotkeyBind, LiveStats, MacroDoc, MacroStep, STATE_BURST,
    STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE, STATE_PLAYING, STATE_RECORDING,
};
use crate::win32_input::{
    current_modifiers, get_cursor_pos, is_vk_down, mouse_button_down, mouse_button_up, mouse_click,
    mouse_scroll, move_mouse_abs, post_bg_click, post_bg_key, press_key_combo, sleep_interruptible,
    type_unicode_text, HighResTimerGuard,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct BenchState {
    pub running: bool,
    pub remaining_sec: f32,
    pub recommended_cps: f64,
    pub avg_jitter_ms: f64,
    pub threads: usize,
    pub done: bool,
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
    pub countdown_sec: Arc<AtomicU32>,
    #[allow(dead_code)]
    pub self_hwnd: Arc<AtomicIsize>,
    pub dirty_ui: Arc<AtomicBool>,
    pub suppress_hotkeys: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Engine {
    pub fn new(config: AppConfig, macro_doc: MacroDoc) -> Arc<Self> {
        let eng = Arc::new(Self {
            config: Arc::new(Mutex::new(config)),
            macro_doc: Arc::new(Mutex::new(macro_doc)),
            bench: Arc::new(Mutex::new(BenchState::default())),
            state: Arc::new(AtomicU8::new(STATE_IDLE)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            click_count: Arc::new(AtomicU64::new(0)),
            actual_cps_x10: Arc::new(AtomicU32::new(0)),
            current_macro_step: Arc::new(AtomicI32::new(-1)),
            countdown_sec: Arc::new(AtomicU32::new(0)),
            self_hwnd: Arc::new(AtomicIsize::new(0)),
            dirty_ui: Arc::new(AtomicBool::new(false)),
            suppress_hotkeys: Arc::new(AtomicBool::new(false)),
            shutdown: Arc::new(AtomicBool::new(false)),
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
        }
    }

    pub fn stop_all(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(mut w) = self.worker.lock() {
            if let Some(h) = w.take() {
                let _ = h.join();
            }
        }
        self.state.store(STATE_IDLE, Ordering::SeqCst);
        self.current_macro_step.store(-1, Ordering::Relaxed);
        self.actual_cps_x10.store(0, Ordering::Relaxed);
        self.dirty_ui.store(true, Ordering::Relaxed);
    }

    pub fn start_cpu_bench(self: &Arc<Self>) {
        {
            let mut b = self.bench.lock().unwrap();
            if b.running {
                return;
            }
            b.running = true;
            b.done = false;
            b.remaining_sec = 2.4;
        }
        self.dirty_ui.store(true, Ordering::Relaxed);
        let eng = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let (rec, avg_jitter, threads) = run_cpu_bench_probe(&eng.shutdown, |rem| {
                    if let Ok(mut b) = eng.bench.lock() {
                        b.remaining_sec = rem;
                    }
                    eng.dirty_ui.store(true, Ordering::Relaxed);
                });
                if eng.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(mut b) = eng.bench.lock() {
                    b.running = false;
                    b.done = true;
                    b.remaining_sec = 0.0;
                    b.recommended_cps = rec;
                    b.avg_jitter_ms = avg_jitter;
                    b.threads = threads;
                }
                eng.dirty_ui.store(true, Ordering::Relaxed);
            });
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.stop_all();
    }

    pub fn toggle_clicker(self: &Arc<Self>) {
        let cur = self.state.load(Ordering::SeqCst);
        if matches!(cur, STATE_COUNTDOWN | STATE_CLICKING | STATE_BURST) {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_clicker_worker();
    }

    pub fn toggle_macro_play(self: &Arc<Self>) {
        let cur = self.state.load(Ordering::SeqCst);
        if cur == STATE_PLAYING {
            self.stop_all();
            return;
        }
        self.stop_all();
        self.start_macro_worker();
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

    fn start_clicker_worker(self: &Arc<Self>) {
        let cfg = self.config.lock().unwrap().clone();
        let clicker = cfg.clicker.clone();
        let safety = cfg.safety.clone();
        self.stop_flag.store(false, Ordering::SeqCst);
        self.click_count.store(0, Ordering::Relaxed);
        self.actual_cps_x10.store(0, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
            let _timer = HighResTimerGuard::new();
            if clicker.start_delay_sec > 0 {
                eng.state.store(STATE_COUNTDOWN, Ordering::SeqCst);
                for rem in (1..=clicker.start_delay_sec).rev() {
                    eng.countdown_sec.store(rem, Ordering::Relaxed);
                    eng.dirty_ui.store(true, Ordering::Relaxed);
                    if !sleep_interruptible(1000, &eng.stop_flag) {
                        eng.state.store(STATE_IDLE, Ordering::SeqCst);
                        return;
                    }
                }
                eng.countdown_sec.store(0, Ordering::Relaxed);
            }

            let is_burst = clicker.trigger_mode == 2;
            eng.state.store(if is_burst { STATE_BURST } else { STATE_CLICKING }, Ordering::SeqCst);
            eng.dirty_ui.store(true, Ordering::Relaxed);

            if clicker.action == 3 {
                // Hold mode
                if clicker.target_mode == 1 {
                    move_mouse_abs(clicker.fixed_x, clicker.fixed_y);
                }
                mouse_button_down(clicker.button);
                let start = Instant::now();
                while !eng.stop_flag.load(Ordering::Relaxed) {
                    if safety.corner_flick_failsafe {
                        let (cx, cy) = get_cursor_pos();
                        if cx <= 4 && cy <= 4 {
                            break;
                        }
                    }
                    if clicker.repeat_mode == 2
                        && start.elapsed().as_secs() >= clicker.repeat_seconds.max(1) as u64
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                mouse_button_up(clicker.button);
                eng.state.store(STATE_IDLE, Ordering::SeqCst);
                eng.dirty_ui.store(true, Ordering::Relaxed);
                return;
            }

            let eff_cps = clicker.effective_cps();
            let base_interval_ms = (1000.0 / eff_cps).max(1.0);
            let start = Instant::now();
            let mut rng: u64 = 0x9E37_79B9_7F4A_7C15 ^ (start.elapsed().as_nanos() as u64);
            let mut next_tick = Instant::now();
            let mut clicks: u64 = 0;
            let mut multi_idx: usize = 0;

            loop {
                if eng.stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if safety.corner_flick_failsafe {
                    let (cx, cy) = get_cursor_pos();
                    if cx <= 4 && cy <= 4 {
                        break;
                    }
                }
                if is_burst && clicks >= clicker.burst_count.max(1) as u64 {
                    break;
                }
                if !is_burst && clicker.repeat_mode == 1 && clicks >= clicker.repeat_count.max(1) as u64 {
                    break;
                }
                if !is_burst
                    && clicker.repeat_mode == 2
                    && start.elapsed().as_secs() >= clicker.repeat_seconds.max(1) as u64
                {
                    break;
                }

                let use_abs = clicker.target_mode == 1
                    || (clicker.target_mode == 2 && !clicker.multi_points.is_empty());
                let (mut tx, mut ty) = if clicker.target_mode == 2 && !clicker.multi_points.is_empty() {
                    let pt = clicker.multi_points[multi_idx % clicker.multi_points.len()];
                    multi_idx = multi_idx.wrapping_add(1);
                    pt
                } else {
                    (clicker.fixed_x, clicker.fixed_y)
                };
                if clicker.humanize && use_abs {
                    rng = xorshift64(rng);
                    tx += ((rng % 5) as i32) - 2;
                    rng = xorshift64(rng);
                    ty += ((rng % 5) as i32) - 2;
                }

                let taps = match clicker.action {
                    1 => 2,
                    2 => 3,
                    _ => 1,
                };
                for t in 0..taps {
                    if safety.background_window_mode && safety.target_hwnd != 0 {
                        let (px, py) = if use_abs { (tx, ty) } else { get_cursor_pos() };
                        post_bg_click(safety.target_hwnd, clicker.button, px, py);
                    } else {
                        if use_abs {
                            move_mouse_abs(tx, ty);
                        }
                        mouse_click(clicker.button, 0, &eng.stop_flag);
                    }
                    if t + 1 < taps {
                        let _ = sleep_interruptible(25, &eng.stop_flag);
                    }
                }

                clicks += 1;
                eng.click_count.store(clicks, Ordering::Relaxed);
                let elapsed_s = start.elapsed().as_secs_f64().max(0.05);
                eng.actual_cps_x10.store(((clicks as f64 / elapsed_s) * 10.0) as u32, Ordering::Relaxed);

                let mut wait_ms = base_interval_ms;
                if clicker.humanize {
                    rng = xorshift64(rng);
                    let jitter = ((rng % 25) as f64 - 12.0) / 100.0; // -12%..+12%
                    wait_ms = (base_interval_ms * (1.0 + jitter)).max(1.0);
                }
                next_tick += Duration::from_micros((wait_ms * 1000.0) as u64);
                let now = Instant::now();
                if next_tick > now {
                    let rem_ms = (next_tick - now).as_millis() as u64;
                    if rem_ms > 2 {
                        if !sleep_interruptible(rem_ms, &eng.stop_flag) {
                            break;
                        }
                    } else {
                        while Instant::now() < next_tick && !eng.stop_flag.load(Ordering::Relaxed) {
                            std::thread::yield_now();
                        }
                    }
                } else if now - next_tick > Duration::from_millis(50) {
                    next_tick = now;
                }
            }

            eng.state.store(STATE_IDLE, Ordering::SeqCst);
            eng.actual_cps_x10.store(0, Ordering::Relaxed);
            eng.dirty_ui.store(true, Ordering::Relaxed);
        });
        *self.worker.lock().unwrap() = handle.ok();
    }

    fn start_macro_worker(self: &Arc<Self>) {
        let doc = self.macro_doc.lock().unwrap().clone();
        if doc.steps.iter().all(|s| !s.enabled) {
            return;
        }
        let safety = self.config.lock().unwrap().safety.clone();
        self.stop_flag.store(false, Ordering::SeqCst);
        self.state.store(STATE_PLAYING, Ordering::SeqCst);
        self.dirty_ui.store(true, Ordering::Relaxed);

        let eng = Arc::clone(self);
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
            let _timer = HighResTimerGuard::new();
            run_macro_loop(
                &doc,
                safety.corner_flick_failsafe,
                &eng.stop_flag,
                &eng.current_macro_step,
                true,
            );
            eng.state.store(STATE_IDLE, Ordering::SeqCst);
            eng.current_macro_step.store(-1, Ordering::Relaxed);
            eng.dirty_ui.store(true, Ordering::Relaxed);
        });
        *self.worker.lock().unwrap() = handle.ok();
    }

    fn start_record_worker(self: &Arc<Self>) {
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
            // Snapshot currently held keys so hotkey release isn't recorded
            for vk in 1..255 {
                prev_down[vk] = is_vk_down(vk as i32);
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

                    if down && !was {
                        if (vk == rec_hk.vk && mods == rec_hk.modifiers)
                            || (vk == stop_hk.vk && mods == stop_hk.modifiers)
                        {
                            continue;
                        }
                        let gap_ms = last_event.elapsed().as_millis() as u32;
                        last_event = Instant::now();

                        let step = if matches!(vk, 0x01 | 0x02 | 0x04) {
                            let (x, y) = get_cursor_pos();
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
                            doc.steps.push(step);
                        }
                        eng.dirty_ui.store(true, Ordering::Relaxed);
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            eng.state.store(STATE_IDLE, Ordering::SeqCst);
            eng.dirty_ui.store(true, Ordering::Relaxed);
        });
        *self.worker.lock().unwrap() = handle.ok();
    }

    fn spawn_hotkey_monitor(eng: Arc<Self>) {
        let _ = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let mut prev_click = false;
                let mut prev_rec = false;
                let mut prev_play = false;
                let mut prev_stop = false;
                let mut last_afk = Instant::now();

                while !eng.shutdown.load(Ordering::Relaxed) {
                    if eng.suppress_hotkeys.load(Ordering::Relaxed) {
                        prev_click = false;
                        prev_rec = false;
                        prev_play = false;
                        prev_stop = false;
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }

                    // Copy only scalar fields — zero heap allocation per poll
                    let (hk, clicker_trig, afk_on, afk_sec, target_hwnd) = {
                        let c = eng.config.lock().unwrap();
                        (
                            c.hotkeys.clone(),
                            c.clicker.trigger_mode,
                            c.safety.anti_afk_enabled,
                            c.safety.anti_afk_interval_sec,
                            c.safety.target_hwnd,
                        )
                    };
                    let mods = current_modifiers();

                    let hit = |b: HotkeyBind| b.vk != 0 && is_vk_down(b.vk as i32) && mods == b.modifiers;

                    let d_stop = hit(hk.emergency_stop);
                    let d_click = hit(hk.clicker_toggle);
                    let d_rec = hit(hk.macro_record);
                    let d_play = hit(hk.macro_play);

                    if d_stop && !prev_stop {
                        eng.stop_all();
                    } else if clicker_trig == 1 {
                        if d_click && !prev_click {
                            if eng.state.load(Ordering::SeqCst) == STATE_IDLE {
                                eng.start_clicker_worker();
                            }
                        } else if !d_click && prev_click {
                            if matches!(eng.state.load(Ordering::SeqCst), STATE_COUNTDOWN | STATE_CLICKING) {
                                eng.stop_all();
                            }
                        }
                    } else if d_click && !prev_click {
                        eng.toggle_clicker();
                    }

                    if d_rec && !prev_rec {
                        eng.toggle_macro_record();
                    }
                    if d_play && !prev_play {
                        eng.toggle_macro_play();
                    }

                    prev_stop = d_stop;
                    prev_click = d_click;
                    prev_rec = d_rec;
                    prev_play = d_play;

                    if afk_on
                        && eng.state.load(Ordering::Relaxed) == STATE_IDLE
                        && last_afk.elapsed().as_secs() >= afk_sec.max(5) as u64
                    {
                        last_afk = Instant::now();
                        if target_hwnd != 0 {
                            post_bg_key(target_hwnd, hk.anti_afk_key.vk);
                        } else {
                            press_key_combo(hk.anti_afk_key.vk, hk.anti_afk_key.modifiers, 20, &eng.shutdown);
                        }
                    }

                    std::thread::sleep(Duration::from_millis(15));
                }
            });
    }
}

pub fn run_macro_loop(
    doc: &MacroDoc,
    corner_failsafe: bool,
    stop: &AtomicBool,
    current_step: &AtomicI32,
    emit_input: bool,
) -> u32 {
    let pb = &doc.playback;
    let speed = pb.speed_multiplier.clamp(0.1, 10.0);
    let start = Instant::now();
    let mut loops_done: u32 = 0;
    let mut rng: u64 = 0xD1B5_4A32_D192_ED03;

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
                let mut wait = (s.delay_ms as f64 / speed).round() as u64;
                if pb.humanize && wait >= 10 {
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
            let hold = if s.hold_ms > 0 { s.hold_ms } else { pb.default_key_hold_ms };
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
                if emit_input {
                    match s.step_type {
                        1 => {
                            move_mouse_abs(s.x, s.y);
                            mouse_click(s.button, hold_scaled, stop);
                        }
                        2 => press_key_combo(s.vk_code, s.modifiers, hold_scaled, stop),
                        3 => type_unicode_text(&s.text, stop),
                        4 => mouse_scroll(s.scroll_delta),
                        _ => {}
                    }
                } else if hold_scaled > 0 {
                    if !sleep_interruptible(hold_scaled as u64, stop) {
                        break;
                    }
                }

                if gap_scaled > 0 && (r + 1 < reps || !next_is_delay) {
                    if !sleep_interruptible(gap_scaled, stop) {
                        break;
                    }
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

/// Escalating multi-rate pacer benchmark using the clicker's actual hybrid sleep+yield loop.
/// Returns `(recommended_smooth_cps, mean_jitter_ms, cpu_threads)`.
pub fn run_cpu_bench_probe(
    stop: &AtomicBool,
    mut on_progress: impl FnMut(f32),
) -> (f64, f64, usize) {
    let _timer = HighResTimerGuard::new();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    // Escalating CPS tiers (300ms each = 2.4s total)
    const TIERS: [f64; 8] = [50.0, 100.0, 150.0, 180.0, 220.0, 260.0, 320.0, 400.0];
    const STEP_MS: u64 = 300;
    let total_sec = (TIERS.len() as f32) * (STEP_MS as f32) / 1000.0;

    let mut best_smooth_cps: f64 = 30.0;
    let mut best_jitter_ms: f64 = 1.0;

    for (idx, &target_cps) in TIERS.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return (best_smooth_cps, best_jitter_ms, threads);
        }
        let rem = (total_sec - (idx as f32) * (STEP_MS as f32) / 1000.0).max(0.0);
        on_progress(rem);

        let target_us = (1_000_000.0 / target_cps).round() as u64;
        let target_ms = 1000.0 / target_cps;
        let step_start = Instant::now();
        let mut next_tick = step_start;
        let mut last_tick = step_start;
        let mut ticks: u32 = 0;
        let mut jitter_sum_ms: f64 = 0.0;
        let mut stalls: u32 = 0;

        while step_start.elapsed().as_millis() < STEP_MS as u128 {
            if stop.load(Ordering::Relaxed) {
                return (best_smooth_cps, best_jitter_ms, threads);
            }
            next_tick += Duration::from_micros(target_us);
            let now = Instant::now();
            if next_tick > now {
                let rem_us = (next_tick - now).as_micros() as u64;
                if rem_us > 2_500 {
                    std::thread::sleep(Duration::from_micros(rem_us - 1_500));
                }
                while Instant::now() < next_tick {
                    std::thread::yield_now();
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

        // Smooth tier pass: >=92% throughput, low jitter relative to interval, <4% stall rate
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

    // Reserve headroom so games & OS input remain responsive (higher headroom on fewer cores)
    let headroom = match threads {
        0..=2 => 0.70,
        3..=4 => 0.78,
        5..=8 => 0.85,
        _ => 0.90,
    };
    let max_cap = if threads >= 8 { 350.0 } else if threads >= 4 { 220.0 } else { 140.0 };
    let rec = ((best_smooth_cps * headroom / 5.0).round() * 5.0).clamp(15.0, max_cap);
    (rec, best_jitter_ms, threads)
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
        let loops = run_macro_loop(&doc, false, &stop, &cur, false);
        let elapsed = t0.elapsed().as_millis();
        assert_eq!(loops, 4);
        assert!(elapsed >= 25, "expected anti-freeze floor pacing >=25ms, got {elapsed}ms");
    }

    #[test]
    fn cpu_bench_measures_smooth_cps_without_artificial_125_cap() {
        let stop = AtomicBool::new(false);
        let (rec, jitter, threads) = run_cpu_bench_probe(&stop, |_| {});
        assert!(threads >= 1);
        assert!(jitter >= 0.0 && jitter < 20.0, "unexpected jitter {jitter}ms");
        assert!(rec >= 15.0 && rec <= 350.0, "unexpected rec CPS {rec}");
    }
}
