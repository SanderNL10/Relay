//! Dedicated autoclicker engine: paced Win32 `SendInput`, Win10/Win11 hybrid
//! high-resolution scheduler, power-throttling opt-out, and RAII handle safety.

use crate::types::{
    ClickerConfig, SafetyConfig, STATE_BURST, STATE_CLICKING, STATE_COUNTDOWN, STATE_IDLE,
};
use crate::win32_input::{
    empty_input, force_button_up, get_cursor_pos_checked, in_failsafe_corner,
    is_in_failsafe_corner, is_window_valid, mouse_down_input, mouse_move_down_input,
    mouse_up_input, post_bg_click, send_inputs, sleep_interruptible, BgMouseButtonGuard,
    HighResTimerGuard, MouseButtonGuard, VirtualScreen,
};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateWaitableTimerExW, ResetEvent, SetEvent, SetWaitableTimer,
    WaitForMultipleObjects, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
};

const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
const WAIT_OBJECT_0: u32 = 0;

/// Every click sends two INPUT events: (MOVE + DOWN) or DOWN, then UP.
const INPUTS_PER_CLICK: usize = 2;
/// Existing Double/Triple tap spacing (ms).
pub const TAP_GAP_MS: u64 = 25;

/// Snapshot of all clicker settings taken once before the worker starts.
/// The hot loop only reads this struct and never locks the shared config.
#[derive(Clone, Debug)]
pub struct ClickerSettings {
    pub mode: u8, // 0 = Click, 1 = Auto-Scroll
    pub scroll_dir: u8, // 0 = Up, 1 = Down
    pub scroll_amount: u32,
    pub button: u8,
    pub taps: usize,
    pub is_hold: bool,
    pub interval_ns: u64,
    pub interval_ns_f64: f64,
    pub humanize: bool,
    pub use_abs: bool,
    pub multi_points: Vec<(i32, i32)>,
    pub multi_spots: Vec<crate::types::MultiSpot>,
    pub target_mode: u8,
    pub fixed_x: i32,
    pub fixed_y: i32,
    pub is_burst: bool,
    pub burst_limit: u64,
    pub repeat_mode: u8,
    pub repeat_limit: u64,
    pub repeat_seconds: u64,
    pub corner_failsafe: bool,
    pub start_delay_sec: u32,
    pub bg_hwnd: Option<isize>,
}

impl ClickerSettings {
    #[cfg(test)]
    pub fn from_config(clicker: &ClickerConfig, safety: &SafetyConfig) -> Self {
        Self::from_config_with_plugins(clicker, safety, &crate::types::PluginConfig::default())
    }

    pub fn from_config_with_plugins(
        clicker: &ClickerConfig,
        safety: &SafetyConfig,
        plugins: &crate::types::PluginConfig,
    ) -> Self {
        let eff_cps = clicker.effective_cps();
        let interval_ns_f64 = 1_000_000_000.0 / eff_cps;
        let interval_ns = {
            let rounded = interval_ns_f64.round();
            if rounded < 1.0 {
                1
            } else if rounded >= u64::MAX as f64 {
                u64::MAX
            } else {
                rounded as u64
            }
        };
        let taps = match clicker.action {
            1 => 2,
            2 => 3,
            _ => 1,
        };
        let is_hold = clicker.action == 3;
        let multi_on = plugins.is_enabled(crate::plugins::PLUGIN_MULTI_SPOT);
        let humanize_on = plugins.is_enabled(crate::plugins::PLUGIN_HUMANIZE);
        let target_mode = if clicker.target_mode == 2 && !multi_on {
            0
        } else {
            clicker.target_mode
        };
        let mut multi_spots = if multi_on {
            if !clicker.multi_spots.is_empty() {
                clicker.multi_spots.clone()
            } else {
                clicker
                    .multi_points
                    .iter()
                    .enumerate()
                    .map(|(i, &(x, y))| crate::types::MultiSpot {
                        x,
                        y,
                        order: (i + 1) as u32,
                        input_kind: 0,
                        button: clicker.button,
                        ..Default::default()
                    })
                    .collect()
            }
        } else {
            Vec::new()
        };
        multi_spots.sort_by_key(|s| s.order);
        let use_abs = target_mode == 1 || (target_mode == 2 && !multi_spots.is_empty());
        let bg_hwnd = if safety.background_window_mode && safety.target_hwnd != 0 {
            Some(safety.target_hwnd)
        } else {
            None
        };
        Self {
            mode: clicker.mode,
            scroll_dir: clicker.scroll_dir,
            scroll_amount: clicker.scroll_amount.clamp(1, 20),
            button: clicker.button,
            taps,
            is_hold,
            interval_ns,
            interval_ns_f64,
            humanize: clicker.humanize && humanize_on,
            use_abs,
            multi_points: if multi_on {
                clicker.multi_points.clone()
            } else {
                Vec::new()
            },
            multi_spots,
            target_mode,
            fixed_x: clicker.fixed_x,
            fixed_y: clicker.fixed_y,
            is_burst: clicker.trigger_mode == 2,
            burst_limit: clicker.burst_count.max(1) as u64,
            repeat_mode: clicker.repeat_mode,
            repeat_limit: clicker.repeat_count.max(1) as u64,
            repeat_seconds: clicker.repeat_seconds.max(1) as u64,
            corner_failsafe: safety.corner_flick_failsafe,
            start_delay_sec: clicker.start_delay_sec.min(60),
            bg_hwnd,
        }
    }
}

/// Shared atomic state written by the clicker worker and read by the UI.
pub struct ClickerRuntime {
    pub state: Arc<AtomicU8>,
    pub stop_flag: Arc<AtomicBool>,
    pub click_count: Arc<AtomicU64>,
    pub actual_cps_x10: Arc<AtomicU32>,
    pub countdown_sec: Arc<AtomicU32>,
    pub dirty_ui: Arc<AtomicBool>,
    pub stop_event: Option<Arc<StopEvent>>,
}

const VS_REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const CPS_UPDATE_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HoldTarget {
    Background(isize),
    Global,
}

#[inline]
fn resolve_hold_target(bg_hwnd: Option<isize>) -> HoldTarget {
    match bg_hwnd {
        Some(hwnd) => HoldTarget::Background(hwnd),
        None => HoldTarget::Global,
    }
}

