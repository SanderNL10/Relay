//! Slint callbacks and lifecycle wiring for Relay v3's 6 permanent official plugins.

use crate::engine::lock_or_recover;
use crate::plugins::{
    build_plugin_items, clean_disk_cache, format_cache_size, plugin_status_text, visible_tab_ids,
    PLUGIN_FLOATING_BAR, PLUGIN_HUMANIZE, PLUGIN_MULTI_SPOT, PLUGIN_SCHEDULER,
    PLUGIN_SCREEN_TRIGGER, PLUGIN_THEMES, REGISTRY, TAB_MACRO, TAB_MOUSE, TAB_PLUGINS,
    TAB_SCHEDULER, TAB_SETTINGS, TAB_THEMES, TAB_TRIGGER,
};
use crate::*;

pub(crate) fn refresh_nav_tabs(ui: &MainWindow, eng: &Engine) {
    let cfg = lock_or_recover(&eng.config);
    let ids = visible_tab_ids(&cfg.plugins);
    let update_badge = cfg.safety.update_notifications && ui.get_update_available();
    let plugins_count = cfg.plugins.enabled_count();

    let items: Vec<NavTabItem> = ids
        .iter()
        .map(|&id| match id {
            TAB_MOUSE => NavTabItem {
                id,
                label: i18n::t("nav_clicker").into(),
                badge: "".into(),
                badge_accent: false,
                icon_kind: 0,
            },
            TAB_MACRO => NavTabItem {
                id,
                label: i18n::t("nav_macro").into(),
                badge: "".into(),
                badge_accent: false,
                icon_kind: 1,
            },
            TAB_TRIGGER => NavTabItem {
                id,
                label: i18n::t("nav_trigger").into(),
                badge: "".into(),
                badge_accent: false,
                icon_kind: 3,
            },
            TAB_THEMES => NavTabItem {
                id,
                label: i18n::t("nav_themes").into(),
                badge: "".into(),
                badge_accent: false,
                icon_kind: 5,
            },
            TAB_SCHEDULER => NavTabItem {
                id,
                label: i18n::t("nav_scheduler").into(),
                badge: "".into(),
                badge_accent: false,
                icon_kind: 6,
            },
            TAB_PLUGINS => NavTabItem {
                id,
                label: i18n::t("nav_plugins").into(),
                badge: if plugins_count > 0 {
                    plugins_count.to_string().into()
                } else {
                    "".into()
                },
                badge_accent: false,
                icon_kind: 4,
            },
            _ => NavTabItem {
                id: TAB_SETTINGS,
                label: i18n::t("nav_settings").into(),
                badge: if update_badge { "+1".into() } else { "".into() },
                badge_accent: update_badge,
                icon_kind: 2,
            },
        })
        .collect();

    let cur_tab = ui.get_active_tab();
    let new_idx = ids.iter().position(|&id| id == cur_tab).unwrap_or(0);
    if !ids.contains(&cur_tab) {
        ui.set_active_tab(TAB_MOUSE);
    }
    ui.set_active_nav_index(new_idx as i32);
    ui.set_nav_tabs(ModelRc::new(VecModel::from(items)));
}

pub(crate) fn refresh_plugin_flags_and_nav(ui: &MainWindow, eng: &Engine) {
    let cfg = lock_or_recover(&eng.config).plugins.clone();
    let count = cfg.enabled_count();

    ui.set_plugins_enabled_count(count as i32);
    ui.set_plugins_status_text(SharedString::from(plugin_status_text(count)));
    let floating_on = cfg.is_enabled(PLUGIN_FLOATING_BAR);
    ui.set_plugin_floating_bar_on(floating_on);
    crate::tray::set_floating_bar_enabled(floating_on);
    ui.set_plugin_multi_spot_on(cfg.is_enabled(plugins::PLUGIN_MULTI_SPOT));
    ui.set_plugin_humanize_on(cfg.is_enabled(plugins::PLUGIN_HUMANIZE));
    ui.set_plugin_screen_trigger_on(cfg.is_enabled(PLUGIN_SCREEN_TRIGGER));
    ui.set_plugin_themes_on(cfg.is_enabled(PLUGIN_THEMES));
    ui.set_plugin_scheduler_on(cfg.is_enabled(PLUGIN_SCHEDULER));
    refresh_nav_tabs(ui, eng);
}

