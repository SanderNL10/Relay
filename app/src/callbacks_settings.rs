use crate::*;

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
    callbacks_plugins::refresh_nav_tabs(u, e);
    if u.get_active_tab() == plugins::TAB_PLUGINS {
        callbacks_plugins::refresh_plugins_ui(u, e, s);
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
        callbacks_v3::refresh_themes_ui(u, &tc);
    }
    sync_all(u, e, s, false);
}

pub(crate) fn wire_settings(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Wire Language Picker Callbacks
    {
        let uw = ui.as_weak();
        ui.on_open_language_picker(move || {
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
                    sfx::play(sfx::Sound::Tap);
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
                && !crate::engine::lock_or_recover(&e.config)
                    .plugins
                    .is_enabled(plugins::PLUGIN_SCREEN_TRIGGER)
            {
                return;
            }
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
                    sfx::set_enabled(c.safety.sounds);
                }
                storage::save_config(&c);
            }
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
        ui.on_pick_step_click(move || {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::EditStepClick);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_normalize_inputs(move || {
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_open_window_picker(move || {
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
            sfx::play(sfx::Sound::Tap);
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
        ui.on_tab_changed(move || {
            sfx::play(sfx::Sound::Tap);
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
                    plugins::TAB_PLUGINS => callbacks_plugins::refresh_plugins_ui(u, &e, &st.borrow()),
                    plugins::TAB_THEMES => {
                        let cfg = {
                            let c = crate::engine::lock_or_recover(&e.config);
                            c.plugins
                                .is_enabled(plugins::PLUGIN_THEMES)
                                .then(|| c.theme.clone())
                        };
                        if let Some(cfg) = cfg {
                            callbacks_v3::ensure_theme_thumbs_loaded_async(u, false);
                            callbacks_v3::refresh_themes_ui(u, &cfg);
                        }
                    }
                    plugins::TAB_SCHEDULER => {
                        let cfg = {
                            let c = crate::engine::lock_or_recover(&e.config);
                            c.plugins
                                .is_enabled(plugins::PLUGIN_SCHEDULER)
                                .then(|| c.scheduler.clone())
                        };
                        if let Some(cfg) = cfg {
                            callbacks_v3::refresh_scheduler_ui(u, &cfg);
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
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_save_macro(move |name| {
            let nm = name.trim().to_string();
            if nm.is_empty() {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), i18n::t("macro_toast_enter_name"));
                }
                return;
            }
            let existing = storage::list_named_macros();
            let requested = storage::sanitize_name(&nm);
            // "Save" is for new macros. Never overwrite an existing saved macro by name;
            // updating an existing one is the explicit Update button.
            let unique = storage::unique_macro_name(&requested, &existing);
            let res = {
                let mut doc = e.macro_doc.lock().unwrap();
                doc.hotkeys = None;
                doc.hud = None;
                let saved = storage::try_save_named_macro(&unique, &doc);
                if let Ok(ref saved) = saved {
                    doc.name = saved.clone();
                }
                saved.map(|saved| (saved, macro_signature(&doc)))
            };
            let mut s = st.borrow_mut();
            match res {
                Ok((saved, sig)) => {
                    s.macro_baseline = Some(sig);
                    s.pending_macro_load = None;
                    s.refresh_saved_macros();
                    sfx::play(sfx::Sound::Success);
                    if let Some(u) = uw.upgrade() {
                        u.set_macro_save_name("".into());
                        let msg = if saved != requested {
                            i18n::tf("macro_toast_saved_taken", &[&saved])
                        } else {
                            i18n::tf("macro_toast_saved", &[&saved])
                        };
                        show_toast(&u, &mut s, msg);
                        sync_all(&u, &e, &s, false);
                    }
                }
                Err(err) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut s, err);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_update_saved_macro(move || {
            let (name, sig_now) = {
                let doc = e.macro_doc.lock().unwrap();
                (doc.name.clone(), macro_signature(&doc))
            };
            let mut s = st.borrow_mut();
            if !s.saved_macros.iter().any(|(n, ..)| n == &name) {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, i18n::t("macro_toast_not_saved_yet"));
                }
                return;
            }
            if s.macro_baseline.as_deref() == Some(sig_now.as_str()) {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, i18n::tf("macro_toast_already_up_to_date", &[&name]));
                }
                return;
            }
            let res = {
                let mut doc = e.macro_doc.lock().unwrap();
                doc.hotkeys = None;
                doc.hud = None;
                storage::try_save_named_macro(&name, &doc).map(|_| macro_signature(&doc))
            };
            let sig = match res {
                Ok(sig) => sig,
                Err(err) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut s, err);
                    }
                    return;
                }
            };
            s.macro_baseline = Some(sig);
            s.pending_macro_load = None;
            s.refresh_saved_macros();
            sfx::play(sfx::Sound::Success);
            if let Some(u) = uw.upgrade() {
                u.set_macro_save_name("".into());
                show_toast(&u, &mut s, i18n::tf("macro_toast_updated", &[&name]));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_save_macro_as_new(move |name| {
            let requested = name.trim().to_string();
            let existing = storage::list_named_macros();
            let unique = {
                let doc = e.macro_doc.lock().unwrap();
                let base = if requested.is_empty() {
                    if existing.iter().any(|n| n == &doc.name) {
                        format!("{} copy", doc.name)
                    } else {
                        "Untitled".to_string()
                    }
                } else {
                    requested.clone()
                };
                storage::unique_macro_name(&base, &existing)
            };
            let res = {
                let mut doc = e.macro_doc.lock().unwrap();
                doc.hotkeys = None;
                doc.hud = None;
                let saved = storage::try_save_named_macro(&unique, &doc);
                if let Ok(ref saved) = saved {
                    doc.name = saved.clone();
                }
                saved.map(|saved| (saved, macro_signature(&doc)))
            };
            let mut s = st.borrow_mut();
            match res {
                Ok((saved, sig)) => {
                    s.macro_baseline = Some(sig);
                    s.pending_macro_load = None;
                    s.refresh_saved_macros();
                    sfx::play(sfx::Sound::Success);
                    if let Some(u) = uw.upgrade() {
                        u.set_macro_save_name("".into());
                        let msg = if !requested.is_empty()
                            && saved != storage::sanitize_name(&requested)
                        {
                            i18n::tf("macro_toast_saved_new_taken", &[&saved])
                        } else {
                            i18n::tf("macro_toast_saved_new", &[&saved])
                        };
                        show_toast(&u, &mut s, msg);
                        sync_all(&u, &e, &s, false);
                    }
                }
                Err(err) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut s, err);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_load_macro(move |idx| {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            // Switching away from a macro with unsaved edits would drop them; ask first.
            let dirty = {
                let doc = e.macro_doc.lock().unwrap();
                let is_saved = s.saved_macros.iter().any(|(n, ..)| n == &doc.name);
                if is_saved {
                    s.macro_baseline.as_deref() != Some(macro_signature(&doc).as_str())
                } else {
                    !doc.steps.is_empty()
                }
            };
            if dirty {
                let now = Instant::now();
                let confirmed = matches!(s.pending_macro_load, Some((target, until)) if target == idx && now < until);
                if !confirmed {
                    s.pending_macro_load = Some((idx, now + Duration::from_secs(4)));
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut s, i18n::t("macro_toast_unsaved_discard"));
                        sync_all(&u, &e, &s, false);
                    }
                    return;
                }
            }
            s.pending_macro_load = None;
            if idx < 0 {
                e.stop_all_and_wait(Duration::from_millis(250));
                let blank = types::MacroDoc::default();
                *e.macro_doc.lock().unwrap() = blank;
                s.selected_step = None;
                s.macro_baseline = None;
                s.undo.borrow_mut().reset();
                if let Some(u) = uw.upgrade() {
                    u.set_macro_save_name("".into());
                    u.set_macro_subtab(0);
                    show_toast(&u, &mut s, i18n::t("macro_toast_started_new"));
                    sync_all(&u, &e, &s, true);
                }
                return;
            }
            if let Some((name, ..)) = s.saved_macros.get(idx as usize).cloned() {
                if let Some(mut loaded) = storage::load_named_macro(&name) {
                    e.stop_all_and_wait(Duration::from_millis(250));
                    // Shortcuts and floating bar are global Settings. Old saved files never override them.
                    loaded.hotkeys = None;
                    loaded.hud = None;
                    let sig = macro_signature(&loaded);
                    *e.macro_doc.lock().unwrap() = loaded.clone();
                    s.selected_step = None;
                    s.macro_baseline = Some(sig);
                    s.undo.borrow_mut().reset();
                    if let Some(u) = uw.upgrade() {
                        u.set_macro_save_name("".into());
                        u.set_macro_subtab(0);
                        show_toast(&u, &mut s, i18n::tf("macro_toast_loaded", &[&name]));
                        sync_all(&u, &e, &s, true);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_delete_saved_macro(move |idx| {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            let Some((name, ..)) = s.saved_macros.get(idx as usize).cloned() else {
                return;
            };
            let now = Instant::now();
            let confirmed = matches!(s.delete_preset_confirm, Some((i, until)) if i == idx as usize && now < until);
            if !confirmed {
                s.delete_preset_confirm = Some((idx as usize, now + Duration::from_secs(3)));
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut s, i18n::tf("macro_toast_delete_confirm", &[&name]));
                }
                return;
            }
            s.delete_preset_confirm = None;
            let was_active = e.macro_doc.lock().map(|d| d.name == name).unwrap_or(false);
            storage::delete_named_macro(&name);
            if was_active {
                s.macro_baseline = None;
            }
            s.pending_macro_load = None;
            s.refresh_saved_macros();
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, i18n::tf("macro_toast_deleted", &[&name]));
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_export_current_macro(move || {
            sfx::play(sfx::Sound::Tap);
            let doc = e.macro_doc.lock().unwrap().clone();
            if doc.steps.is_empty() {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), i18n::t("macro_toast_add_before_export"));
                }
                return;
            }
            let def_name = storage::sanitize_name(&doc.name);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = win_app::save_macro_dialog(&def_name);
            e.suppress_hotkeys
                .store(st.borrow().is_capturing_any_key(), Ordering::Relaxed);
            if let Some(p) = path {
                let res = storage::export_macro_to_path(&p, &doc);
                if let Some(u) = uw.upgrade() {
                    let mut s = st.borrow_mut();
                    match res {
                        Ok(()) => {
                            sfx::play(sfx::Sound::Success);
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("macro.json");
                            show_toast(&u, &mut s, i18n::tf("macro_toast_exported", &[fname]));
                        }
                        Err(err) => show_toast(&u, &mut s, err),
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_export_saved_macro(move |idx| {
            sfx::play(sfx::Sound::Tap);
            let Some((name, ..)) = st.borrow().saved_macros.get(idx as usize).cloned() else {
                return;
            };
            let Some(doc) = storage::load_named_macro(&name) else {
                return;
            };
            let def_name = storage::sanitize_name(&name);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = win_app::save_macro_dialog(&def_name);
            e.suppress_hotkeys
                .store(st.borrow().is_capturing_any_key(), Ordering::Relaxed);
            if let Some(p) = path {
                let res = storage::export_macro_to_path(&p, &doc);
                if let Some(u) = uw.upgrade() {
                    let mut s = st.borrow_mut();
                    match res {
                        Ok(()) => {
                            sfx::play(sfx::Sound::Success);
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("macro.json");
                            show_toast(&u, &mut s, i18n::tf("macro_toast_exported", &[fname]));
                        }
                        Err(err) => show_toast(&u, &mut s, err),
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_import_macro(move || {
            sfx::play(sfx::Sound::Tap);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = win_app::open_macro_dialog();
            e.suppress_hotkeys
                .store(st.borrow().is_capturing_any_key(), Ordering::Relaxed);
            let Some(p) = path else {
                return;
            };
            match storage::import_macro_from_path(&p) {
                Ok(mut doc) => {
                    let existing = storage::list_named_macros();
                    let orig = doc.name.clone();
                    let saved_name = storage::unique_macro_name(&orig, &existing);
                    doc.name = saved_name.clone();
                    if let Err(err) = storage::try_save_named_macro(&saved_name, &doc) {
                        if let Some(u) = uw.upgrade() {
                            show_toast(&u, &mut st.borrow_mut(), err);
                        }
                        return;
                    }
                    let sig = macro_signature(&doc);
                    e.stop_all_and_wait(Duration::from_millis(250));
                    *e.macro_doc.lock().unwrap() = doc;
                    let mut s = st.borrow_mut();
                    s.selected_step = None;
                    s.macro_baseline = Some(sig);
                    s.undo.borrow_mut().reset();
                    s.pending_macro_load = None;
                    s.refresh_saved_macros();
                    sfx::play(sfx::Sound::Success);
                    if let Some(u) = uw.upgrade() {
                        u.set_macro_save_name("".into());
                        u.set_macro_subtab(0);
                        let msg = if saved_name != orig {
                            i18n::tf("macro_toast_imported_as", &[&saved_name])
                        } else {
                            i18n::tf("macro_toast_imported", &[&saved_name])
                        };
                        show_toast(&u, &mut s, msg);
                        sync_all(&u, &e, &s, true);
                    }
                }
                Err(err) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), err);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_update_notify(move || {
            sfx::play(sfx::Sound::Tap);
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.update_notifications = !c.safety.update_notifications;
                storage::save_config(&c);
                c.safety.update_notifications
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    if enabled {
                        i18n::t("settings_toast_update_notify_on")
                    } else {
                        i18n::t("settings_toast_update_notify_off")
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_whats_new_after_update(move || {
            sfx::play(sfx::Sound::Tap);
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.show_whats_new_after_update = !c.safety.show_whats_new_after_update;
                storage::save_config(&c);
                c.safety.show_whats_new_after_update
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    if enabled {
                        i18n::t("settings_toast_whats_new_on")
                    } else {
                        i18n::t("settings_toast_whats_new_off")
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_windows_app(move || {
            sfx::play(sfx::Sound::Tap);
            let was_on = e.config.lock().unwrap().safety.windows_app_registered;
            // Change the Windows registration first; only persist the switch when it succeeds.
            let (now_on, msg) = if !was_on {
                match std::env::current_exe() {
                    Ok(p) => match win_app::register_windows_app(&p) {
                        Ok(()) => (true, i18n::t("settings_toast_win_app_on").to_string()),
                        Err(err) => (false, err),
                    },
                    Err(_) => (false, i18n::t("settings_toast_locate_exe").to_string()),
                }
            } else {
                match win_app::unregister_windows_app() {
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
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_set_changelog_detail_mode(move |mode| {
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_changelog_detail_mode(mode.clamp(0, 1));
                sync_update_ui(&u, &st.borrow());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_open_whats_new(move || {
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                sync_update_ui(&u, &st.borrow());
                u.set_whats_new_open(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_close_whats_new(move || {
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_whats_new_open(false);
            }
        });
    }
    {
        ui.on_open_github_repo(move || {
            sfx::play(sfx::Sound::Tap);
            win_app::open_url("https://github.com/SanderNL10/Relay");
        });
    }
    {
        ui.on_open_discord(move || {
            sfx::play(sfx::Sound::Tap);
            win_app::open_url("https://discord.gg/AxVB3JEEbJ");
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_update_action(move || {
            sfx::play(sfx::Sound::Tap);
            let Some(u) = uw.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();
            if s.update_checking || s.update_downloading {
                return;
            }
            if let Some(info) = s.update_available.clone() {
                let now = Instant::now();
                let armed = matches!(s.update_confirm_until, Some(until) if now < until);
                if !armed {
                    s.update_confirm_until = Some(now + Duration::from_secs(6));
                    show_toast(
                        &u,
                        &mut s,
                        i18n::tf("update_toast_confirm", &[&info.tag]),
                    );
                    sync_update_ui(&u, &s);
                    return;
                }
                s.update_confirm_until = None;
                s.update_downloading = true;
                s.update_status = Some(i18n::tf("update_status_downloading", &[&info.tag]));
                u.set_update_progress(0.0);
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let tx_p = tx.clone();
                        let res = updater::download_and_stage_update(&info, move |dl, tot| {
                            let pct = if tot > 0 {
                                (dl as f32 / tot as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let _ = tx_p.send(UpdateEvent::Progress {
                                pct,
                                downloaded_bytes: dl,
                                total_bytes: tot,
                            });
                        });
                        let _ = tx.send(UpdateEvent::DownloadDone(res));
                    });
            } else {
                s.update_checking = true;
                s.update_status = Some(i18n::t("update_status_checking").to_string());
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let res = updater::check_latest_release();
                        let _ = tx.send(UpdateEvent::CheckDone {
                            manual: true,
                            result: res,
                        });
                    });
            }
        });
    }

}
