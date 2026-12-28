//! Relay's side of the Scheduler: starts the plugin's timer and runs what a schedule asks for.

use crate::engine::{lock_or_recover, Engine};
use crate::plugins::abi::{ScheduleEntry, SchedulerService};
use crate::plugins::host::Handle;
use crate::data::types::{ScheduleItem, SchedulerConfig, STATE_IDLE};
use crate::data::storage;
use crate::{i18n, };
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::Arc;

type OnFire = Box<dyn Fn(u64, bool) + Send + Sync>;

pub struct SchedulerHandle {
    // Dropped first: that joins the timer thread, which still uses `_on_fire`.
    timer: Handle<SchedulerService>,
    _on_fire: Box<OnFire>,
}

fn entries(cfg: &SchedulerConfig) -> Vec<ScheduleEntry> {
    cfg.items
        .iter()
        .filter(|item| item.enabled)
        .map(|item| ScheduleEntry {
            id: item.id,
            kind: item.kind,
            countdown_sec: item.countdown_sec,
            clock_hour: item.clock_hour,
            clock_min: item.clock_min,
            repeat: item.repeat,
            repeat_interval_sec: item.repeat_interval_sec,
        })
        .collect()
}

impl SchedulerHandle {
    /// `on_fire` gets the schedule id, and whether it will not fire again.
    pub fn start(cfg: &SchedulerConfig, on_fire: impl Fn(u64, bool) + Send + Sync + 'static) -> Option<Self> {
        unsafe extern "C" fn fired(ctx: *mut c_void, id: u64, finished: bool) {
            (*(ctx as *const OnFire))(id, finished);
        }
        // Boxed twice so the plugin gets a thin pointer that stays put.
        let on_fire: Box<OnFire> = Box::new(Box::new(on_fire));
        let ctx = &*on_fire as *const OnFire as *mut c_void;
        let list = entries(cfg);
        let timer = Handle::new(
            |s: &SchedulerService| unsafe { (s.start)(list.as_ptr(), list.len(), ctx, fired) },
            |s, p| unsafe { (s.stop)(p) },
        )?;
        Some(Self { timer, _on_fire: on_fire })
    }

    pub fn update(&self, cfg: &SchedulerConfig) {
        let list = entries(cfg);
        self.timer.call(|s, p| unsafe { (s.update)(p, list.as_ptr(), list.len()) });
    }
}

/// Runs the schedule with this id. Never touches the macro or Mouse setup open in the editor.
pub fn fire(eng: &Arc<Engine>, id: u64, finished: bool) {
    let (item, snapshot) = {
        let mut cfg = lock_or_recover(&eng.config);
        let Some(item) = cfg.scheduler.items.iter_mut().find(|i| i.id == id && i.enabled) else {
            return;
        };
        let fired = item.clone();
        if finished {
            item.enabled = false;
        }
        (fired, finished.then(|| cfg.clone()))
    };
    if let Some(cfg) = snapshot {
        storage::save_config(&cfg);
    }
    if let Err(problem) = run(eng, &item) {
        eng.notify(problem);
    }
    eng.dirty_ui.store(true, Ordering::Relaxed);
}

fn run(eng: &Arc<Engine>, item: &ScheduleItem) -> Result<(), String> {
    if item.action == 1 {
        eng.stop_all();
        return Ok(());
    }
    if eng.state.load(Ordering::SeqCst) != STATE_IDLE {
        return Err(i18n::tf("scheduler_skipped_busy", &[&item.label]));
    }
    let missing = || i18n::tf("scheduler_skipped_missing", &[&item.slot_name]);
    let named = !item.slot_name.is_empty();
    match item.action {
        0 if named => {
            let slot = storage::load_mouse_slot(&item.slot_name).ok_or_else(missing)?;
            eng.start_clicker_with(slot.config);
        }
        0 => eng.toggle_clicker(),
        2 if named => {
            let doc = storage::load_named_macro(&item.slot_name).ok_or_else(missing)?;
            if !eng.play_saved_macro(doc) {
                return Err(i18n::tf("scheduler_skipped_empty", &[&item.slot_name]));
            }
        }
        2 => {
            if !eng.toggle_macro_play_with_delay(0) {
                return Err(i18n::t("scheduler_skipped_no_steps").to_string());
            }
        }
        _ => {
            eng.toggle_color_watch();
            if eng.state.load(Ordering::SeqCst) == STATE_IDLE {
                return Err(i18n::t("scheduler_skipped_trigger").to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::host::DevPlugins;
    use crate::data::types::{AppConfig, MacroDoc, MacroStep};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn engine_with(item: ScheduleItem) -> Arc<Engine> {
        let mut cfg = AppConfig::default();
        cfg.scheduler.items.push(item);
        let mut doc = MacroDoc { name: "open in editor".into(), ..Default::default() };
        doc.steps.push(MacroStep { step_type: 0, delay_ms: 5, ..Default::default() });
        Engine::new(cfg, doc)
    }

    #[test]
    fn plugin_fires_enabled_schedules_only() {
        let _dev = DevPlugins::all();
        let mut cfg = SchedulerConfig::default();
        cfg.items.push(ScheduleItem { id: 4, enabled: true, countdown_sec: 1, ..Default::default() });
        cfg.items.push(ScheduleItem { id: 5, enabled: false, countdown_sec: 1, ..Default::default() });
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        let timer = SchedulerHandle::start(&cfg, move |id, finished| {
            let _ = tx.lock().unwrap().send((id, finished));
        })
        .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok((4, true)));
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(timer);
        assert!(rx.recv().is_err(), "stopping must release the callback");
    }

    #[test]
    fn missing_macro_is_skipped_with_a_notice() {
        let _data = storage::TestDataDirGuard::new("scheduler_missing");
        let eng = engine_with(ScheduleItem {
            id: 1,
            enabled: true,
            action: 2,
            slot_name: "deleted macro".into(),
            ..Default::default()
        });
        fire(&eng, 1, true);
        assert_eq!(eng.state.load(Ordering::SeqCst), STATE_IDLE, "nothing else may run instead");
        assert!(eng.take_notice().unwrap().contains("deleted macro"));
        assert!(!lock_or_recover(&eng.config).scheduler.items[0].enabled);
        eng.shutdown();
    }

    #[test]
    fn scheduled_macro_leaves_the_open_macro_alone() {
        let _data = storage::TestDataDirGuard::new("scheduler_macro");
        let mut saved = MacroDoc { name: "nightly".into(), ..Default::default() };
        saved.steps.push(MacroStep { step_type: 0, delay_ms: 5, ..Default::default() });
        storage::try_save_named_macro("nightly", &saved).unwrap();
        let eng = engine_with(ScheduleItem {
            id: 1,
            enabled: true,
            action: 2,
            slot_name: "nightly".into(),
            repeat: true,
            ..Default::default()
        });
        fire(&eng, 1, false);
        assert!(eng.take_notice().is_none());
        assert_eq!(lock_or_recover(&eng.macro_doc).name, "open in editor");
        assert!(lock_or_recover(&eng.config).scheduler.items[0].enabled);
        eng.shutdown();
    }
}