pub(crate) fn refresh_plugins_ui(ui: &MainWindow, eng: &Engine) {
    let installed = plugin_cloud::list_installed_plugins();
    refresh_plugins_ui_with_state(ui, eng, &installed, None);
}

pub(crate) fn refresh_plugins_ui_with_state(
    ui: &MainWindow,
    eng: &Engine,
    installed_list: &[plugin_cloud::InstalledPluginMeta],
    downloading_id: Option<&str>,
) {
    let cfg = lock_or_recover(&eng.config).plugins.clone();
    let query = ui.get_plugin_search_text().to_string();
    let filter = ui.get_plugin_filter();
    let items: Vec<PluginItem> = build_plugin_items(&cfg, &query)
        .into_iter()
        .map(|mut it| {
            let is_installed = installed_list.iter().any(|m| m.id == it.id.as_str())
                && plugin_cloud::plugin_dll_path(it.id.as_str())
                    .map(|p| p.is_file())
                    .unwrap_or(false);
            it.installed = is_installed;
            it.downloading = downloading_id == Some(it.id.as_str());
            if !is_installed {
                it.enabled = false;
            }
            it
        })
        .filter(|it| match filter {
            1 => it.enabled,
            2 => !it.enabled,
            _ => true,
        })
        .collect();
    ui.set_plugins(ModelRc::new(VecModel::from(items)));
    refresh_plugin_flags_and_nav(ui, eng);
}

fn save_config_snapshot(cfg: crate::types::AppConfig) {
    // Direct atomic write avoids out-of-order detached threads overwriting newer toggles.
    storage::save_config(&cfg);
}

pub(crate) fn apply_plugin_toggle_side_effects(
    id: &str,
    enabled: bool,
    ui: &MainWindow,
    eng: &Arc<Engine>,
    state: &Rc<RefCell<UiState>>,
) {
    match id {
        PLUGIN_SCREEN_TRIGGER => {
            if enabled {
                let mut t = lock_or_recover(&eng.color_template);
                if t.is_none() {
                    *t = crate::color_scan::load_template().map(Arc::new);
                }
            } else {
                eng.stop_all();
                *lock_or_recover(&eng.color_template) = None;
                *state.borrow().preview_tmpl.borrow_mut() = None;
                ui.set_color_image_preview(slint::Image::default());
                ui.set_is_watching(false);
            }
        }
        PLUGIN_FLOATING_BAR => {
            let show = enabled && lock_or_recover(&eng.config).safety.hud_enabled;
            ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), show);
        }
        PLUGIN_HUMANIZE => {
            if !enabled {
                let mut changed = false;
                let snap = {
                    let mut c = lock_or_recover(&eng.config);
                    if c.clicker.humanize {
                        c.clicker.humanize = false;
                        changed = true;
                    }
                    c.clone()
                };
                if changed {
                    save_config_snapshot(snap);
                }
                lock_or_recover(&eng.macro_doc).playback.humanize = false;
                ui.set_click_humanize(false);
            }
            sync_all(ui, eng, &state.borrow(), false);
        }
        PLUGIN_MULTI_SPOT => {
            if !enabled {
                let mut changed = false;
                let snap = {
                    let mut c = lock_or_recover(&eng.config);
                    if c.clicker.target_mode == 2 {
                        c.clicker.target_mode = 0;
                        changed = true;
                    }
                    c.clone()
                };
                if changed {
                    save_config_snapshot(snap);
                    ui.set_click_target_mode(0);
                }
                let (pick_cleanup, gear) = {
                    let mut s = state.borrow_mut();
                    let pick_cleanup = if s.pick_mode == PickMode::MultiClick {
                        Some(take_pick_cleanup(&mut s))
                    } else {
                        None
                    };
                    let gear = s.spot_gear.take();
                    (pick_cleanup, gear)
                };
                if let Some(sg) = gear {
                    let _ = sg.hide();
                }
                if let Some(pc) = pick_cleanup {
                    pc.finish(ui, state);
                }
            }
            sync_all(ui, eng, &state.borrow(), false);
        }
        PLUGIN_THEMES => {
            let cfg_snap = lock_or_recover(&eng.config).clone();
            if enabled {
                callbacks_v3::ensure_theme_thumbs_loaded_async(ui, false);
                callbacks_v3::refresh_themes_ui(ui, &cfg_snap.theme);
            } else if !ui.get_welcome_open() {
                callbacks_v3::clear_theme_thumbs(ui);
            }
            callbacks_v3::apply_active_background(ui, &mut state.borrow_mut(), &cfg_snap);
        }
        PLUGIN_SCHEDULER => {
            let mut s = state.borrow_mut();
            if enabled {
                let sc = lock_or_recover(&eng.config).scheduler.clone();
                let e = eng.clone();
                s.scheduler = Some(scheduler::SchedulerHandle::start(&sc, move |act| match act {
                    scheduler::ScheduleAction::StartMouse(name) => {
                        if !name.is_empty() {
                            if let Some(slot) = storage::load_mouse_slot(&name) {
                                let mut c = lock_or_recover(&e.config);
                                c.clicker = slot.config;
                                c.hotkeys.clicker_toggle = slot.hotkey;
                            }
                        }
                        if e.state.load(Ordering::SeqCst) == STATE_IDLE {
                            e.toggle_clicker();
                        }
                        e.dirty_ui.store(true, Ordering::Relaxed);
                    }
                    scheduler::ScheduleAction::StopAll => e.stop_all(),
                    scheduler::ScheduleAction::StartMacro(name) => {
                        if !name.is_empty() {
                            if let Some(doc) = storage::load_named_macro(&name) {
                                *lock_or_recover(&e.macro_doc) = doc;
                            }
                        }
                        if e.state.load(Ordering::SeqCst) == STATE_IDLE {
                            e.toggle_macro_play();
                        }
                        e.dirty_ui.store(true, Ordering::Relaxed);
                    }
                    scheduler::ScheduleAction::StartTrigger => {
                        if lock_or_recover(&e.config)
                            .plugins
                            .is_enabled(PLUGIN_SCREEN_TRIGGER)
                            && e.state.load(Ordering::SeqCst) == STATE_IDLE
                        {
                            e.toggle_color_watch();
                        }
                    }
                    scheduler::ScheduleAction::OneShotFired(id) => {
                        let snap = {
                            let mut c = lock_or_recover(&e.config);
                            let mut changed = false;
                            for item in &mut c.scheduler.items {
                                if item.id == id && item.enabled {
                                    item.enabled = false;
                                    changed = true;
                                }
                            }
                            changed.then(|| c.clone())
                        };
                        if let Some(cfg) = snap {
                            save_config_snapshot(cfg);
                            e.dirty_ui.store(true, Ordering::Relaxed);
                        }
                    }
                }));
            } else if let Some(mut h) = s.scheduler.take() {
                h.stop();
            }
        }
        _ => {}
    }
    if !enabled {
        win32_input::trim_working_set();
    }
}

