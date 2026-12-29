//! `.relay` backups (export, import with conflict choices), the data folder and resetting data.

use crate::app::callbacks::plugins::{
    cancel_all_installs, deactivate_plugin, refresh_plugins_ui, reload_installed_plugins, want_plugin,
};
use crate::app::callbacks::scheduler::refresh_scheduler_ui;
use crate::app::callbacks::themes::{apply_active_background, refresh_themes_ui};
use crate::app::callbacks::welcome::sync_welcome_hotkeys;
use crate::data::relay_file::{
    apply_relay_import, export_full_backup, inspect_relay_file, ConflictAction, RelayKind,
    VersionStatus,
};
use crate::app::*;

fn conflict_label(a: ConflictAction) -> i32 {
    match a {
        ConflictAction::Replace => 0,
        ConflictAction::KeepBoth => 1,
        ConflictAction::Skip => 2,
    }
}

fn cycle_conflict_action(a: ConflictAction) -> ConflictAction {
    match a {
        ConflictAction::Replace => ConflictAction::KeepBoth,
        ConflictAction::KeepBoth => ConflictAction::Skip,
        ConflictAction::Skip => ConflictAction::Replace,
    }
}

pub(crate) fn refresh_relay_import_ui(ui: &MainWindow, st: &UiState) {
    let mut has_warning = false;
    let items: Vec<RelayImportFileItem> = st
        .relay_previews
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let warning = match p.version_status {
                VersionStatus::TooOld { found_version } => {
                    has_warning = true;
                    i18n::tf("relay_old_format", &[&found_version.to_string()])
                }
                VersionStatus::Ok => String::new(),
            };
            let kind_label = match p.kind {
                RelayKind::MouseSlot => "Mouse Slot",
                RelayKind::MacroSlot => "Macro Slot",
                RelayKind::FullBackup => "Full Backup",
            };
            let conflict_action = st
                .relay_conflicts
                .get(i)
                .copied()
                .unwrap_or(ConflictAction::KeepBoth);
            RelayImportFileItem {
                file_name: p.file_name.as_str().into(),
                kind_label: kind_label.into(),
                summary: p.summary.as_str().into(),
                warning: warning.into(),
                has_conflict: !p.conflicts.is_empty(),
                conflict_action: conflict_label(conflict_action),
            }
        })
        .collect();
    ui.set_relay_import_has_warning(has_warning);
    ui.set_relay_import_items(ModelRc::new(VecModel::from(items)));
}

