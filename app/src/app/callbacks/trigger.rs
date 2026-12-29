//! Trigger tab (Screen Trigger).

use crate::app::callbacks::macro_editor::cancel_capture;
use crate::app::*;

fn screen_trigger_on(e: &Engine) -> bool {
    lock_or_recover(&e.config)
        .plugins
        .is_enabled(plugins::PLUGIN_SCREEN_TRIGGER)
}

pub(crate) fn wire_trigger(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_capture_color_image(move || {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            e.stop_all();
            if let Some(u) = uw.upgrade() {
                u.set_color_macro_menu_open(false);
                // Hide Relay & HUD first, then let winit/DWM pump for 100ms before freezing the screen.
                let gen = {
                    let mut s = st.borrow_mut();
                    cancel_capture(&mut s, &e);
                    s.capture_gen = s.capture_gen.wrapping_add(1);
                    s.color_snapshot = None;
                    s.pick_mode = PickMode::None;
                    s.pick_armed = false;
                    s.pick_r_armed = false;
                    s.pick_r_closing = false;
                    s.color_area_first = None;
                    s.color_drag_cur = None;
                    s.color_hover_pt = None;
                    s.color_hover_rect = None;
                    s.pick_hid_main = true;
                    s.pick_minimized = false;
                    let hud_was_visible = s.hud.as_ref().is_some_and(|h| {
                        let visible = h.is_visible();
                        h.hide();
                        visible
                    });
                    s.pick_hid_hud = hud_was_visible;
                    s.capture_gen
                };
                input::set_own_windows_transitions_disabled(true);
                let _ = u.hide();
                let uw2 = uw.clone();
                let e2 = e.clone();
                let st2 = st.clone();
                Timer::single_shot(Duration::from_millis(100), move || {
                    let Some(u2) = uw2.upgrade() else {
                        input::set_own_windows_transitions_disabled(false);
                        return;
                    };
                    if st2.borrow().capture_gen != gen {
                        return;
                    }
                    let snap = crate::plugins::screen_trigger::ScreenSnapshot::capture();
                    let mut s = st2.borrow_mut();
                    if s.capture_gen != gen {
                        return;
                    }
                    let Some(snap) = snap else {
                        end_pick(&u2, &mut s);
                        show_toast(&u2, &mut s, Note::Error, i18n::t("trigger_toast_capture_failed"));
                        return;
                    };
                    let Some(ov) = pick_overlay::PickOverlay::show_frozen(&snap)
                        .or_else(pick_overlay::PickOverlay::show)
                    else {
                        end_pick(&u2, &mut s);
                        show_toast(&u2, &mut s, Note::Error, i18n::t("trigger_toast_capture_failed"));
                        return;
                    };
                    s.pick_mode = PickMode::TriggerImage;
                    s.pick_overlay = Some(ov);
                    s.color_snapshot = Some(snap);
                    refresh_pick_overlay(&e2, &s);
                });
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_search_scope(move |scope| {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = lock_or_recover(&e.config);
                c.color.search_scope = scope.clamp(0, 1) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                u.set_color_macro_menu_open(false);
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_pick_color_area(move || {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let mut s = st.borrow_mut();
            if let Some(u) = uw.upgrade() {
                u.set_color_macro_menu_open(false);
                cancel_capture(&mut s, &e);
                e.stop_all();
                start_pick(&u, &e, &mut s, PickMode::TriggerArea);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_color_tol(move |p| {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = lock_or_recover(&e.config);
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
        ui.on_set_color_action(move |a| {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = lock_or_recover(&e.config);
                c.color.action = a.clamp(0, 1) as u8;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                u.set_color_macro_menu_open(false);
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_open_color_macro_picker(move || {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let Some(u) = uw.upgrade() else {
                return;
            };
            let opening = !u.get_color_macro_menu_open();
            if opening {
                st.borrow_mut().refresh_saved_macros();
                let (kind, target_name) = {
                    let c = lock_or_recover(&e.config);
                    (c.color.macro_target_kind, c.color.macro_target_name.clone())
                };
                let items: Vec<WindowItem> = st
                    .borrow()
                    .saved_macros
                    .iter()
                    .map(|(name, steps, _)| WindowItem {
                        title: format!("{name} ({steps})").into(),
                        active: kind == 1 && target_name == *name,
                    })
                    .collect();
                u.set_color_macro_options(ModelRc::new(VecModel::from(items)));
            }
            u.set_color_macro_menu_open(opening);
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_select_color_macro(move |idx| {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            if idx < 0 {
                let mut c = lock_or_recover(&e.config);
                c.color.macro_target_kind = 0;
                c.color.macro_target_name.clear();
                storage::save_config(&c);
            } else if let Some((name, _, _)) = st.borrow().saved_macros.get(idx as usize).cloned() {
                let mut c = lock_or_recover(&e.config);
                c.color.macro_target_kind = 1;
                c.color.macro_target_name = name;
                storage::save_config(&c);
            }
            if let Some(u) = uw.upgrade() {
                u.set_color_macro_menu_open(false);
                sync_all(&u, &e, &st.borrow(), false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_browse_color_macro(move || {
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            let prev_suppress = e.suppress_hotkeys.swap(true, Ordering::SeqCst);
            let picked = shell::open_macro_dialog();
            e.suppress_hotkeys.store(prev_suppress, Ordering::SeqCst);
            let Some(path) = picked else {
                return;
            };
            match storage::import_macro_from_path(&path) {
                Ok(doc) if doc.steps.iter().any(|s| s.enabled) => {
                    {
                        let mut c = lock_or_recover(&e.config);
                        c.color.macro_target_kind = 2;
                        c.color.macro_target_name = path.to_string_lossy().into_owned();
                        storage::save_config(&c);
                    }
                    sounds::play(sounds::Sound::Success);
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Done, i18n::t("trigger_toast_linked"));
                        sync_all(&u, &e, &st.borrow(), false);
                    }
                }
                Ok(_) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("trigger_toast_no_enabled"));
                    }
                }
                Err(msg) => {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Error, msg);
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
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = lock_or_recover(&e.config);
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
            if !screen_trigger_on(&e) {
                return;
            }
            sounds::play(sounds::Sound::Tap);
            {
                let mut c = lock_or_recover(&e.config);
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
            if !screen_trigger_on(&e) {
                return;
            }
            if let Ok(v) = s.trim().parse::<u32>() {
                let mut c = lock_or_recover(&e.config);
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
            if !screen_trigger_on(&e) {
                return;
            }
            if e.state.load(Ordering::Relaxed) == STATE_WATCHING {
                e.stop_all();
                return;
            }
            let (color_cfg, has_tmpl) = {
                let c = lock_or_recover(&e.config);
                let t = lock_or_recover(&e.color_template);
                (c.color.clone(), t.is_some())
            };
            let is_ocr = color_cfg.trigger_kind == 1;
            if is_ocr {
                if color_cfg.ocr_text.trim().is_empty() {
                    if let Some(u) = uw.upgrade() {
                        show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("trigger_toast_capture_first"));
                    }
                    return;
                }
            } else if !has_tmpl {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("trigger_toast_capture_first"));
                }
                return;
            }
            if color_cfg.search_scope == 1 && !color_cfg.area_picked {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), Note::Warning, i18n::t("trigger_toast_pick_area_first"));
                }
                return;
            }
            if color_cfg.action == 1 {
                let valid = match color_cfg.macro_target_kind {
                    0 => lock_or_recover(&e.macro_doc)
                        .steps
                        .iter()
                        .any(|s| s.enabled),
                    1 | 2 => {
                        let empty = crate::data::types::MacroDoc::default();
                        Engine::resolve_color_macro(&color_cfg, &empty)
                            .map(|d| d.steps.iter().any(|s| s.enabled))
                            .unwrap_or(false)
                    }
                    _ => false,
                };
                if !valid {
                    if let Some(u) = uw.upgrade() {
                        let msg = if color_cfg.macro_target_kind == 0 {
                            i18n::t("trigger_toast_add_steps")
                        } else {
                            i18n::t("trigger_toast_macro_missing")
                        };
                        show_toast(&u, &mut st.borrow_mut(), Note::Warning, msg);
                    }
                    return;
                }
            }
            e.toggle_color_watch();
        });
    }
}