#[inline]
fn should_refresh_vs(now: Instant, next_refresh: Instant) -> bool {
    now >= next_refresh
}

#[inline]
fn fallback_wait_ms(slice: Duration) -> u32 {
    (slice.as_nanos() / 1_000_000).clamp(1, (u32::MAX - 1) as u128) as u32
}

#[inline]
fn make_rng_seed(start: Instant) -> u64 {
    let wall_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    0x9E37_79B9_7F4A_7C15 ^ wall_ns ^ (start.elapsed().as_nanos() as u64)
}

/// Panic-safe reset of shared clicker UI/runtime state when the worker exits.
struct RunStateGuard<'a>(&'a ClickerRuntime);

impl Drop for RunStateGuard<'_> {
    fn drop(&mut self) {
        self.0.state.store(STATE_IDLE, Ordering::SeqCst);
        self.0.actual_cps_x10.store(0, Ordering::Relaxed);
        self.0.countdown_sec.store(0, Ordering::Relaxed);
        self.0.dirty_ui.store(true, Ordering::Relaxed);
    }
}

/// Manual-reset stop event wrapped with RAII `CloseHandle`.
pub struct StopEvent {
    handle: HANDLE,
}

// HANDLE is a kernel object handle; sharing it across threads for wait/signal is safe.
unsafe impl Send for StopEvent {}
unsafe impl Sync for StopEvent {}

impl StopEvent {
    pub fn new() -> Option<Self> {
        let handle = unsafe {
            CreateEventW(
                std::ptr::null(),
                1, // manual reset
                0, // initially non-signaled
                std::ptr::null(),
            )
        };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle })
        }
    }

    pub fn reset(&self) {
        unsafe {
            ResetEvent(self.handle);
        }
    }

    pub fn signal(&self) {
        unsafe {
            SetEvent(self.handle);
        }
    }

    fn raw(&self) -> HANDLE {
        self.handle
    }
}

impl Drop for StopEvent {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Anonymous high-resolution waitable timer with Windows 10 fallback.
pub struct WaitableTimer {
    handle: HANDLE,
}

impl WaitableTimer {
    pub fn new() -> Option<Self> {
        // Windows 10 1803+ / Windows 11: anonymous high-resolution timer.
        let handle = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        if !handle.is_null() {
            return Some(Self { handle });
        }
        // Older Windows 10 builds: plain anonymous waitable timer.
        let handle = unsafe {
            CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, TIMER_ALL_ACCESS)
        };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle })
        }
    }

    fn raw(&self) -> HANDLE {
        self.handle
    }

    /// Arms the timer for a relative duration. Returns false on failure.
    fn arm(&self, wait: Duration) -> bool {
        let Some(due) = relative_due_100ns(wait) else {
            return false;
        };
        let ok = unsafe {
            SetWaitableTimer(
                self.handle,
                &due,
                0,
                None,
                std::ptr::null(),
                0,
            )
        };
        ok != 0
    }
}

impl Drop for WaitableTimer {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Converts a positive relative wait into the negative 100-ns due time used by
/// `SetWaitableTimer`. Guarantees a non-zero, non-overflowing value.
fn relative_due_100ns(wait: Duration) -> Option<i64> {
    let ns = wait.as_nanos();
    if ns == 0 {
        return None;
    }
    let ticks = (ns.saturating_add(99) / 100).clamp(1, i64::MAX as u128);
    Some(-(ticks as i64))
}

fn duration_from_nanos(ns: u128) -> Option<Duration> {
    if ns == 0 {
        return None;
    }
    if ns > u64::MAX as u128 {
        Some(Duration::from_nanos(u64::MAX))
    } else {
        Some(Duration::from_nanos(ns as u64))
    }
}

/// Win10/Win11 hybrid waiter: waitable timer for long waits, `spin_loop` for the
/// final sub-millisecond stretch, and stop-event wakeup for instant stop.
pub struct HybridWaiter {
    stop_event: Option<Arc<StopEvent>>,
    timer: Option<WaitableTimer>,
}

impl HybridWaiter {
    pub fn new(stop_event: Option<Arc<StopEvent>>) -> Self {
        Self {
            stop_event,
            timer: WaitableTimer::new(),
        }
    }

    /// Waits until `deadline` or stop. Returns false if stopped.
    pub fn wait_until(&self, deadline: Instant, stop: &AtomicBool) -> bool {
        // Spin the final 420 µs to absorb Windows high-resolution waitable timer
        // overshoot (measured 320-360 µs p95 in benchmark), hitting 1000 CPS cleanly.
        const SPIN_MARGIN_NS: u128 = 420_000; // ~0.42 ms
        const TIMER_MIN_SLEEP_NS: u128 = 400_000; // ~0.4 ms
        loop {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return true;
            };
            let rem_ns = rem.as_nanos();
            if rem_ns == 0 {
                return true;
            }
            // With a timer, only arm it when the sleep part is long enough to
            // wake accurately; otherwise spin. Without a timer, use the coarse
            // 1 ms fallback only above 1.5 ms.
            let use_timer = self.timer.is_some() && rem_ns > SPIN_MARGIN_NS + TIMER_MIN_SLEEP_NS;
            let use_fallback = self.timer.is_none() && rem_ns > 1_500_000;
            if use_timer || use_fallback {
                if use_timer {
                    if let Some(timer) = &self.timer {
                        let wait_ns = rem_ns.saturating_sub(SPIN_MARGIN_NS);
                        let armed = duration_from_nanos(wait_ns)
                            .map(|wait| timer.arm(wait))
                            .unwrap_or(false);
                        if armed {
                            // With a stop event, wake on stop (index 0) or timer (index 1).
                            // Without one, wait on the timer alone and re-check stop after.
                            let (r, stop_index, timer_index) =
                                if let Some(stop_ev) = &self.stop_event {
                                    let handles = [stop_ev.raw(), timer.raw()];
                                    (
                                        unsafe {
                                            WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX)
                                        },
                                        Some(WAIT_OBJECT_0),
                                        WAIT_OBJECT_0 + 1,
                                    )
                                } else {
                                    let handles = [timer.raw()];
                                    (
                                        unsafe {
                                            WaitForMultipleObjects(1, handles.as_ptr(), 0, u32::MAX)
                                        },
                                        None,
                                        WAIT_OBJECT_0,
                                    )
                                };
                            if Some(r) == stop_index {
                                return false;
                            }
                            if r == timer_index {
                                continue;
                            }
                        }
                    }
                }
                // Fallback when the timer is unavailable or could not be armed:
                // short interruptible slices, then re-check with nanosecond deadline.
                let slice_ns = rem_ns
                    .saturating_sub(SPIN_MARGIN_NS)
                    .clamp(100_000, 1_500_000);
                let Some(slice) = duration_from_nanos(slice_ns) else {
                    return !stop.load(Ordering::Relaxed);
                };
                if !self.fallback_wait(slice, stop) {
                    return false;
                }
            } else {
                while Instant::now() < deadline {
                    if stop.load(Ordering::Relaxed) {
                        return false;
                    }
                    std::hint::spin_loop();
                }
                return !stop.load(Ordering::Relaxed);
            }
        }
    }

    fn fallback_wait(&self, slice: Duration, stop: &AtomicBool) -> bool {
        if let Some(ev) = &self.stop_event {
            let ms = fallback_wait_ms(slice);
            let handles = [ev.raw()];
            let r = unsafe { WaitForMultipleObjects(1, handles.as_ptr(), 0, ms) };
            if r == WAIT_OBJECT_0 {
                return false;
            }
            if r == u32::MAX {
                std::thread::sleep(slice);
            }
            !stop.load(Ordering::Relaxed)
        } else {
            std::thread::sleep(slice);
            !stop.load(Ordering::Relaxed)
        }
    }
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

