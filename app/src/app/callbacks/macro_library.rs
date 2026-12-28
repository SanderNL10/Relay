//! Saved macros: save, load, delete, import and export.

use crate::app::*;

/// (name, step count, legacy per-macro play key; saved macros now use the global Play key)
pub(crate) fn load_saved_macro_summaries() -> Vec<(String, usize, Option<String>)> {
    storage::list_named_macros()
        .into_iter()
        .map(|n| {
            let m = storage::load_named_macro(&n);
            let count = m.as_ref().map(|m| m.steps.len()).unwrap_or(0);
            (n, count, None)
        })
        .collect()
}

pub(crate) fn wire_macro_library(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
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
                    sounds::play(sounds::Sound::Success);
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
            sounds::play(sounds::Sound::Success);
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
                    sounds::play(sounds::Sound::Success);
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
            sounds::play(sounds::Sound::Tap);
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
            sounds::play(sounds::Sound::Tap);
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
            sounds::play(sounds::Sound::Tap);
            let doc = e.macro_doc.lock().unwrap().clone();
            if doc.steps.is_empty() {
                if let Some(u) = uw.upgrade() {
                    show_toast(&u, &mut st.borrow_mut(), i18n::t("macro_toast_add_before_export"));
                }
                return;
            }
            let def_name = storage::sanitize_name(&doc.name);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = shell::save_macro_dialog(&def_name);
            e.suppress_hotkeys
                .store(st.borrow().is_capturing_any_key(), Ordering::Relaxed);
            if let Some(p) = path {
                let res = storage::export_macro_to_path(&p, &doc);
                if let Some(u) = uw.upgrade() {
                    let mut s = st.borrow_mut();
                    match res {
                        Ok(()) => {
                            sounds::play(sounds::Sound::Success);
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
            sounds::play(sounds::Sound::Tap);
            let Some((name, ..)) = st.borrow().saved_macros.get(idx as usize).cloned() else {
                return;
            };
            let Some(doc) = storage::load_named_macro(&name) else {
                return;
            };
            let def_name = storage::sanitize_name(&name);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = shell::save_macro_dialog(&def_name);
            e.suppress_hotkeys
                .store(st.borrow().is_capturing_any_key(), Ordering::Relaxed);
            if let Some(p) = path {
                let res = storage::export_macro_to_path(&p, &doc);
                if let Some(u) = uw.upgrade() {
                    let mut s = st.borrow_mut();
                    match res {
                        Ok(()) => {
                            sounds::play(sounds::Sound::Success);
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
            sounds::play(sounds::Sound::Tap);
            e.suppress_hotkeys.store(true, Ordering::Relaxed);
            let path = shell::open_macro_dialog();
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
                    sounds::play(sounds::Sound::Success);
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
}
