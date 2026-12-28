//! Settings tab: language, hotkeys, target window, sounds, effects and links.

use crate::app::*;

fn build_language_items(query: &str) -> Vec<LanguageItem> {
    let active = i18n::current_code();
    i18n::filter_languages(query)
        .into_iter()
        .map(|lang| LanguageItem {
            code: lang.code.into(),
            flag: lang.flag_emoji.into(),
            flag_icon: i18n::flags::flag_image(lang.code),
            font_family: i18n::font_for_code(lang.code).into(),
            font_scale: i18n::font_scale_for_code(lang.code),
            name: lang.native_name.into(),
            english_name: lang.english_name.into(),
            active: lang.code == active,
        })
        .collect()
}

fn apply_selected_language(
    u: &MainWindow,
    e: &Arc<Engine>,
    s: &mut UiState,
    code: &str,
) {
    let meta = i18n::set_language(code);
    {
        let mut c = e.config.lock().unwrap();
        c.safety.language = meta.code.to_string();
        storage::save_config(&c);
    }
    i18n::apply_to_main(u);
    u.set_welcome_lang(meta.native_name.into());
    u.set_welcome_lang_flag(i18n::flags::flag_image(meta.code));
    if let Some(hud) = s.hud.as_ref() {
        hud.edit(|s| s.text = i18n::hud_text());
    }
    u.set_lang_menu_open(false);
    u.set_lang_search_text("".into());
    let uw_clear = u.as_weak();
    Timer::single_shot(Duration::from_millis(260), move || {
        if let Some(u) = uw_clear.upgrade() {
            if !u.get_lang_menu_open() {
                u.set_filtered_languages(ModelRc::default());
            }
        }
    });
    show_toast(
        u,
        s,
        i18n::tf("settings_toast_language", &[meta.native_name]),
    );
    callbacks::plugins::refresh_nav_tabs(u, e);
    if u.get_active_tab() == plugins::TAB_PLUGINS {
        callbacks::plugins::refresh_plugins_ui(u, e, s);
    }
    let theme_cfg = {
        let c = e.config.lock().unwrap();
        if c.plugins.is_enabled(plugins::PLUGIN_THEMES) {
            Some(c.theme.clone())
        } else {
            None
        }
    };
    if let Some(tc) = theme_cfg {
        callbacks::themes::refresh_themes_ui(u, &tc);
    }
    sync_all(u, e, s, false);
}

