//! Turns the Floating Mini Bar and its widgets on and off.

use crate::app::*;

pub(crate) fn wire_floating_bar(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {

    // Wire Floating Bar
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_hud(move || {
            let show = {
                let mut c = e.config.lock().unwrap();
                if !c.plugins.is_enabled(plugins::PLUGIN_FLOATING_BAR) {
                    return;
                }
                sounds::play(sounds::Sound::Tap);
                c.safety.hud_enabled = !c.safety.hud_enabled;
                storage::save_config(&c);
                c.safety.hud_enabled
            };
            ensure_hud(uw.clone(), e.clone(), &mut st.borrow_mut(), show);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_hud_widget(move |slot| {
            let blocked = {
                let mut c = e.config.lock().unwrap();
                if !c.plugins.is_enabled(plugins::PLUGIN_FLOATING_BAR) {
                    return;
                }
                let enabled = c.hud.enabled_count();
                let target = match slot {
                    0 => &mut c.hud.show_status,
                    1 => &mut c.hud.show_clicks,
                    2 => &mut c.hud.show_cps,
                    3 => &mut c.hud.show_clicker_btn,
                    4 => &mut c.hud.show_play_btn,
                    5 => &mut c.hud.show_rec_btn,
                    6 => &mut c.hud.show_open_btn,
                    _ => return,
                };
                if *target && enabled <= 1 {
                    true
                } else {
                    *target = !*target;
                    storage::save_config(&c);
                    sounds::play(sounds::Sound::Tap);
                    false
                }
            };
            if let Some(u) = uw.upgrade() {
                if blocked {
                    show_toast(
                        &u,
                        &mut st.borrow_mut(),
                        Note::Warning,
                        i18n::t("settings_toast_keep_hud_widget"),
                    );
                }
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
}