pub(crate) fn wire_backup(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Open Relay Folder
    ui.on_open_relay_folder(|| {
        sounds::play(sounds::Sound::Tap);
        shell::open_folder(&storage::data_dir());
    });

    // Selective Reset & Start Fresh
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_reset_relay_data(
            move |wipe_settings, wipe_macros, wipe_mouse, wipe_plugins, wipe_themes, wipe_windows_app| {
                let Some(u) = uw.upgrade() else { return };
                sounds::play(sounds::Sound::Tap);
                u.set_reset_modal_open(false);

                // 1. Stop all active workers, overlays, and hooks before deleting files.
                e.stop_all_and_wait(Duration::from_millis(800));
                end_pick(&u, &mut st.borrow_mut());
                // Their DLLs must be unloaded before the files can go; the ones that stay come back below.
                let unload = wipe_plugins || wipe_settings;
                if unload {
                    cancel_all_installs(&mut st.borrow_mut());
                    for meta in plugins::REGISTRY {
                        deactivate_plugin(meta.id, &u, &e, &st);
                    }
                }
                if wipe_windows_app {
                    let _ = shell::unregister_windows_app();
                }

                // 2. Delete selected files/folders under %APPDATA%\Relay.
                if let Err(err) = storage::wipe_selected_data(
                    wipe_settings,
                    wipe_macros,
                    wipe_mouse,
                    wipe_plugins,
                    wipe_themes,
                ) {
                    if unload {
                        reload_installed_plugins(&u, &e, &st);
                    }
                    show_toast(&u, &mut st.borrow_mut(), Note::Error, &format!("{err}"));
                    return;
                }

                // 3. Reset in-memory state to match what was deleted.
                if wipe_macros {
                    *lock_or_recover(&e.macro_doc) = types::MacroDoc::default();
                    let mut s = st.borrow_mut();
                    s.saved_macros.clear();
                    s.selected_step = None;
                    s.macro_baseline = None;
                    s.undo.borrow_mut().reset();
                }
                if wipe_mouse {
                    let mut s = st.borrow_mut();
                    s.copied_spot = None;
                    s.selected_spot = None;
                }

                if wipe_settings {
                    let detected = i18n::detect_system_language();
                    let mut fresh = types::AppConfig::default();
                    fresh.safety.language = detected.to_string();
                    fresh.safety.welcome_completed = false;
                    fresh.safety.last_seen_version = updater::CURRENT_VERSION.to_string();
                    if wipe_windows_app {
                        fresh.safety.windows_app_registered = false;
                    }
                    *lock_or_recover(&e.config) = fresh.clone();
                    {
                        let mut s = st.borrow_mut();
                        s.relay_previews.clear();
                        s.relay_conflicts.clear();
                        s.update_available = None;
                        s.update_status = None;
                    }
                    let lang_meta = i18n::set_language(&fresh.safety.language);
                    i18n::apply_to_main(&u);
                    u.set_active_tab(plugins::TAB_MOUSE);
                    u.set_whats_new_open(false);
                    u.set_relay_import_open(false);
                    u.set_lang_menu_open(false);
                    u.set_color_macro_menu_open(false);
                    u.set_welcome_step(0);
                    u.set_welcome_theme(0);
                    u.set_welcome_bg_preview(slint::Image::default());
                    u.set_welcome_anim_t(0.0);
                    u.set_welcome_lang(lang_meta.native_name.into());
                    u.set_welcome_lang_flag(i18n::flags::flag_image(lang_meta.code));
                    sync_welcome_hotkeys(&u, &fresh);
                    apply_active_background(&u, &mut st.borrow_mut(), &fresh);
                    reload_installed_plugins(&u, &e, &st);
                    sync_all(&u, &e, &st.borrow(), true);
                    u.set_welcome_open(true);
                } else {
                    let snap = {
                        let mut c = lock_or_recover(&e.config);
                        if wipe_plugins {
                            c.plugins.enabled_ids.clear();
                            c.theme = types::ThemeConfig::default();
                        }
                        if wipe_themes {
                            c.theme = types::ThemeConfig::default();
                        }
                        if wipe_windows_app {
                            c.safety.windows_app_registered = false;
                        }
                        storage::save_config(&c);
                        c.clone()
                    };
                    if wipe_plugins || wipe_themes {
                        apply_active_background(&u, &mut st.borrow_mut(), &snap);
                        refresh_themes_ui(&u, &snap.theme);
                    }
                    if unload {
                        reload_installed_plugins(&u, &e, &st);
                    } else {
                        refresh_plugins_ui(&u, &e, &st.borrow());
                    }
                    sync_all(&u, &e, &st.borrow(), true);
                    show_toast(&u, &mut st.borrow_mut(), Note::Done, i18n::t("reset_toast_done"));
                }
            },
        );
    }

    // Export full .relay backup
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_export_full_backup(move || {
            sounds::play(sounds::Sound::Tap);
            let Some(path) = shell::save_relay_dialog("relay-backup") else {
                return;
            };
            let cfg = lock_or_recover(&e.config).clone();
            if let Some(u) = uw.upgrade() {
                match export_full_backup(&path, &cfg) {
                    Ok(()) => {
                        sounds::play(sounds::Sound::Success);
                        show_toast(&u, &mut st.borrow_mut(), Note::Done, i18n::t("toast_backup_exported"));
                    }
                    Err(err) => show_toast(&u, &mut st.borrow_mut(), Note::Error, err),
                }
            }
        });
    }

    // Import .relay files (multi-select + preview/confirm modal)
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_import_relay_files(move || {
            sounds::play(sounds::Sound::Tap);
            let paths = shell::open_relay_files_dialog();
            if paths.is_empty() {
                return;
            }
            let Some(u) = uw.upgrade() else { return };
            let mut previews = Vec::new();
            let mut conflicts = Vec::new();
            let mut first_err: Option<String> = None;
            for p in paths {
                match inspect_relay_file(&p) {
                    Ok(prev) => {
                        // A backup without name clashes shows no choice; restore it whole.
                        conflicts.push(if prev.backup.is_some() && prev.conflicts.is_empty() {
                            ConflictAction::Replace
                        } else {
                            ConflictAction::KeepBoth
                        });
                        previews.push(prev);
                    }
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(format!("{}: {e}", p.display()));
                        }
                    }
                }
            }
            if previews.is_empty() {
                if let Some(err) = first_err {
                    show_toast(&u, &mut st.borrow_mut(), Note::Error, err);
                }
                return;
            }
            let mut s = st.borrow_mut();
            s.relay_previews = previews;
            s.relay_conflicts = conflicts;
            refresh_relay_import_ui(&u, &s);
            u.set_relay_import_open(true);
            if let Some(err) = first_err {
                show_toast(&u, &mut s, Note::Error, err);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_relay_cycle_conflict(move |idx| {
            let mut s = st.borrow_mut();
            let i = idx as usize;
            if let Some(act) = s.relay_conflicts.get_mut(i) {
                *act = cycle_conflict_action(*act);
            }
            if let Some(u) = uw.upgrade() {
                refresh_relay_import_ui(&u, &s);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_relay_confirm_import(move |allow_upgrade| {
            let Some(u) = uw.upgrade() else { return };
            let (previews, conflicts) = {
                let mut s = st.borrow_mut();
                (
                    std::mem::take(&mut s.relay_previews),
                    std::mem::take(&mut s.relay_conflicts),
                )
            };
            u.set_relay_import_open(false);
            let mut imported = 0usize;
            let mut last_err = None;
            for (i, prev) in previews.iter().enumerate() {
                let act = conflicts.get(i).copied().unwrap_or(ConflictAction::KeepBoth);
                match apply_relay_import(prev, act, allow_upgrade) {
                    Ok(n) => {
                        imported += n;
                        if let Some(ref b) = prev.backup {
                            if act == ConflictAction::Skip {
                                continue;
                            }
                            for pid in &b.config_plugins_enabled {
                                want_plugin(pid, &u, &e, &st);
                            }
                            // Keep both leaves the current theme and schedules alone.
                            if act != ConflictAction::Replace {
                                continue;
                            }
                            let (theme_snap, sched_snap) = {
                                let mut c = lock_or_recover(&e.config);
                                c.theme = b.theme.clone();
                                c.theme.bg_media_path.clear();
                                c.scheduler = b.scheduler.clone();
                                storage::save_config(&c);
                                (c.clone(), c.scheduler.clone())
                            };
                            let mut s = st.borrow_mut();
                            apply_active_background(&u, &mut s, &theme_snap);
                            if let Some(h) = s.scheduler.as_mut() {
                                h.update(&sched_snap);
                            }
                            drop(s);
                            refresh_themes_ui(&u, &theme_snap.theme);
                            refresh_scheduler_ui(&u, &sched_snap);
                        }
                    }
                    Err(err) => last_err = Some(format!("{}: {err}", prev.path.display())),
                }
            }
            let mut s = st.borrow_mut();
            s.refresh_saved_macros();
            if let Some(err) = last_err {
                show_toast(&u, &mut s, Note::Error, err);
            } else {
                sounds::play(sounds::Sound::Success);
                show_toast(&u, &mut s, Note::Done, i18n::tf("toast_imported_items", &[&imported.to_string()]));
            }
            sync_all(&u, &e, &s, true);
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_relay_cancel_import(move || {
            let mut s = st.borrow_mut();
            s.relay_previews.clear();
            s.relay_conflicts.clear();
            if let Some(u) = uw.upgrade() {
                u.set_relay_import_open(false);
            }
        });
    }
}