pub(crate) fn wire_settings(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Wire Language Picker Callbacks
    {
        let uw = ui.as_weak();
        ui.on_open_language_picker(move || {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                let opening = !u.get_lang_menu_open();
                u.set_win_menu_open(false);
                if opening {
                    u.set_lang_search_text("".into());
                    let items = build_language_items("");
                    u.set_filtered_languages(ModelRc::new(VecModel::from(items)));
                } else {
                    let uw_clear = u.as_weak();
                    Timer::single_shot(Duration::from_millis(260), move || {
                        if let Some(u) = uw_clear.upgrade() {
                            if !u.get_lang_menu_open() {
                                u.set_filtered_languages(ModelRc::default());
                            }
                        }
                    });
                }
                u.set_lang_menu_open(opening);
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_search_languages(move |q| {
            if let Some(u) = uw.upgrade() {
                let items = build_language_items(q.as_str());
                u.set_filtered_languages(ModelRc::new(VecModel::from(items)));
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_language(move |code| {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                apply_selected_language(&u, &e, &mut s, code.as_str());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_first_language(move || {
            if let Some(u) = uw.upgrade() {
                let q = u.get_lang_search_text();
                if let Some(first) = i18n::filter_languages(q.as_str()).first() {
                    sounds::play(sounds::Sound::Tap);
                    let mut s = st.borrow_mut();
                    apply_selected_language(&u, &e, &mut s, first.code);
                }
            }
        });
    }

    // Wire Settings Callbacks
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_rebind_hotkey(move |slot| {
            if !(0..=4).contains(&slot) {
                return;
            }
            if slot == 4
                && !lock_or_recover(&e.config)
                    .plugins
                    .is_enabled(plugins::PLUGIN_SCREEN_TRIGGER)
            {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if s.rebinding_slot == Some(slot as u8) {
                s.rebinding_slot = None;
                e.suppress_hotkeys.store(false, Ordering::Relaxed);
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, i18n::t("settings_toast_rebind_cancelled"));
                    sync_all(&u, &e, &s, false);
                }
                return;
            }
            s.rebinding_slot = Some(slot as u8);
            s.capture_keys = false;
            s.rebind_step_key = false;
            s.snapshot_keys();
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, i18n::t("settings_toast_press_key"));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_tray(move || {
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.safety.minimize_to_tray = !c.safety.minimize_to_tray;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    for (effects, cb) in [(true, 0), (false, 1)] {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let handler = move || {
            {
                let mut c = e.config.lock().unwrap();
                if effects {
                    c.safety.effects = !c.safety.effects;
                } else {
                    c.safety.sounds = !c.safety.sounds;
                    sounds::set_enabled(c.safety.sounds);
                }
                storage::save_config(&c);
            }
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        };
        if cb == 0 {
            ui.on_toggle_effects(handler)
        } else {
            ui.on_toggle_sounds(handler)
        }
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_corner(move || {
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.safety.corner_flick_failsafe = !c.safety.corner_flick_failsafe;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_refresh_windows(move || {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            s.windows = enumerate_windows(0);
            s.win_idx = 0;
            let n = s.windows.len();
            if let Some(u) = uw.upgrade() {
                show_toast(
                    &u,
                    &mut s,
                    i18n::tf("settings_toast_found_windows", &[&n.to_string()]),
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_cycle_target_window(move || {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if s.windows.is_empty() {
                s.windows = enumerate_windows(0);
            }
            if !s.windows.is_empty() {
                s.win_idx %= s.windows.len();
                let w = s.windows[s.win_idx].clone();
                s.win_idx = (s.win_idx + 1) % s.windows.len();
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = w.hwnd;
                c.safety.target_title = w.title;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_open_window_picker(move || {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            s.windows = enumerate_windows(0);
            let cur_hwnd = e.config.lock().unwrap().safety.target_hwnd;
            let items: Vec<WindowItem> = s
                .windows
                .iter()
                .map(|w| WindowItem {
                    title: w.title.clone().into(),
                    active: w.hwnd == cur_hwnd && cur_hwnd != 0,
                })
                .collect();
            if let Some(u) = uw.upgrade() {
                u.set_lang_menu_open(false);
                u.set_open_windows(ModelRc::new(VecModel::from(items)));
                u.set_win_menu_open(!u.get_win_menu_open());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_target_window(move |idx| {
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            let msg = if idx < 0 {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = 0;
                c.safety.target_title.clear();
                c.safety.background_window_mode = false;
                storage::save_config(&c);
                i18n::t("settings_toast_cleared_window").to_string()
            } else if let Some(w) = s.windows.get(idx as usize).cloned() {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = w.hwnd;
                c.safety.target_title = w.title.clone();
                storage::save_config(&c);
                i18n::tf("settings_toast_target_set", &[&w.title])
            } else {
                return;
            };
            if let Some(u) = uw.upgrade() {
                u.set_win_menu_open(false);
                s.clear_window_cache(&u);
                show_toast(&u, &mut s, msg);
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_clear_target_window(move || {
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.safety.target_hwnd = 0;
                c.safety.target_title.clear();
                c.safety.background_window_mode = false;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut st.borrow_mut(), i18n::t("settings_toast_cleared_window"));
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_bg_mode(move || {
            sounds::play(sounds::Sound::Tap);
            let blocked = {
                let mut c = e.config.lock().unwrap();
                if !c.safety.background_window_mode && c.safety.target_hwnd == 0 {
                    true
                } else {
                    c.safety.background_window_mode = !c.safety.background_window_mode;
                    storage::save_config(&c);
                    false
                }
            };
            if let Some(u) = uw.upgrade() {
                if blocked {
                    show_toast(&u, &mut st.borrow_mut(), i18n::t("settings_toast_pick_window_first"));
                }
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_windows_app(move || {
            sounds::play(sounds::Sound::Tap);
            let was_on = e.config.lock().unwrap().safety.windows_app_registered;
            // Change the Windows registration first; only persist the switch when it succeeds.
            let (now_on, msg) = if !was_on {
                match std::env::current_exe() {
                    Ok(p) => match shell::register_windows_app(&p) {
                        Ok(()) => (true, i18n::t("settings_toast_win_app_on").to_string()),
                        Err(err) => (false, err),
                    },
                    Err(_) => (false, i18n::t("settings_toast_locate_exe").to_string()),
                }
            } else {
                match shell::unregister_windows_app() {
                    Ok(()) => (false, i18n::t("settings_toast_win_app_off").to_string()),
                    Err(err) => (true, err),
                }
            };
            {
                let mut c = e.config.lock().unwrap();
                c.safety.windows_app_registered = now_on;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(&u, &mut s, msg);
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        ui.on_open_github_repo(move || {
            sounds::play(sounds::Sound::Tap);
            shell::open_url("https://github.com/SanderNL10/Relay");
        });
    }
    {
        ui.on_open_discord(move || {
            sounds::play(sounds::Sound::Tap);
            shell::open_url("https://discord.gg/AxVB3JEEbJ");
        });
    }
}