/// Picks the target for one click cycle (multi-point cycling + humanize ±2 px).
#[inline]
fn next_target(settings: &ClickerSettings, multi_idx: &mut usize, rng: &mut u64) -> (i32, i32) {
    let (mut tx, mut ty) = if settings.target_mode == 2 && !settings.multi_spots.is_empty() {
        let len = settings.multi_spots.len();
        let sp = &settings.multi_spots[*multi_idx % len];
        *multi_idx = (*multi_idx).wrapping_add(1);
        (sp.x, sp.y)
    } else if settings.target_mode == 2 && !settings.multi_points.is_empty() {
        let len = settings.multi_points.len();
        let pt = settings.multi_points[*multi_idx % len];
        *multi_idx = (*multi_idx).wrapping_add(1);
        pt
    } else {
        (settings.fixed_x, settings.fixed_y)
    };
    if settings.humanize && settings.use_abs {
        *rng = xorshift64(*rng);
        tx = tx.wrapping_add(((*rng % 5) as i32) - 2);
        *rng = xorshift64(*rng);
        ty = ty.wrapping_add(((*rng % 5) as i32) - 2);
    }
    (tx, ty)
}

#[inline]
fn update_cps(rt: &ClickerRuntime, clicks: u64, start: Instant) {
    let elapsed_s = start.elapsed().as_secs_f64().max(0.05);
    let raw = (clicks as f64 / elapsed_s) * 10.0;
    let val = if raw.is_finite() && raw > 0.0 {
        raw.min(u32::MAX as f64) as u32
    } else {
        0
    };
    rt.actual_cps_x10.store(val, Ordering::Relaxed);
}

#[inline]
fn maybe_update_cps(
    rt: &ClickerRuntime,
    clicks: u64,
    start: Instant,
    next_update: &mut Instant,
) {
    let now = Instant::now();
    if now >= *next_update {
        update_cps(rt, clicks, start);
        *next_update = now.checked_add(CPS_UPDATE_INTERVAL).unwrap_or(now);
    }
}

/// True when `SendInput` inserted the DOWN event but not its matching UP.
fn down_is_pending(inserted: usize) -> bool {
    inserted == 1
}

/// Handles partial/blocked `SendInput` results for one click (two INPUT events)
/// so a DOWN event can never stay stuck. Returns 1 if the click's DOWN reached
/// the desktop, otherwise 0.
fn finish_dispatch(inserted: usize, button: u8, fail_streak: &mut u32) -> usize {
    let clamped = inserted.min(INPUTS_PER_CLICK);
    if down_is_pending(clamped) {
        force_button_up(button);
    }
    if clamped == INPUTS_PER_CLICK {
        *fail_streak = 0;
    } else {
        *fail_streak = fail_streak.saturating_add(1);
        // Tiny yield guard on partial dispatch so the desktop/UI stays responsive.
        std::thread::yield_now();
    }
    usize::from(clamped >= 1)
}

/// Returns the next deadline on a drift-correcting schedule. Wake lateness
/// up to half the interval is recovered on the next click, so
/// timer jitter does not permanently lower CPS. A longer stall resynchronizes
/// instead of bursting clicks to catch up. `None` means the next click is
/// already due (the caller runs a short cooldown and resyncs).
fn schedule_next_click(
    prev_due: Instant,
    click_start: Instant,
    wait_dur: Duration,
    now: Instant,
) -> Option<Instant> {
    let late = click_start.saturating_duration_since(prev_due);
    let base = if late <= wait_dur / 2 { prev_due } else { click_start };
    let target = base.checked_add(wait_dur)?;
    (target > now).then_some(target)
}

/// Waits for a paced deadline. When the corner failsafe is on, long waits are
/// split into 25 ms slices so a corner flick stops even at 0.1 CPS.
fn wait_until_paced(
    deadline: Instant,
    corner_failsafe: bool,
    waiter: &HybridWaiter,
    stop: &AtomicBool,
) -> bool {
    if !corner_failsafe {
        return waiter.wait_until(deadline, stop);
    }
    loop {
        let slice_end = Instant::now()
            .checked_add(Duration::from_millis(25))
            .map(|t| t.min(deadline))
            .unwrap_or(deadline);
        if !waiter.wait_until(slice_end, stop) {
            return false;
        }
        if slice_end >= deadline {
            return true;
        }
        if in_failsafe_corner() {
            return false;
        }
    }
}

