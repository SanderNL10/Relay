//! Title bar buttons, closing, and switching tabs.

use crate::app::*;

pub(crate) fn wire_window(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>, tray: &Rc<TrayHandle>) {
    // Custom Topbar window controls (drag, minimize, close)
    {
        let uw = ui.as_weak();
        ui.on_window_drag(move |dx, dy| {
            if let Some(u) = uw.upgrade() {
                let pos = u.window().position();
                let sf = u.window().scale_factor();
                u.window().set_position(PhysicalPosition::new(
                    pos.x + (dx * sf) as i32,
                    pos.y + (dy * sf) as i32,
                ));
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_window_minimize(move || {
            if let Some(u) = uw.upgrade() {
                u.window().set_minimized(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        ui.on_window_close(move || {
            let to_tray = e.config.lock().unwrap().safety.minimize_to_tray;
            if let Some(u) = uw.upgrade() {
                let _ = u.hide();
            }
            if !to_tray {
                if let Some(h) = st.borrow().hud.as_ref() {
                    h.hide();
                }
                tr.shutdown();
                let _ = slint::quit_event_loop();
            } else {
                input::trim_working_set();
            }
        });
    }

    // App closed = NO bar (keep bar alive when hiding to tray)
    {
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        ui.window().on_close_requested(move || {
            let to_tray = e.config.lock().unwrap().safety.minimize_to_tray;
            if to_tray {
                input::trim_working_set();
                CloseRequestResponse::HideWindow
            } else {
                if let Some(h) = st.borrow().hud.as_ref() {
                    h.hide();
                }
                tr.shutdown();
                let _ = slint::quit_event_loop();
                CloseRequestResponse::HideWindow
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_tab_changed(move || {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            let had_pick = s.pick_mode != PickMode::None || s.pick_overlay.is_some();
            let cleanup = if had_pick {
                Some(take_pick_cleanup(&mut s))
            } else {
                s.pick_mode = PickMode::None;
                s.pick_armed = false;
                None
            };
            let was_capturing = s.capture_keys || s.rebind_step_key || s.rebinding_slot.is_some();
            let had_armed = s.clear_confirm_until.is_some()
                || s.delete_preset_confirm.is_some()
                || s.update_confirm_until.is_some()
                || s.pending_macro_load.is_some();
            s.capture_keys = false;
            s.rebind_step_key = false;
            s.rebinding_slot = None;
            s.clear_confirm_until = None;
            s.delete_preset_confirm = None;
            s.update_confirm_until = None;
            s.pending_macro_load = None;
            e.suppress_hotkeys.store(false, Ordering::Relaxed);
            let ui = uw.upgrade();
            if let Some(u) = &ui {
                let cur_tab = u.get_active_tab();
                if let Some(idx) = slint::Model::iter(&u.get_nav_tabs()).position(|t| t.id == cur_tab) {
                    u.set_active_nav_index(idx as i32);
                }
                u.set_clear_macro_armed(false);
                u.set_win_menu_open(false);
                u.set_lang_menu_open(false);
                u.set_preset_menu_open(false);
                u.set_color_macro_menu_open(false);
                if cur_tab != plugins::TAB_PLUGINS {
                    u.set_plugins_detail_open(false);
                }
                s.clear_window_cache(u);
                i18n::flags::clear_cache();
            }
            drop(s);
            if let (Some(u), Some(cleanup)) = (ui.as_ref(), cleanup) {
                cleanup.finish(u, &st);
            }
            // Lazy-load tab-specific plugin UI models/thumbnails only when that tab is opened.
            if let Some(u) = ui.as_ref() {
                match u.get_active_tab() {
                    plugins::TAB_PLUGINS => callbacks::plugins::refresh_plugins_ui(u, &e, &st.borrow()),
                    plugins::TAB_THEMES => {
                        let cfg = {
                            let c = lock_or_recover(&e.config);
                            c.plugins
                                .is_enabled(plugins::PLUGIN_THEMES)
                                .then(|| c.theme.clone())
                        };
                        if let Some(cfg) = cfg {
                            callbacks::themes::ensure_theme_thumbs_loaded_async(u, false);
                            callbacks::themes::refresh_themes_ui(u, &cfg);
                        }
                    }
                    plugins::TAB_SCHEDULER => {
                        let cfg = {
                            let c = lock_or_recover(&e.config);
                            c.plugins
                                .is_enabled(plugins::PLUGIN_SCHEDULER)
                                .then(|| c.scheduler.clone())
                        };
                        if let Some(cfg) = cfg {
                            callbacks::scheduler::refresh_scheduler_ui(u, &cfg);
                        }
                    }
                    _ => {}
                }
                if had_pick || was_capturing || had_armed {
                    sync_all(u, &e, &st.borrow(), false);
                }
            }
        });
    }
}
