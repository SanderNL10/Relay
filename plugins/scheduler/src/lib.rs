//! Scheduler: fires schedules after a countdown or at a local clock time.
//!
//! One thread sleeps on a condvar until the next schedule is due. Relay decides what a fired
//! schedule does; this plugin only owns the timing.

use relay_plugin_sdk::{relay_plugin, ScheduleEntry, ScheduleFn, SchedulerService};
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const DAY_SECS: u64 = 86_400;

/// Seconds until the next `(target_h, target_m):00`, always at least one second ahead.
fn next_clock_delay_secs(now: (u8, u8, u8), target_h: u8, target_m: u8) -> u64 {
    let now_total = (now.0 as u64 % 24) * 3600 + (now.1 as u64 % 60) * 60 + now.2 as u64 % 60;
    let target = (target_h as u64 % 24) * 3600 + (target_m as u64 % 60) * 60;
    if target > now_total {
        target - now_total
    } else {
        DAY_SECS - now_total + target
    }
}

fn local_hms() -> (u8, u8, u8) {
    unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        (st.wHour as u8, st.wMinute as u8, st.wSecond as u8)
    }
}

struct Pending {
    entry: ScheduleEntry,
    due: Instant,
}

fn due_after(entry: &ScheduleEntry, now: Instant, repeating: bool) -> Instant {
    let secs = if entry.kind == 1 {
        next_clock_delay_secs(local_hms(), entry.clock_hour, entry.clock_min)
    } else if repeating && entry.repeat_interval_sec > 0 {
        entry.repeat_interval_sec as u64
    } else {
        entry.countdown_sec.max(1) as u64
    };
    now + Duration::from_secs(secs)
}

/// Removes or re-arms everything due at `now`; returns `(id, finished)` per fired schedule.
fn take_due(pending: &mut Vec<Pending>, now: Instant) -> Vec<(u64, bool)> {
    let mut fired = Vec::new();
    pending.retain_mut(|p| {
        if p.due > now {
            return true;
        }
        fired.push((p.entry.id, !p.entry.repeat));
        p.due = due_after(&p.entry, now, true);
        p.entry.repeat
    });
    fired
}

#[derive(Default)]
struct State {
    stopped: bool,
    pending: Vec<Pending>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Callback(*mut c_void, ScheduleFn);
// SAFETY: Relay guarantees `ctx` may be used from the timer thread until `stop` returns.
unsafe impl Send for Callback {}

impl Callback {
    fn fire(&self, id: u64, finished: bool) {
        unsafe { (self.1)(self.0, id, finished) }
    }
}

struct Timer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

fn run(shared: &Shared, callback: &Callback) {
    let mut state = shared.lock();
    while !state.stopped {
        let fired = take_due(&mut state.pending, Instant::now());
        if !fired.is_empty() {
            // Relay may call back into `update` from here, so the lock must be free.
            drop(state);
            for (id, finished) in fired {
                callback.fire(id, finished);
            }
            state = shared.lock();
            continue;
        }
        let next = state.pending.iter().map(|p| p.due).min();
        state = match next {
            Some(due) => {
                let wait = due.saturating_duration_since(Instant::now()).min(Duration::from_secs(60));
                shared.wake.wait_timeout(state, wait).unwrap_or_else(|e| e.into_inner()).0
            }
            None => shared.wake.wait(state).unwrap_or_else(|e| e.into_inner()),
        };
    }
}

/// Replaces the schedules. Unchanged ones keep their running countdown.
fn set_entries(state: &mut State, entries: &[ScheduleEntry]) {
    let now = Instant::now();
    let old = std::mem::take(&mut state.pending);
    state.pending = entries
        .iter()
        .map(|entry| Pending {
            entry: *entry,
            due: old
                .iter()
                .find(|p| p.entry == *entry)
                .map_or_else(|| due_after(entry, now, false), |p| p.due),
        })
        .collect();
}

unsafe fn entries<'a>(ptr: *const ScheduleEntry, len: usize) -> &'a [ScheduleEntry] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

unsafe extern "C" fn start(
    ptr: *const ScheduleEntry,
    len: usize,
    ctx: *mut c_void,
    on_fire: ScheduleFn,
) -> *mut c_void {
    let shared = Arc::new(Shared::default());
    set_entries(&mut shared.lock(), entries(ptr, len));
    let callback = Callback(ctx, on_fire);
    let worker = Arc::clone(&shared);
    let thread = std::thread::Builder::new()
        .name("relay-scheduler".into())
        .spawn(move || run(&worker, &callback));
    match thread {
        Ok(thread) => Box::into_raw(Box::new(Timer { shared, thread: Some(thread) })) as *mut c_void,
        Err(_) => std::ptr::null_mut(),
    }
}

unsafe extern "C" fn update(timer: *mut c_void, ptr: *const ScheduleEntry, len: usize) {
    let timer = &*(timer as *const Timer);
    set_entries(&mut timer.shared.lock(), entries(ptr, len));
    timer.shared.wake.notify_all();
}

unsafe extern "C" fn stop(timer: *mut c_void) {
    let mut timer = Box::from_raw(timer as *mut Timer);
    timer.shared.lock().stopped = true;
    timer.shared.wake.notify_all();
    if let Some(thread) = timer.thread.take() {
        let _ = thread.join();
    }
}

relay_plugin! {
    id: "scheduler",
    name: "Scheduler",
    description: "Run Mouse, Macro, or Trigger on a countdown or clock time.",
    service: SchedulerService = SchedulerService { start, update, stop },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};