/// Advances the drift-correcting schedule by one interval and waits until the
/// next click. On an overrun (SendInput/target stall), adds a short cooldown
/// (at most 250 µs) so a saturated queue is not hammered. Returns false if stopped
/// or the corner failsafe tripped.
fn pace_next_click(
    settings: &ClickerSettings,
    rng: &mut u64,
    click_start: Instant,
    next_due: &mut Instant,
    timed_limit: Option<Instant>,
    waiter: &HybridWaiter,
    stop: &AtomicBool,
) -> bool {
    let ns: u64 = if settings.humanize {
        *rng = xorshift64(*rng);
        let jitter = ((*rng % 25) as f64 - 12.0) / 100.0;
        let wait = (settings.interval_ns_f64 * (1.0 + jitter)).max(1.0);
        if wait.is_finite() && wait < u64::MAX as f64 {
            wait.round().max(1.0) as u64
        } else {
            settings.interval_ns.max(1)
        }
    } else {
        settings.interval_ns.max(1)
    };
    let Some(wait_dur) = duration_from_nanos(ns as u128) else {
        return !stop.load(Ordering::Relaxed);
    };
    let now = Instant::now();
    if let Some(target) = schedule_next_click(*next_due, click_start, wait_dur, now) {
        *next_due = target;
        // Do not sleep past a timed-repeat limit: wait to the limit, then let
        // the loop's top check end the run.
        let wait_end = match timed_limit {
            Some(limit) if limit < target => limit,
            _ => target,
        };
        if wait_end > now && !wait_until_paced(wait_end, settings.corner_failsafe, waiter, stop) {
            return false;
        }
        return !stop.load(Ordering::Relaxed);
    }
    // The click overran its interval (slow target, hook or SendInput). Resync
    // and pause briefly so the input queue can drain instead of being hammered.
    let cooldown = wait_dur.min(Duration::from_micros(250));
    let Some(deadline) = now.checked_add(cooldown) else {
        *next_due = now;
        return !stop.load(Ordering::Relaxed);
    };
    let wait_end = match timed_limit {
        Some(limit) if limit < deadline => limit,
        _ => deadline,
    };
    if wait_end > now && !wait_until_paced(wait_end, settings.corner_failsafe, waiter, stop) {
        return false;
    }
    *next_due = deadline;
    !stop.load(Ordering::Relaxed)
}

