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
                c.color.mode = m.clamp(0, 2) as u8;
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
            let (picked, mode, area_picked, search_scope, action, has_steps, has_tmpl) = {
                let c = e.config.lock().unwrap();
                let d = e.macro_doc.lock().unwrap();
                let t = e.color_template.lock().unwrap();
                (
                    c.color.color_picked,
                    c.color.mode,
                    c.color.area_picked,
                    c.color.search_scope,
                    c.color.action,
                    d.steps.iter().any(|s| s.enabled),
                    t.is_some(),
                )
            };
            if mode == 2 {
                if !has_tmpl {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Capture an image first");
                    }
                    return;
                }
                if search_scope == 1 && !area_picked {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Pick a search area first");
                    }
                    return;
                }
            } else {
                if !picked {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Pick a color on screen first");
                    }
                    return;
                }
                if mode == 1 && !area_picked {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), "Pick a search area first");
                    }
                    return;
                }
            }
            if action == 1 && !has_steps {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), "Add or record macro steps first");
                }
                return;
            }
            e.toggle_color_watch();
        });
    }
}
