//! Scheduler plugin backend supporting countdown and local clock-time triggers.
//!
//! Spawns a single sleeping `Condvar` thread only when at least one schedule is enabled.
//! Stopping or disabling all schedules joins the thread immediately, leaving 0 active plugin threads.

use crate::plugins;
use crate::types::{ScheduleItem, SchedulerConfig};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleAction {
    StartMouse(String),
    StopAll,
    StartMacro(String),
    StartTrigger,
    OneShotFired(u64),
}

/// Computes seconds from `(now_h, now_m, now_s)` until the next occurrence of `(target_h, target_m):00`.
/// Wraps cleanly into the next day when the target minute is already reached or has passed.
pub fn next_clock_delay_secs(now_h: u8, now_m: u8, now_s: u8, target_h: u8, target_m: u8) -> u64 {
    const DAY_SECS: u64 = 86_400;
    let now_total =
        (now_h as u64 % 24) * 3600 + (now_m as u64 % 60) * 60 + (now_s as u64 % 60);
    let target_total = (target_h as u64 % 24) * 3600 + (target_m as u64 % 60) * 60;
    if target_total > now_total {
        target_total - now_total
    } else {
        DAY_SECS - now_total + target_total
    }
}

/// Returns the current local wall-clock `(hour, minute, second)` via Win32 `GetLocalTime`.
pub fn current_local_hms() -> (u8, u8, u8) {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        (st.wHour as u8, st.wMinute as u8, st.wSecond as u8)
    }
}

#[derive(Clone)]
struct PendingSchedule {
    item: ScheduleItem,
    next_fire: Instant,
}

fn action_from_item(item: &ScheduleItem) -> Option<ScheduleAction> {
    match item.action {
        0 => Some(ScheduleAction::StartMouse(item.slot_name.clone())),
        1 => Some(ScheduleAction::StopAll),
        2 => Some(ScheduleAction::StartMacro(item.slot_name.clone())),
        3 => Some(ScheduleAction::StartTrigger),
        _ => None,
    }
}

fn compute_initial_fire(item: &ScheduleItem, now: Instant) -> Instant {
    if item.kind == 1 {
        let (h, m, s) = current_local_hms();
        let delay = next_clock_delay_secs(h, m, s, item.clock_hour, item.clock_min);
        now + Duration::from_secs(delay)
    } else {
        now + Duration::from_secs(item.countdown_sec.max(1) as u64)
    }
}

fn build_pending(cfg: &SchedulerConfig, now: Instant) -> Vec<PendingSchedule> {
    cfg.items
        .iter()
        .filter(|item| item.enabled)
        .map(|item| PendingSchedule {
            item: item.clone(),
            next_fire: compute_initial_fire(item, now),
        })
        .collect()
}

struct SharedState {
    inner: Mutex<InnerState>,
    cvar: Condvar,
}

struct InnerState {
    stopped: bool,
    pending: Vec<PendingSchedule>,
}

struct PluginThreadGuard;

impl PluginThreadGuard {
    fn enter() -> Self {
        plugins::register_plugin_thread();
        Self
    }
}

impl Drop for PluginThreadGuard {
    fn drop(&mut self) {
        plugins::unregister_plugin_thread();
    }
}

type FireCallback = Arc<Mutex<Box<dyn Fn(ScheduleAction) + Send + 'static>>>;

pub struct SchedulerHandle {
    state: Arc<SharedState>,
    on_fire: FireCallback,
    thread: Option<JoinHandle<()>>,
}

impl SchedulerHandle {
    pub fn start(cfg: &SchedulerConfig, on_fire: impl Fn(ScheduleAction) + Send + 'static) -> Self {
        let pending = build_pending(cfg, Instant::now());
        let has_enabled = !pending.is_empty();
        let state = Arc::new(SharedState {
            inner: Mutex::new(InnerState {
                stopped: !has_enabled,
                pending,
            }),
            cvar: Condvar::new(),
        });
        let cb: FireCallback = Arc::new(Mutex::new(Box::new(on_fire)));

        let mut handle = Self {
            state,
            on_fire: cb,
            thread: None,
        };
        if has_enabled {
            handle.spawn_worker();
        }
        handle
    }