/// Runs the full autoclicker job on the dedicated worker thread.
pub fn run_clicker_engine(settings: ClickerSettings, rt: ClickerRuntime) {
    let _run_guard = RunStateGuard(&rt);
    let _timer_guard = HighResTimerGuard::new();
    // Avoid starving the OS when spin-waiting at >1818 CPS (intervals < 550 µs).
    if settings.interval_ns >= 550_000 {
        crate::win32_input::raise_thread_priority();
    }
    let waiter = HybridWaiter::new(rt.stop_event.clone());

    if settings.start_delay_sec > 0 {
        rt.state.store(STATE_COUNTDOWN, Ordering::SeqCst);
        for rem in (1..=settings.start_delay_sec).rev() {
            rt.countdown_sec.store(rem, Ordering::Relaxed);
            rt.dirty_ui.store(true, Ordering::Relaxed);
            let ok = match Instant::now().checked_add(Duration::from_secs(1)) {
                Some(deadline) => waiter.wait_until(deadline, &rt.stop_flag),
                None => sleep_interruptible(1000, &rt.stop_flag),
            };
            if !ok {
                return;
            }
        }
        rt.countdown_sec.store(0, Ordering::Relaxed);
    }

    rt.state.store(
        if settings.is_burst {
            STATE_BURST
        } else {
            STATE_CLICKING
        },
        Ordering::SeqCst,
    );
    rt.dirty_ui.store(true, Ordering::Relaxed);

    let start = Instant::now();
    let timed_limit = if !settings.is_burst && settings.repeat_mode == 2 {
        start.checked_add(Duration::from_secs(settings.repeat_seconds))
    } else {
        None
    };

    if settings.is_hold {
        match resolve_hold_target(settings.bg_hwnd) {
            HoldTarget::Background(hwnd) => {
                let (px, py) = if settings.target_mode == 1 {
                    (settings.fixed_x, settings.fixed_y)
                } else if let Some(pos) = get_cursor_pos_checked() {
                    pos
                } else {
                    return;
                };
                let Some(guard) = BgMouseButtonGuard::down(hwnd, settings.button, px, py) else {
                    return;
                };
                loop {
                    if rt.stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if !is_window_valid(hwnd) {
                        break;
                    }
                    if settings.corner_failsafe && in_failsafe_corner() {
                        break;
                    }
                    if timed_limit.is_some_and(|lim| Instant::now() >= lim) {
                        break;
                    }
                    if !sleep_interruptible(8, &rt.stop_flag) {
                        break;
                    }
                }
                guard.release();
            }
            HoldTarget::Global => {
                if settings.target_mode == 1 {
                    crate::win32_input::move_mouse_abs(settings.fixed_x, settings.fixed_y);
                }
                let guard = MouseButtonGuard::down(settings.button);
                loop {
                    if rt.stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if settings.corner_failsafe && in_failsafe_corner() {
                        break;
                    }
                    if timed_limit.is_some_and(|lim| Instant::now() >= lim) {
                        break;
                    }
                    if !sleep_interruptible(8, &rt.stop_flag) {
                        break;
                    }
                }
                guard.release();
            }
        }
        return;
    }

    let mut rng: u64 = make_rng_seed(start);
    let mut next_due = Instant::now();
    let mut clicks: u64 = 0;
    let mut multi_idx: usize = 0;
    let mut vs = VirtualScreen::current();
    let mut next_vs_refresh = start.checked_add(VS_REFRESH_INTERVAL).unwrap_or(start);
    let mut next_cps_update = start;
    let mut fail_streak: u32 = 0;
    let mut buf: [INPUT; INPUTS_PER_CLICK] = std::array::from_fn(|_| empty_input());
    let mut next_failsafe_check = Instant::now();

    loop {
        if rt.stop_flag.load(Ordering::Relaxed) {
            break;
        }

        // Cycle limit checks.
        if settings.is_burst {
            if clicks >= settings.burst_limit {
                break;
            }
        } else if settings.repeat_mode == 1 && clicks >= settings.repeat_limit {
            break;
        }
        if timed_limit.is_some_and(|lim| Instant::now() >= lim) {
            break;
        }
        if settings.corner_failsafe {
            let now = Instant::now();
            if now >= next_failsafe_check {
                next_failsafe_check = now
                    .checked_add(Duration::from_millis(4))
                    .unwrap_or(now);
                if get_cursor_pos_checked()
                    .is_some_and(|(cx, cy)| is_in_failsafe_corner(cx, cy, vs))
                {
                    break;
                }
            }
        }
        if settings.use_abs {
            let now = Instant::now();
            if should_refresh_vs(now, next_vs_refresh) {
                vs = VirtualScreen::current();
                next_vs_refresh = now.checked_add(VS_REFRESH_INTERVAL).unwrap_or(now);
            }
        }

        // Auto-Scroll mode (mode == 1): paced wheel scroll up/down with full failsafe support.
        if settings.mode == 1 {
            let cycle_start = Instant::now();
            let notches = settings.scroll_amount.clamp(1, 20) as i32;
            let delta = if settings.scroll_dir == 0 {
                120 * notches
            } else {
                -120 * notches
            };
            if let Some(hwnd) = settings.bg_hwnd {
                let (px, py) = get_cursor_pos_checked().unwrap_or((settings.fixed_x, settings.fixed_y));
                let _ = crate::win32_input::post_bg_scroll(hwnd, delta, px, py);
            } else {
                crate::win32_input::mouse_scroll(delta);
            }
            clicks = clicks.saturating_add(1);
            rt.click_count.store(clicks, Ordering::Relaxed);
            maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
            if !pace_next_click(
                &settings,
                &mut rng,
                cycle_start,
                &mut next_due,
                timed_limit,
                &waiter,
                &rt.stop_flag,
            ) {
                break;
            }
            continue;
        }

        // Background-window mode: keep the original PostMessage path intact.
        if let Some(hwnd) = settings.bg_hwnd {
            let cycle_start = Instant::now();
            let (tx, ty) = next_target(&settings, &mut multi_idx, &mut rng);
            let mut sent = false;
            let mut window_gone = false;
            for t in 0..settings.taps {
                if rt.stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if settings.corner_failsafe && in_failsafe_corner() {
                    rt.stop_flag.store(true, Ordering::Relaxed);
                    break;
                }
                let (px, py) = if settings.use_abs {
                    (tx, ty)
                } else if let Some(pos) = get_cursor_pos_checked() {
                    pos
                } else {
                    fail_streak = fail_streak.saturating_add(1);
                    break;
                };
                if post_bg_click(hwnd, settings.button, px, py) {
                    sent = true;
                } else if !is_window_valid(hwnd) {
                    window_gone = true;
                    break;
                } else {
                    fail_streak = fail_streak.saturating_add(1);
                }
                if t + 1 < settings.taps {
                    let Some(deadline) =
                        Instant::now().checked_add(Duration::from_millis(TAP_GAP_MS))
                    else {
                        break;
                    };
                    if !waiter.wait_until(deadline, &rt.stop_flag) {
                        break;
                    }
                }
            }
            if window_gone {
                break;
            }
            if sent {
                fail_streak = 0;
                clicks = clicks.saturating_add(1);
                rt.click_count.store(clicks, Ordering::Relaxed);
                maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
            } else if fail_streak >= 2 {
                if let Some(deadline) = Instant::now().checked_add(Duration::from_millis(1)) {
                    if !waiter.wait_until(deadline, &rt.stop_flag) {
                        break;
                    }
                }
            }
            if !pace_next_click(
                &settings,
                &mut rng,
                cycle_start,
                &mut next_due,
                timed_limit,
                &waiter,
                &rt.stop_flag,
            ) {
                break;
            }
            continue;
        }

        // Multi-tap (Double/Triple): one SendInput per tap, preserving the 25 ms gap.
        if settings.taps > 1 {
            let cycle_start = Instant::now();
            let (tx, ty) = next_target(&settings, &mut multi_idx, &mut rng);
            let mut any_sent = false;
            for t in 0..settings.taps {
                if rt.stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if settings.corner_failsafe && in_failsafe_corner() {
                    rt.stop_flag.store(true, Ordering::Relaxed);
                    break;
                }
                if settings.use_abs {
                    let (nx, ny) = vs.normalize(tx, ty);
                    buf[0] = mouse_move_down_input(nx, ny, settings.button);
                } else {
                    buf[0] = mouse_down_input(settings.button);
                }
                buf[1] = mouse_up_input(settings.button);
                let inserted = send_inputs(&buf[..INPUTS_PER_CLICK]) as usize;
                let done = finish_dispatch(inserted, settings.button, &mut fail_streak);
                if done > 0 {
                    any_sent = true;
                }
                if t + 1 < settings.taps {
                    let Some(deadline) =
                        Instant::now().checked_add(Duration::from_millis(TAP_GAP_MS))
                    else {
                        break;
                    };
                    if !waiter.wait_until(deadline, &rt.stop_flag) {
                        break;
                    }
                }
            }
            if any_sent {
                clicks = clicks.saturating_add(1);
                rt.click_count.store(clicks, Ordering::Relaxed);
                maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
            }
            if fail_streak >= 2 {
                if let Some(deadline) = Instant::now().checked_add(Duration::from_millis(1)) {
                    if !waiter.wait_until(deadline, &rt.stop_flag) {
                        break;
                    }
                }
            }
            if !pace_next_click(
                &settings,
                &mut rng,
                cycle_start,
                &mut next_due,
                timed_limit,
                &waiter,
                &rt.stop_flag,
            ) {
                break;
            }
            continue;
        }

        // Single tap: one click per `SendInput` (two INPUT events), paced to the
        // configured rate so the Windows input queue never saturates the desktop.
        // Ordered Multi-Spot execution (per-spot mouse button or keybind + per-spot delay_ms).
        if settings.target_mode == 2 && !settings.multi_spots.is_empty() {
            let cycle_start = Instant::now();
            let spot = &settings.multi_spots[multi_idx % settings.multi_spots.len()];
            multi_idx = multi_idx.wrapping_add(1);
            let mut sx = spot.x;
            let mut sy = spot.y;
            if settings.humanize {
                rng = xorshift64(rng);
                sx = sx.wrapping_add(((rng % 7) as i32) - 3);
                rng = xorshift64(rng);
                sy = sy.wrapping_add(((rng % 7) as i32) - 3);
            }
            if spot.input_kind == 1 && spot.vk_code != 0 {
                let _ = crate::win32_input::press_key_combo_checked(
                    spot.vk_code,
                    spot.modifiers,
                    20,
                    &rt.stop_flag,
                    settings.corner_failsafe,
                );
            } else {
                let (nx, ny) = vs.normalize(sx, sy);
                buf[0] = mouse_move_down_input(nx, ny, spot.button);
                buf[1] = mouse_up_input(spot.button);
                let inserted = send_inputs(&buf[..INPUTS_PER_CLICK]) as usize;
                let _ = finish_dispatch(inserted, spot.button, &mut fail_streak);
            }
            clicks = clicks.saturating_add(1);
            rt.click_count.store(clicks, Ordering::Relaxed);
            maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
            if spot.delay_ms > 0 {
                let Some(deadline) = Instant::now().checked_add(Duration::from_millis(spot.delay_ms as u64)) else {
                    break;
                };
                if !wait_until_paced(deadline, settings.corner_failsafe, &waiter, &rt.stop_flag) {
                    break;
                }
                next_due = deadline;
            } else if !pace_next_click(
                &settings,
                &mut rng,
                cycle_start,
                &mut next_due,
                timed_limit,
                &waiter,
                &rt.stop_flag,
            ) {
                break;
            }
            continue;
        }

        // Pre-built INPUT buffer for non-absolute single clicks (avoids rebuilding structs every iteration).
        let click_start = Instant::now();
        if settings.humanize && settings.interval_ns >= 25_000_000 {
            // Mouse-only Humanize: subtle cursor drift + variable hold duration (8..26 ms, capped <40% of interval).
            if settings.use_abs {
                let (tx, ty) = next_target(&settings, &mut multi_idx, &mut rng);
                let (nx, ny) = vs.normalize(tx, ty);
                buf[0] = mouse_move_down_input(nx, ny, settings.button);
            } else {
                rng = xorshift64(rng);
                let dx = ((rng % 5) as i32) - 2;
                rng = xorshift64(rng);
                let dy = ((rng % 5) as i32) - 2;
                if dx != 0 || dy != 0 {
                    let mv = crate::win32_input::mouse_input(
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_MOVE,
                        dx,
                        dy,
                        0,
                    );
                    let _ = send_inputs(&[mv]);
                }
                buf[0] = mouse_down_input(settings.button);
            }
            let down_ok = send_inputs(&buf[..1]) >= 1;
            if down_ok {
                rng = xorshift64(rng);
                let max_hold_ns = ((settings.interval_ns as f64) * 0.40) as u64;
                let hold_ns = ((8 + (rng % 19)) * 1_000_000).min(max_hold_ns.max(1_000_000));
                if let Some(hold_end) = Instant::now().checked_add(Duration::from_nanos(hold_ns)) {
                    let _ = waiter.wait_until(hold_end, &rt.stop_flag);
                }
                buf[1] = mouse_up_input(settings.button);
                if send_inputs(&buf[1..2]) == 0 {
                    force_button_up(settings.button);
                }
                clicks = clicks.saturating_add(1);
                rt.click_count.store(clicks, Ordering::Relaxed);
                maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
            }
            if !pace_next_click(
                &settings,
                &mut rng,
                click_start,
                &mut next_due,
                timed_limit,
                &waiter,
                &rt.stop_flag,
            ) {
                break;
            }
            continue;
        }
        if settings.use_abs {
            let (tx, ty) = next_target(&settings, &mut multi_idx, &mut rng);
            let (nx, ny) = vs.normalize(tx, ty);
            buf[0] = mouse_move_down_input(nx, ny, settings.button);
            buf[1] = mouse_up_input(settings.button);
        } else {
            buf[0] = mouse_down_input(settings.button);
            buf[1] = mouse_up_input(settings.button);
        }
        let inserted = send_inputs(&buf[..INPUTS_PER_CLICK]) as usize;
        let done = finish_dispatch(inserted, settings.button, &mut fail_streak);
        if done > 0 {
            clicks = clicks.saturating_add(done as u64);
            rt.click_count.store(clicks, Ordering::Relaxed);
            maybe_update_cps(&rt, clicks, start, &mut next_cps_update);
        }
        if fail_streak >= 2 {
            if let Some(deadline) = Instant::now().checked_add(Duration::from_millis(1)) {
                if !waiter.wait_until(deadline, &rt.stop_flag) {
                    break;
                }
            }
        }
        if !pace_next_click(
            &settings,
            &mut rng,
            click_start,
            &mut next_due,
            timed_limit,
            &waiter,
            &rt.stop_flag,
        ) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ClickerConfig, SafetyConfig};
    use crate::win32_input::{
        mouse_button_flags, mouse_down_input, mouse_move_down_input, mouse_up_input,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK,
    };

    fn flgs(inp: &INPUT) -> u32 {
        assert_eq!(inp.r#type, INPUT_MOUSE);
        unsafe { inp.Anonymous.mi.dwFlags }
    }

    fn mouse_data(inp: &INPUT) -> u32 {
        unsafe { inp.Anonymous.mi.mouseData }
    }

    fn mouse_xy(inp: &INPUT) -> (i32, i32) {
        unsafe { (inp.Anonymous.mi.dx, inp.Anonymous.mi.dy) }
    }

    #[test]
    fn settings_snapshot_preserves_features_and_sanitizes_math() {
        let mut cfg = ClickerConfig {
            cps: 0.0,
            action: 2, // Triple
            target_mode: 2,
            multi_points: vec![(10, 20), (30, 40)],
            trigger_mode: 2,
            burst_count: 7,
            ..Default::default()
        };
        let safety = SafetyConfig {
            corner_flick_failsafe: true,
            ..Default::default()
        };
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.taps, 3);
        assert!(!s.use_abs, "Multi-spot must stay disabled when plugin is OFF");
        assert!(!s.humanize, "Humanize must stay disabled when plugin is OFF");
        assert!(s.is_burst);
        assert_eq!(s.burst_limit, 7);
        // Legacy 0, NaN, and negative values safely fall back to 10 clicks/s (100 ms).
        assert_eq!(s.interval_ns, 100_000_000);

        let mut on = crate::types::PluginConfig::default();
        on.set_enabled(crate::plugins::PLUGIN_MULTI_SPOT, true);
        on.set_enabled(crate::plugins::PLUGIN_HUMANIZE, true);
        cfg.humanize = true;
        cfg.mode = 1;
        cfg.scroll_dir = 0;
        cfg.scroll_amount = 5;
        let s_on = ClickerSettings::from_config_with_plugins(&cfg, &safety, &on);
        assert!(s_on.use_abs);
        assert!(s_on.humanize);
        assert_eq!(s_on.multi_spots.len(), 2);
        assert_eq!((s_on.mode, s_on.scroll_dir, s_on.scroll_amount), (1, 0, 5));
        cfg.humanize = false;
        cfg.mode = 0;

        cfg.cps = f64::NAN;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 100_000_000);

        cfg.cps = -5.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 100_000_000);

        cfg.action = 0;
        cfg.target_mode = 0;
        cfg.cps = 0.1;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 10_000_000_000);

        cfg.cps = 1000.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 1_000_000);

        // There is no upper CPS cap: high rates keep their exact interval.
        cfg.cps = 5000.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 200_000);

        cfg.cps = 100_000.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 10_000);

        // Extreme values floor at 1 ns instead of overflowing.
        cfg.cps = f64::MAX;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 1);

        cfg.cps = 5000.0;
        cfg.speed_cap_cps = 800.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 1_250_000);

        // A Speed cap above 2000 is honored too.
        cfg.speed_cap_cps = 2500.0;
        let s = ClickerSettings::from_config(&cfg, &safety);
        assert_eq!(s.interval_ns, 400_000);
    }

    #[test]
    fn input_builders_never_combine_down_and_up() {
        for button in 0u8..=4 {
            let (down, up, data) = mouse_button_flags(button);
            assert_ne!(down, up);
            assert_eq!(down & up, 0, "button {button} must use separate down/up flags");
            let d = mouse_down_input(button);
            let u = mouse_up_input(button);
            assert_eq!(flgs(&d), down);
            assert_eq!(flgs(&u), up);
            assert_eq!(mouse_data(&d), data);
            assert_eq!(mouse_data(&u), data);
        }
        // X1/X2 carry the documented mouseData identifiers.
        let (_, _, x1) = mouse_button_flags(3);
        let (_, _, x2) = mouse_button_flags(4);
        assert_eq!(x1, 1);
        assert_eq!(x2, 2);

        // Absolute target: move + down share one INPUT, UP stays a separate INPUT.
        for button in 0u8..=4 {
            let (down, up, data) = mouse_button_flags(button);
            let md = mouse_move_down_input(1234, 5678, button);
            assert_eq!(
                flgs(&md),
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | down
            );
            assert_eq!(flgs(&md) & up, 0);
            assert_eq!(mouse_data(&md), data);
            assert_eq!(mouse_xy(&md), (1234, 5678));
        }
    }

    #[test]
    fn schedule_recovers_small_lateness_and_resyncs_after_stall() {
        let t0 = Instant::now();
        let interval = Duration::from_micros(500);
        // Click due at t0+500us starts 50us late; send takes 250us.
        let prev_due = t0 + interval;
        let click_start = prev_due + Duration::from_micros(50);
        let now = click_start + Duration::from_micros(250);
        assert_eq!(
            schedule_next_click(prev_due, click_start, interval, now),
            Some(t0 + interval * 2)
        );
        // A big stall (>50% of interval late) resyncs from the actual start.
        let late_start = prev_due + Duration::from_micros(300);
        let now2 = late_start + Duration::from_micros(100);
        assert_eq!(
            schedule_next_click(prev_due, late_start, interval, now2),
            Some(late_start + interval)
        );
        // Overrun: no wait (caller applies a short cooldown).
        assert_eq!(
            schedule_next_click(prev_due, prev_due, interval, prev_due + interval * 2),
            None
        );
    }

    #[test]
    fn partial_dispatch_math_never_leaves_a_down_unpaired() {
        // One click = 2 INPUT events: (MOVE + DOWN) or DOWN, then UP.
        assert!(!down_is_pending(0));
        assert!(down_is_pending(1));
        assert!(!down_is_pending(2));
    }

    #[test]
    fn relative_due_time_never_overflows_or_becomes_zero() {
        assert_eq!(relative_due_100ns(Duration::ZERO), None);
        assert_eq!(relative_due_100ns(Duration::from_nanos(1)), Some(-1));
        assert_eq!(relative_due_100ns(Duration::from_nanos(99)), Some(-1));
        assert_eq!(relative_due_100ns(Duration::from_nanos(100)), Some(-1));
        assert_eq!(relative_due_100ns(Duration::from_nanos(150)), Some(-2));
        assert_eq!(
            relative_due_100ns(Duration::from_secs(10)),
            Some(-100_000_000)
        );
        let max_due = relative_due_100ns(Duration::MAX).unwrap();
        assert!(max_due < 0);
        assert!(max_due >= -i64::MAX);
    }

    #[test]
    fn timer_and_stop_event_wake_early() {
        // Both Win10 and Win11 must create a usable timer without panicking.
        let _timer = WaitableTimer::new();
        let Some(ev) = StopEvent::new() else {
            return; // extremely restricted environment: fallback path still works
        };
        let ev = Arc::new(ev);
        let waiter = HybridWaiter::new(Some(Arc::clone(&ev)));
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let ev2 = Arc::clone(&ev);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            stop2.store(true, Ordering::SeqCst);
            ev2.signal();
        });
        let t0 = Instant::now();
        let deadline = t0 + Duration::from_millis(300);
        let ok = waiter.wait_until(deadline, &stop);
        let elapsed = t0.elapsed();
        let _ = t.join();
        assert!(!ok, "stop event should cancel the wait");
        assert!(
            elapsed < Duration::from_millis(150),
            "stop wake took {elapsed:?}"
        );
    }

    #[test]
    fn hybrid_waiter_reaches_short_deadline() {
        let ev = StopEvent::new().map(Arc::new);
        let waiter = HybridWaiter::new(ev);
        let stop = AtomicBool::new(false);
        let t0 = Instant::now();
        let deadline = t0 + Duration::from_millis(6);
        assert!(waiter.wait_until(deadline, &stop));
        assert!(t0.elapsed() >= Duration::from_millis(6));
    }

    #[test]
    fn timed_limit_caps_wait_before_next_interval() {
        let cfg = ClickerConfig {
            cps: 20.0,
            ..Default::default()
        };
        let safety = SafetyConfig {
            corner_flick_failsafe: false,
            ..Default::default()
        };
        let settings = ClickerSettings::from_config(&cfg, &safety);
        let waiter = HybridWaiter::new(StopEvent::new().map(Arc::new));
        let stop = AtomicBool::new(false);
        let mut rng = 1u64;
        let t0 = Instant::now();
        let mut next_due = t0;
        let limit = t0 + Duration::from_millis(5);
        assert!(pace_next_click(
            &settings,
            &mut rng,
            t0,
            &mut next_due,
            Some(limit),
            &waiter,
            &stop
        ));
        let elapsed = t0.elapsed();
        assert!(elapsed >= Duration::from_millis(4), "woke too early: {elapsed:?}");
        assert!(
            elapsed < Duration::from_millis(40),
            "wait was not capped at the timed limit: {elapsed:?}"
        );
        assert!(next_due >= limit);
    }

    #[test]
    fn vs_refresh_gate_and_fallback_wait_floor_math() {
        let t0 = Instant::now();
        let next = t0 + VS_REFRESH_INTERVAL;
        assert!(!should_refresh_vs(t0 + Duration::from_secs(1), next));
        assert!(should_refresh_vs(next, next));
        assert!(should_refresh_vs(next + Duration::from_millis(1), next));

        assert_eq!(fallback_wait_ms(Duration::from_nanos(500_000)), 1);
        assert_eq!(fallback_wait_ms(Duration::from_nanos(1_450_000)), 1);
        assert_eq!(fallback_wait_ms(Duration::from_nanos(2_999_999)), 2);
        assert_eq!(fallback_wait_ms(Duration::from_secs(1)), 1000);
    }

    #[test]
    fn hold_target_routes_background_mode_away_from_send_input() {
        assert_eq!(resolve_hold_target(Some(42)), HoldTarget::Background(42));
        assert_eq!(resolve_hold_target(None), HoldTarget::Global);
    }

    #[test]
    fn run_state_guard_resets_on_panic() {
        let rt = ClickerRuntime {
            state: Arc::new(AtomicU8::new(STATE_CLICKING)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            click_count: Arc::new(AtomicU64::new(5)),
            actual_cps_x10: Arc::new(AtomicU32::new(123)),
            countdown_sec: Arc::new(AtomicU32::new(2)),
            dirty_ui: Arc::new(AtomicBool::new(false)),
            stop_event: None,
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = RunStateGuard(&rt);
            panic!("boom");
        }));
        assert!(res.is_err());
        assert_eq!(rt.state.load(Ordering::SeqCst), STATE_IDLE);
        assert_eq!(rt.actual_cps_x10.load(Ordering::Relaxed), 0);
        assert_eq!(rt.countdown_sec.load(Ordering::Relaxed), 0);
        assert!(rt.dirty_ui.load(Ordering::Relaxed));
    }

    #[test]
    fn bench_clicker_timing() {
        let stop = Arc::new(AtomicBool::new(false));
        let ev = StopEvent::new().map(Arc::new);
        let waiter = HybridWaiter::new(ev.clone());
        let mut buf: [INPUT; INPUTS_PER_CLICK] = std::array::from_fn(|_| empty_input());

        for &target_cps in &[20.0f64, 100.0, 500.0, 1000.0] {
            let interval_ns = (1_000_000_000.0 / target_cps).round() as u64;
            let interval = Duration::from_nanos(interval_ns);
            let iters: usize = if target_cps <= 20.0 { 40 } else { 200 };
            let mut deltas_us = Vec::with_capacity(iters);
            let mut next_due = Instant::now();
            let t_start = Instant::now();
            let mut prev = t_start;
            for i in 0..iters {
                let click_start = Instant::now();
                buf[0] = mouse_down_input(0);
                buf[1] = mouse_up_input(0);
                let _ = std::hint::black_box(&buf);
                let now = Instant::now();
                if i > 0 {
                    deltas_us.push(now.duration_since(prev).as_nanos() as f64 / 1000.0);
                }
                prev = now;
                if let Some(target) = schedule_next_click(next_due, click_start, interval, now) {
                    next_due = target;
                    let _ = waiter.wait_until(target, &stop);
                } else {
                    next_due = now;
                }
            }
            let total_s = t_start.elapsed().as_secs_f64();
            let achieved_cps = iters as f64 / total_s.max(1e-6);
            deltas_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let target_us = interval_ns as f64 / 1000.0;
            let mut jitter_us: Vec<f64> = deltas_us.iter().map(|d| (d - target_us).abs()).collect();
            jitter_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let pct = |v: &[f64], p: f64| v[((v.len().saturating_sub(1)) as f64 * p) as usize];
            println!(
                "BENCH cps={target_cps:>6.0} achieved={achieved_cps:>7.1} ({:>5.1}%) jitter_p50={:>6.1}us jitter_p95={:>6.1}us jitter_p99={:>6.1}us",
                (achieved_cps / target_cps) * 100.0,
                pct(&jitter_us, 0.50),
                pct(&jitter_us, 0.95),
                pct(&jitter_us, 0.99),
            );
        }

        // Stop wakeup latency test
        let stop2 = Arc::new(AtomicBool::new(false));
        let stop_flag_thread = Arc::clone(&stop2);
        let ev_thread = ev.clone();
        let t_signal = Arc::new(std::sync::Mutex::new(None::<Instant>));
        let t_sig_thread = Arc::clone(&t_signal);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            *t_sig_thread.lock().unwrap() = Some(Instant::now());
            stop_flag_thread.store(true, Ordering::SeqCst);
            if let Some(e) = ev_thread {
                e.signal();
            }
        });
        let _ = waiter.wait_until(Instant::now() + Duration::from_secs(2), &stop2);
        let wake_us = t_signal
            .lock()
            .unwrap()
            .map(|t| t.elapsed().as_nanos() as f64 / 1000.0)
            .unwrap_or(0.0);
        let _ = handle.join();
        println!("BENCH stop_wakeup_latency={wake_us:.1}us");
        assert!(wake_us < 15_000.0, "stop wakeup too slow: {wake_us:.1}us");
    }
}