    fn countdown(id: u64, secs: u32, repeat: bool) -> ScheduleEntry {
        ScheduleEntry {
            id,
            kind: 0,
            countdown_sec: secs,
            clock_hour: 0,
            clock_min: 0,
            repeat,
            repeat_interval_sec: secs,
        }
    }

    #[test]
    fn clock_delay_handles_same_minute_and_midnight() {
        assert_eq!(next_clock_delay_secs((9, 0, 0), 9, 0), DAY_SECS);
        assert_eq!(next_clock_delay_secs((9, 0, 30), 9, 0), DAY_SECS - 30);
        assert_eq!(next_clock_delay_secs((9, 0, 0), 10, 30), 5_400);
        assert_eq!(next_clock_delay_secs((9, 0, 15), 9, 1), 45);
        assert_eq!(next_clock_delay_secs((23, 59, 0), 0, 1), 120);
        assert_eq!(next_clock_delay_secs((23, 59, 59), 0, 0), 1);
    }

    #[test]
    fn unchanged_schedules_keep_their_countdown() {
        let mut state = State::default();
        set_entries(&mut state, &[countdown(1, 100, true), countdown(2, 100, true)]);
        let first = state.pending[0].due;
        std::thread::sleep(Duration::from_millis(5));
        set_entries(&mut state, &[countdown(1, 100, true), countdown(2, 50, true)]);
        assert_eq!(state.pending[0].due, first);
        assert!(state.pending[1].due < first);
    }

    #[test]
    fn repeating_schedules_rearm_and_one_shots_finish() {
        let mut state = State::default();
        set_entries(&mut state, &[countdown(1, 10, true), countdown(2, 10, false)]);
        let later = Instant::now() + Duration::from_secs(11);
        assert_eq!(take_due(&mut state.pending, later), [(1, false), (2, true)]);
        assert_eq!(state.pending.len(), 1);
        assert!(state.pending[0].due > later);
    }

    #[test]
    fn fires_through_the_c_interface_and_stops() {
        unsafe extern "C" fn on_fire(ctx: *mut c_void, id: u64, finished: bool) {
            let _ = (*(ctx as *const Sender<(u64, bool)>)).send((id, finished));
        }
        let (tx, rx) = channel::<(u64, bool)>();
        let list = [countdown(7, 1, false)];
        unsafe {
            let timer = start(list.as_ptr(), 1, &tx as *const _ as *mut c_void, on_fire);
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok((7, true)));
            stop(timer);
        }
    }
}