    fn spawn_worker(&mut self) {
        let state = Arc::clone(&self.state);
        let on_fire = Arc::clone(&self.on_fire);
        let handle = std::thread::Builder::new()
            .name("relay-scheduler".to_string())
            .spawn(move || {
                let _guard = PluginThreadGuard::enter();
                loop {
                    let mut actions_to_fire: Vec<ScheduleAction> = Vec::new();
                    {
                        let mut guard = state.inner.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.stopped || guard.pending.is_empty() {
                            break;
                        }

                        let now = Instant::now();
                        let mut next_due: Option<Instant> = None;
                        let mut i = 0;
                        while i < guard.pending.len() {
                            if guard.pending[i].next_fire <= now {
                                if let Some(act) = action_from_item(&guard.pending[i].item) {
                                    actions_to_fire.push(act);
                                }
                                if guard.pending[i].item.repeat {
                                    if guard.pending[i].item.kind == 1 {
                                        let (h, m, s) = current_local_hms();
                                        let delay = next_clock_delay_secs(
                                            h,
                                            m,
                                            s,
                                            guard.pending[i].item.clock_hour,
                                            guard.pending[i].item.clock_min,
                                        );
                                        guard.pending[i].next_fire =
                                            now + Duration::from_secs(delay);
                                    } else {
                                        let interval =
                                            if guard.pending[i].item.repeat_interval_sec > 0 {
                                                guard.pending[i].item.repeat_interval_sec
                                            } else {
                                                guard.pending[i].item.countdown_sec.max(1)
                                            };
                                        guard.pending[i].next_fire =
                                            now + Duration::from_secs(interval as u64);
                                    }
                                    let due = guard.pending[i].next_fire;
                                    next_due = Some(match next_due {
                                        Some(cur) => cur.min(due),
                                        None => due,
                                    });
                                    i += 1;
                                } else {
                                    let fired_id = guard.pending[i].item.id;
                                    actions_to_fire.push(ScheduleAction::OneShotFired(fired_id));
                                    guard.pending.remove(i);
                                }
                            } else {
                                let due = guard.pending[i].next_fire;
                                next_due = Some(match next_due {
                                    Some(cur) => cur.min(due),
                                    None => due,
                                });
                                i += 1;
                            }
                        }

                        if actions_to_fire.is_empty() {
                            let Some(due) = next_due else {
                                break;
                            };
                            let wait = due
                                .saturating_duration_since(Instant::now())
                                .min(Duration::from_secs(60));
                            let (after, _) = state
                                .cvar
                                .wait_timeout(guard, wait)
                                .unwrap_or_else(|e| e.into_inner());
                            if after.stopped || after.pending.is_empty() {
                                break;
                            }
                        }
                    }

                    if !actions_to_fire.is_empty() {
                        if let Ok(cb) = on_fire.lock() {
                            for act in actions_to_fire {
                                cb(act);
                            }
                        }
                    }
                }
            })
            .ok();
        self.thread = handle;
    }

    pub fn update(&mut self, cfg: &SchedulerConfig) {
        let now = Instant::now();
        if !cfg.items.iter().any(|item| item.enabled) {
            self.stop();
            return;
        }

        let needs_spawn = {
            let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
            let old_pending = std::mem::take(&mut guard.pending);
            guard.pending = cfg
                .items
                .iter()
                .filter(|item| item.enabled)
                .map(|item| {
                    let preserved = old_pending.iter().find(|p| {
                        p.item.id == item.id
                            && p.item.kind == item.kind
                            && p.item.countdown_sec == item.countdown_sec
                            && p.item.clock_hour == item.clock_hour
                            && p.item.clock_min == item.clock_min
                            && p.item.action == item.action
                            && p.item.repeat == item.repeat
                    });
                    PendingSchedule {
                        item: item.clone(),
                        next_fire: preserved
                            .map(|p| p.next_fire)
                            .unwrap_or_else(|| compute_initial_fire(item, now)),
                    }
                })
                .collect();
            let running = self
                .thread
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false);
            if running && !guard.stopped {
                self.state.cvar.notify_all();
                false
            } else {
                guard.stopped = false;
                true
            }
        };

        if needs_spawn {
            if let Some(old) = self.thread.take() {
                let _ = old.join();
            }
            self.spawn_worker();
        }
    }

    pub fn stop(&mut self) {
        {
            let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.stopped = true;
            guard.pending.clear();
            self.state.cvar.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SchedulerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_clock_delay_secs_cases() {
        // Same minute next day (exact second and later in same minute).
        assert_eq!(next_clock_delay_secs(9, 0, 0, 9, 0), 86_400);
        assert_eq!(next_clock_delay_secs(9, 0, 30, 9, 0), 86_370);

        // Later today.
        assert_eq!(next_clock_delay_secs(9, 0, 0, 10, 30), 5_400);
        assert_eq!(next_clock_delay_secs(9, 0, 15, 9, 1), 45);

        // Midnight rollover.
        assert_eq!(next_clock_delay_secs(23, 59, 0, 0, 1), 120);
        assert_eq!(next_clock_delay_secs(23, 59, 59, 0, 0), 1);
    }

    #[test]
    fn scheduler_handle_stops_cleanly_with_zero_threads() {
        let before = plugins::active_plugin_thread_count();

        // Disabled config spawns 0 threads.
        let empty_cfg = SchedulerConfig::default();
        let mut handle = SchedulerHandle::start(&empty_cfg, |_| {});
        assert_eq!(plugins::active_plugin_thread_count(), before);

        // Enabling a long countdown spawns 1 thread, then stop joins cleanly.
        let mut active_cfg = SchedulerConfig::default();
        active_cfg.items.push(ScheduleItem {
            id: 1,
            label: "Test".to_string(),
            enabled: true,
            kind: 0,
            countdown_sec: 3600,
            clock_hour: 9,
            clock_min: 0,
            repeat: false,
            repeat_interval_sec: 0,
            action: 1,
            slot_name: String::new(),
        });

        handle.update(&active_cfg);
        handle.stop();
        assert_eq!(plugins::active_plugin_thread_count(), before);
    }
}
