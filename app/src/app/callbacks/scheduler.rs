//! Scheduler tab.

use crate::data::types::ScheduleItem;
use crate::app::*;

pub(crate) fn refresh_scheduler_ui(ui: &MainWindow, cfg: &types::SchedulerConfig) {
    let rows: Vec<ScheduleRowItem> = cfg
        .items
        .iter()
        .map(|item| {
            let when = if item.kind == 0 {
                i18n::tf("scheduler_every_sec", &[&item.countdown_sec.to_string()])
            } else {
                format!("{:02}:{:02}", item.clock_hour, item.clock_min)
            };
            let act = i18n::t(match item.action {
                0 => "scheduler_start_mouse",
                1 => "scheduler_stop_all",
                2 => "scheduler_start_macro",
                _ => "scheduler_start_trigger",
            });
            let mut parts = vec![when, act.to_string()];
            if !item.slot_name.is_empty() {
                parts.push(item.slot_name.clone());
            }
            if item.repeat {
                parts.push(i18n::t("scheduler_repeat").to_string());
            }
            ScheduleRowItem {
                id: item.id as i32,
                label: item.label.as_str().into(),
                summary: parts.join(" · ").into(),
                enabled: item.enabled,
            }
        })
        .collect();
    ui.set_scheduler_rows(ModelRc::new(VecModel::from(rows)));
}

pub(crate) fn wire_scheduler(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {

    // Scheduler
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_add(move |mode, time_txt, action, repeat, rep_sec, slot_name| {
            let mut item = ScheduleItem {
                kind: mode.clamp(0, 1) as u8,
                action: action.clamp(0, 3) as u8,
                repeat,
                repeat_interval_sec: rep_sec.trim().parse::<u32>().unwrap_or(300).max(5),
                slot_name: slot_name.trim().to_string(),
                enabled: true,
                ..Default::default()
            };
            if item.kind == 0 {
                item.countdown_sec = time_txt.trim().parse::<u32>().unwrap_or(60).max(1);
                item.label = i18n::tf("scheduler_every_sec", &[&item.countdown_sec.to_string()]);
            } else {
                let mut parts = time_txt.trim().split(':');
                item.clock_hour = parts.next().and_then(|s| s.parse().ok()).unwrap_or(9).min(23);
                item.clock_min = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0).min(59);
                item.label = format!("{:02}:{:02}", item.clock_hour, item.clock_min);
            }
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                let next_id = c.scheduler.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                item.id = next_id;
                c.scheduler.items.push(item);
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_open_timer_macro_picker(move || {
            sounds::play(sounds::Sound::Tap);
            let Some(u) = uw.upgrade() else { return };
            let opening = !u.get_color_macro_menu_open();
            if opening {
                st.borrow_mut().refresh_saved_macros();
                let picked = u.get_scheduler_macro();
                let items: Vec<WindowItem> = st
                    .borrow()
                    .saved_macros
                    .iter()
                    .map(|(name, steps, _)| WindowItem {
                        title: format!("{name} ({steps})").into(),
                        active: picked == name.as_str(),
                    })
                    .collect();
                u.set_color_macro_options(ModelRc::new(VecModel::from(items)));
            }
            u.set_color_macro_menu_open(opening);
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_select_timer_macro(move |idx| {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                let s = st.borrow();
                let picked = usize::try_from(idx).ok().and_then(|i| s.saved_macros.get(i));
                u.set_scheduler_macro(picked.map(|(name, ..)| name.as_str()).unwrap_or("").into());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_toggle(move |id| {
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                if let Some(it) = c.scheduler.items.iter_mut().find(|x| x.id == id as u64) {
                    it.enabled = !it.enabled;
                }
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_delete(move |id| {
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                c.scheduler.items.retain(|x| x.id != id as u64);
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }

    let cfg = lock_or_recover(&eng.config).clone();
    if cfg.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
        refresh_scheduler_ui(ui, &cfg.scheduler);
    }
}
