use crate::*;

pub(crate) fn wire_color(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_mode(move |m| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.mode = m.clamp(0, 1) as u8;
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
        ui.on_capture_color_image(move || {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::ColorImage);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_search_scope(move |scope| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.search_scope = scope.clamp(0, 1) as u8;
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
        ui.on_pick_color_spot(move || {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::ColorSpot);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_color_area(move || {
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                start_pick(&u, &e, &mut s, PickMode::ColorArea);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_tol(move |p| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.tolerance_preset = p.clamp(0, 2) as u8;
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
        ui.on_set_color_watch_when(move |w| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.watch_when = w.clamp(0, 1) as u8;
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
        ui.on_set_color_action(move |a| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.action = a.clamp(0, 1) as u8;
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
        ui.on_cycle_color_macro(move || {
            sfx::play(sfx::Sound::Tap);
            st.borrow_mut().refresh_saved_macros();
            let names: Vec<String> = st
                .borrow()
                .saved_macros
                .iter()
                .map(|(n, _, _)| n.clone())
                .collect();
            let mut c = e.config.lock().unwrap();
            if names.is_empty() {
                c.color.macro_target_kind = 0;
                c.color.macro_target_name.clear();
            } else if c.color.macro_target_kind == 1 {
                if let Some(pos) = names.iter().position(|n| n == &c.color.macro_target_name) {
                    if pos + 1 < names.len() {
                        c.color.macro_target_name = names[pos + 1].clone();
                    } else {
                        c.color.macro_target_kind = 0;
                        c.color.macro_target_name.clear();
                    }
                } else {
                    c.color.macro_target_kind = 1;
                    c.color.macro_target_name = names[0].clone();
                }
            } else {
                c.color.macro_target_kind = 1;
                c.color.macro_target_name = names[0].clone();
            }
            storage::save_config(&c);
            drop(c);
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_browse_color_macro(move || {
            sfx::play(sfx::Sound::Tap);
            e.suppress_hotkeys.store(true, Ordering::SeqCst);
            let picked = win_app::open_macro_dialog();
            e.suppress_hotkeys.store(false, Ordering::SeqCst);
            let Some(path) = picked else {
                return;
            };
            match storage::import_macro_from_path(&path) {
                Ok(doc) if doc.steps.iter().any(|s| s.enabled) => {
                    {
                        let mut c = e.config.lock().unwrap();
                        c.color.macro_target_kind = 2;
                        c.color.macro_target_name = path.to_string_lossy().into_owned();
                        storage::save_config(&c);
                    }
                    sfx::play(sfx::Sound::Success);
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Macro file linked to trigger");
                        sync_all(&u, &e, &st.borrow(), false);
                    }
                }
                Ok(_) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Macro file has no enabled steps");
                    }
                }
                Err(msg) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), msg);
                    }
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_button(move |b| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.button = b.clamp(0, 2) as u8;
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
        ui.on_set_color_after_match(move |v| {
            sfx::play(sfx::Sound::Tap);
            {
                let mut c = e.config.lock().unwrap();
                c.color.stop_after_match = v == 1;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let e = eng.clone();
        ui.on_set_color_cooldown(move |s| {
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = e.config.lock().unwrap();
                c.color.cooldown_ms = v.clamp(50, 10_000);
                storage::save_config(&c);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_color_watch(move || {
            if e.state.load(Ordering::Relaxed) == STATE_WATCHING {
                e.stop_all();
                return;
            }
            let (color_cfg, current_doc, has_tmpl) = {
                let c = e.config.lock().unwrap();
                let d = e.macro_doc.lock().unwrap().clone();
                let t = e.color_template.lock().unwrap();
                (c.color.clone(), d, t.is_some())
            };
            if color_cfg.mode == 0 {
                if !has_tmpl {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Capture an image first");
                    }
                    return;
                }
                if color_cfg.search_scope == 1 && !color_cfg.area_picked {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Pick a search area first");
                    }
                    return;
                }
            } else if !color_cfg.color_picked {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), "Pick a spot on screen first");
                }
                return;
            }
            if color_cfg.action == 1 {
                let valid = Engine::resolve_color_macro(&color_cfg, &current_doc)
                    .map(|d| d.steps.iter().any(|s| s.enabled))
                    .unwrap_or(false);
                if !valid {
                    if let Some(u) = uw.upgrade() {
                        let msg = if color_cfg.macro_target_kind == 0 {
                            "Add or record macro steps first"
                        } else {
                            "Selected macro is missing or empty"
                        };
                        show_toast(&u, &mut st.borrow_mut(), msg);
                    }
                    return;
                }
            }
            e.toggle_color_watch();
        });
    }
}