pub(crate) fn wire_plugins(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        ui.on_search_plugins(move |query| {
            if let Some(u) = uw.upgrade() {
                u.set_plugin_search_text(query);
                refresh_plugins_ui(&u, &e);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        ui.on_set_plugin_filter(move |f| {
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_plugin_filter(f);
                refresh_plugins_ui(&u, &e);
            }
        });
    }

    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_plugin(move |id| {
            let Some(meta) = REGISTRY.iter().find(|m| m.id == id.as_str()) else {
                return;
            };
            sfx::play(sfx::Sound::Tap);
            let Some(u) = uw.upgrade() else { return };
            let (next, snapshot) = {
                let mut cfg = lock_or_recover(&e.config);
                let next = !cfg.plugins.is_enabled(meta.id);
                if next {
                    let dll_ok = plugin_cloud::plugin_dll_path(meta.id)
                        .map(|p| p.is_file())
                        .unwrap_or(false);
                    if !dll_ok {
                        drop(cfg);
                        show_toast(&u, &mut st.borrow_mut(), "Install this plugin first.");
                        return;
                    }
                }
                cfg.plugins.set_enabled(meta.id, next);
                (next, cfg.clone())
            };
            {
                let mut s = st.borrow_mut();
                if next {
                    if let Ok(dll) = plugin_cloud::plugin_dll_path(meta.id) {
                        let _ = s.plugin_host.load_and_enable(meta.id, &dll);
                    }
                } else {
                    s.plugin_host.unload(meta.id);
                }
                if let Some(m) = s.cloud_installed.iter_mut().find(|m| m.id == meta.id) {
                    m.enabled = next;
                    let _ = plugin_cloud::save_installed_meta(m);
                }
            }
            save_config_snapshot(snapshot);
            apply_plugin_toggle_side_effects(meta.id, next, &u, &e, &st);
            let s = st.borrow();
            refresh_plugins_ui_with_state(
                &u,
                &e,
                &s.cloud_installed,
                s.cloud_downloading_id.as_deref(),
            );
        });
    }

    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_plugin_setting_action(move |plugin_id, key| {
            if key.as_str() == "clean_cache" {
                if let Some(u) = uw.upgrade() {
                    match clean_disk_cache(plugin_id.as_str()) {
                        Ok(bytes) => {
                            show_toast(
                                &u,
                                &mut st.borrow_mut(),
                                i18n::tf("plugins_cache_freed", &[&format_cache_size(bytes)]),
                            );
                        }
                        Err(err) => show_toast(&u, &mut st.borrow_mut(), err),
                    }
                    refresh_plugins_ui(&u, &e);
                }
            }
        });
    }

    // ─── Cloud DLL Plugins ───
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_refresh_cloud_plugins(move || {
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                start_cloud_catalog_fetch(&u, &mut st.borrow_mut());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_install_cloud_plugin(move |id| {
            let id_s = id.to_string();
            let (cached_entry, tx) = {
                let mut s = st.borrow_mut();
                if s.cloud_downloading_id.is_some() {
                    return;
                }
                let entry = s.cloud_catalog.iter().find(|p| p.id == id_s).cloned();
                s.cloud_downloading_id = Some(id_s.clone());
                (entry, s.cloud_tx.clone())
            };
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                let s = st.borrow();
                refresh_plugins_ui_with_state(
                    &u,
                    &e,
                    &s.cloud_installed,
                    s.cloud_downloading_id.as_deref(),
                );
            }
            std::thread::spawn(move || {
                let res = match cached_entry {
                    Some(entry) => plugin_cloud::download_and_install_plugin(&entry, |_g, _t| {}),
                    None => plugin_cloud::fetch_catalog().and_then(|cat| {
                        let entry = cat
                            .plugins
                            .into_iter()
                            .find(|p| p.id == id_s)
                            .ok_or_else(|| format!("Plugin '{id_s}' not found in catalog"))?;
                        plugin_cloud::download_and_install_plugin(&entry, |_g, _t| {})
                    }),
                };
                let _ = tx.send(CloudPluginEvent::InstallDone {
                    id: id_s,
                    result: res,
                });
            });
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_toggle_cloud_plugin(move |id| {
            let id_s = id.to_string();
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            let Some(idx) = s.cloud_installed.iter().position(|m| m.id == id_s) else {
                return;
            };
            let next_enabled = !s.cloud_installed[idx].enabled;
            let mut meta = s.cloud_installed[idx].clone();
            let toast_msg = if next_enabled {
                let load_res = plugin_cloud::plugin_dll_path(&id_s).and_then(|dll| {
                    s.plugin_host.seed_settings(&id_s, &meta.settings);
                    s.plugin_host.load_and_enable(&id_s, &dll)
                });
                match load_res {
                    Ok(_) => {
                        meta.enabled = true;
                        let _ = plugin_cloud::save_installed_meta(&meta);
                        s.cloud_installed[idx] = meta;
                        format!("Enabled {}", id_s)
                    }
                    Err(err) => {
                        meta.enabled = false;
                        let _ = plugin_cloud::save_installed_meta(&meta);
                        s.cloud_installed[idx] = meta;
                        format!("Failed to load {id_s}: {err}")
                    }
                }
            } else {
                s.plugin_host.unload(&id_s);
                meta.enabled = false;
                let _ = plugin_cloud::save_installed_meta(&meta);
                s.cloud_installed[idx] = meta;
                win32_input::trim_working_set();
                format!("Disabled {}", id_s)
            };
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, toast_msg);
                refresh_cloud_plugins_ui(&u, &s);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_uninstall_cloud_plugin(move |id| {
            remove_plugin_impl(&id, false, &uw, &e, &st);
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_remove_plugin_confirm(move |id, delete_data| {
            remove_plugin_impl(&id, delete_data, &uw, &e, &st);
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_cloud_plugin_setting_changed(move |id, key, val| {
            let id_s = id.to_string();
            let k_s = key.to_string();
            let v_s = val.to_string();
            let mut s = st.borrow_mut();
            if let Some(meta) = s.cloud_installed.iter_mut().find(|m| m.id == id_s) {
                meta.settings.insert(k_s.clone(), v_s.clone());
                let _ = plugin_cloud::save_installed_meta(meta);
            }
            let msg = if s.plugin_host.is_loaded(&id_s) {
                match s.plugin_host.set_setting(&id_s, &k_s, &v_s) {
                    Ok(()) => format!("Updated {k_s}"),
                    Err(e) => format!("Setting error: {e}"),
                }
            } else {
                format!("Saved {k_s}")
            };
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, msg);
                refresh_cloud_plugins_ui(&u, &s);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_cloud_plugin_action(move |id, key| {
            let id_s = id.to_string();
            let k_s = key.to_string();
            sfx::play(sfx::Sound::Tap);
            let mut s = st.borrow_mut();
            let msg = match s.plugin_host.trigger_action(&id_s, &k_s) {
                Ok(()) => format!("Ran {k_s}"),
                Err(e) => format!("Action failed: {e}"),
            };
            if let Some(u) = uw.upgrade() {
                show_toast(&u, &mut s, msg);
            }
        });
    }
}

fn clear_plugin_saved_data(id: &str, eng: &Arc<Engine>, ui: &MainWindow) {
    let _ = clean_disk_cache(id);
    let snap = {
        let mut c = lock_or_recover(&eng.config);
        match id {
            PLUGIN_SCREEN_TRIGGER => {
                c.color = types::ColorConfig::default();
                let _ = std::fs::remove_file(storage::data_dir().join("color_template.bin"));
                *lock_or_recover(&eng.color_template) = None;
            }
            PLUGIN_FLOATING_BAR => {
                c.hud = types::HudConfig::default();
            }
            PLUGIN_MULTI_SPOT => {
                c.clicker.multi_points.clear();
                c.clicker.multi_spots.clear();
                if c.clicker.target_mode == 2 {
                    c.clicker.target_mode = 0;
                }
            }
            PLUGIN_HUMANIZE => {
                c.clicker.humanize = false;
                lock_or_recover(&eng.macro_doc).playback.humanize = false;
            }
            PLUGIN_THEMES => {
                c.theme = types::ThemeConfig::default();
            }
            PLUGIN_SCHEDULER => {
                c.scheduler = types::SchedulerConfig::default();
            }
            _ => {}
        }
        c.clone()
    };
    save_config_snapshot(snap.clone());
    if id == PLUGIN_SCHEDULER {
        callbacks_v3::refresh_scheduler_ui(ui, &snap.scheduler);
    } else if id == PLUGIN_THEMES {
        callbacks_v3::refresh_themes_ui(ui, &snap.theme);
    }
}

fn remove_plugin_impl(
    id: &str,
    delete_data: bool,
    uw: &slint::Weak<MainWindow>,
    eng: &Arc<Engine>,
    st: &Rc<RefCell<UiState>>,
) {
    let id_s = id.to_string();
    sfx::play(sfx::Sound::Tap);
    let snapshot = {
        let mut cfg = lock_or_recover(&eng.config);
        cfg.plugins.set_enabled(&id_s, false);
        cfg.clone()
    };
    save_config_snapshot(snapshot);
    if let Some(u) = uw.upgrade() {
        apply_plugin_toggle_side_effects(&id_s, false, &u, eng, st);
        if delete_data {
            clear_plugin_saved_data(&id_s, eng, &u);
            sync_all(&u, eng, &st.borrow(), false);
        }
    }
    let mut s = st.borrow_mut();
    // Always unload DLL first so Windows releases the file lock before deleting.
    s.plugin_host.unload(&id_s);
    let toast_msg = match plugin_cloud::remove_installed_files(&id_s) {
        Ok(()) => {
            s.cloud_installed.retain(|m| m.id != id_s);
            win32_input::trim_working_set();
            if delete_data {
                format!("Removed {id_s} and deleted data")
            } else {
                format!("Removed {id_s} (kept data)")
            }
        }
        Err(err) => format!("Remove failed: {err}"),
    };
    if let Some(u) = uw.upgrade() {
        show_toast(&u, &mut s, toast_msg);
        refresh_plugins_ui_with_state(
            &u,
            eng,
            &s.cloud_installed,
            s.cloud_downloading_id.as_deref(),
        );
        refresh_cloud_plugins_ui(&u, &s);
    }
}

pub(crate) enum CloudPluginEvent {
    CatalogLoaded(Result<plugin_cloud::CloudCatalog, String>),
    InstallDone {
        id: String,
        result: Result<plugin_cloud::InstalledPluginMeta, String>,
    },
}

pub(crate) fn start_cloud_catalog_fetch(ui: &MainWindow, s: &mut UiState) {
    if s.cloud_loading {
        return;
    }
    s.cloud_loading = true;
    s.cloud_status = "Checking...".to_string();
    let tx = s.cloud_tx.clone();
    refresh_cloud_plugins_ui(ui, s);
    std::thread::spawn(move || {
        let res = plugin_cloud::fetch_catalog();
        let _ = tx.send(CloudPluginEvent::CatalogLoaded(res));
    });
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes == 0 {
        String::new()
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub(crate) fn refresh_cloud_plugins_ui(ui: &MainWindow, s: &UiState) {
    let arch = plugin_cloud::current_arch_key();
    let loaded_manifests = s.plugin_host.list_manifests();
    let mut items: Vec<CloudPluginItem> = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    for entry in &s.cloud_catalog {
        seen_ids.insert(entry.id.clone());
        let inst = s.cloud_installed.iter().find(|m| m.id == entry.id);
        let asset_size = entry
            .assets
            .get(arch)
            .map(|a| a.size_bytes)
            .unwrap_or(0);
        let has_update = inst
            .map(|m| updater::is_newer(&entry.version, &m.version))
            .unwrap_or(false);
        let downloading = s.cloud_downloading_id.as_deref() == Some(entry.id.as_str());
        let settings = build_cloud_settings(&entry.id, inst, &loaded_manifests);

        items.push(CloudPluginItem {
            id: entry.id.as_str().into(),
            name: entry.name.as_str().into(),
            version: entry.version.as_str().into(),
            installed_version: inst.map(|m| m.version.as_str()).unwrap_or("").into(),
            desc: entry.description.as_str().into(),
            author: entry.author.as_str().into(),
            size_label: format_bytes_short(asset_size).into(),
            installed: inst.is_some(),
            enabled: inst.map(|m| m.enabled).unwrap_or(false),
            downloading,
            has_update,
            offline_only: false,
            settings: ModelRc::new(VecModel::from(settings)),
        });
    }

    // Show already-installed DLL plugins even when offline / catalog unreachable.
    for inst in &s.cloud_installed {
        if seen_ids.contains(&inst.id) {
            continue;
        }
        let settings = build_cloud_settings(&inst.id, Some(inst), &loaded_manifests);
        items.push(CloudPluginItem {
            id: inst.id.as_str().into(),
            name: inst.name.as_str().into(),
            version: inst.version.as_str().into(),
            installed_version: inst.version.as_str().into(),
            desc: inst.description.as_str().into(),
            author: inst.author.as_str().into(),
            size_label: format_bytes_short(inst.size_bytes).into(),
            installed: true,
            enabled: inst.enabled,
            downloading: false,
            has_update: false,
            offline_only: true,
            settings: ModelRc::new(VecModel::from(settings)),
        });
    }

    ui.set_cloud_plugins(ModelRc::new(VecModel::from(items)));
    ui.set_cloud_status_text(s.cloud_status.as_str().into());
    ui.set_cloud_loading(s.cloud_loading);
    ui.set_cloud_offline(s.cloud_offline);
}

fn build_cloud_settings(
    id: &str,
    inst: Option<&plugin_cloud::InstalledPluginMeta>,
    manifests: &[plugin_abi::PluginManifest],
) -> Vec<PluginSettingItem> {
    let Some(manifest) = manifests.iter().find(|m| m.id == id) else {
        return Vec::new();
    };
    manifest
        .settings
        .iter()
        .map(|st| {
            let value = inst
                .and_then(|m| m.settings.get(&st.key))
                .cloned()
                .unwrap_or_else(|| st.default.clone());
            PluginSettingItem {
                key: st.key.as_str().into(),
                label: st.label.as_str().into(),
                kind: st.kind,
                value: value.into(),
                placeholder: st.placeholder.as_str().into(),
                action_label: st.action_label.as_str().into(),
            }
        })
        .collect()
}
