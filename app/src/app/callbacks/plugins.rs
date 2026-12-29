//! Slint callbacks and lifecycle wiring for the official plugins.

use crate::plugins::{
    build_plugin_items, visible_tab_ids,
    PLUGIN_FLOATING_BAR, PLUGIN_HUMANIZE, PLUGIN_MULTI_SPOT, PLUGIN_SCHEDULER,
    PLUGIN_SCREEN_TRIGGER, PLUGIN_THEMES, REGISTRY, TAB_MACRO, TAB_MOUSE, TAB_PLUGINS,
    TAB_SCHEDULER, TAB_SETTINGS, TAB_THEMES, TAB_TRIGGER,
};
use crate::app::*;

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
    let floating_on = cfg.is_enabled(PLUGIN_FLOATING_BAR);
    ui.set_plugin_floating_bar_on(floating_on);
    crate::system::tray::set_floating_bar_enabled(floating_on);
    ui.set_plugin_multi_spot_on(cfg.is_enabled(plugins::PLUGIN_MULTI_SPOT));
    ui.set_plugin_humanize_on(cfg.is_enabled(plugins::PLUGIN_HUMANIZE));
    ui.set_plugin_screen_trigger_on(cfg.is_enabled(PLUGIN_SCREEN_TRIGGER));
    ui.set_plugin_themes_on(cfg.is_enabled(PLUGIN_THEMES));
    ui.set_plugin_scheduler_on(cfg.is_enabled(PLUGIN_SCHEDULER));
    refresh_nav_tabs(ui, eng);
}

/// Rebuilds the plugin list from what is installed, loaded and downloading right now.
pub(crate) fn refresh_plugins_ui(ui: &MainWindow, eng: &Engine, s: &UiState) {
    let query = ui.get_plugin_search_text().to_string();
    let filter = ui.get_plugin_filter();
    let busy = |id: &str| {
        (s.cloud_downloading_id.as_deref() == Some(id) && !s.cloud_cancelled)
            || s.cloud_queue.iter().any(|q| q == id)
    };
    let items: Vec<PluginItem> = build_plugin_items(&query)
        .into_iter()
        .map(|mut it| {
            let id = it.id.to_string();
            let installed = s.cloud_installed.iter().find(|m| m.id == id);
            let entry = s.cloud_catalog.iter().find(|p| p.id == id);
            it.installed = installed.is_some();
            it.enabled = s.plugin_host.is_loaded(&id);
            it.downloading = busy(&id);
            it.remove_title = i18n::tf("plugins_remove_title", &[&it.name]).into();
            it.has_update = installed.is_some_and(|m| {
                needs_replacing(m) || entry.is_some_and(|e| updater::is_newer(&e.version, &m.version))
            });
            let size = entry
                .and_then(|e| e.assets.get(catalog::current_arch_key()))
                .map(|a| a.size_bytes)
                .or(installed.map(|m| m.size_bytes));
            if let Some(version) = installed.map(|m| &m.version).or(entry.map(|e| &e.version)) {
                let size = plugins::format_size(size.unwrap_or(0));
                it.info_label = i18n::tf("plugins_version_info", &[version, &size]).into();
            }
            it
        })
        .filter(|it| match filter {
            1 => it.enabled,
            2 => !it.enabled,
            _ => true,
        })
        .collect();
    use slint::Model;
    // Replacing an unchanged list would rebuild the cards and drop keyboard focus.
    if !ui.get_plugins().iter().eq(items.iter().cloned()) {
        ui.set_plugins(ModelRc::new(VecModel::from(items)));
    }
    let installing: Vec<bool> = REGISTRY.iter().map(|m| busy(m.id)).collect();
    ui.set_plugins_installing(ModelRc::new(VecModel::from(installing)));
    ui.set_plugins_offline(s.cloud_offline);
    ui.set_plugins_checking(s.cloud_loading);
    refresh_plugin_flags_and_nav(ui, eng);
}

fn save_config_snapshot(cfg: crate::data::types::AppConfig) {
    // Direct atomic write avoids out-of-order detached threads overwriting newer toggles.
    storage::save_config(&cfg);
}

/// Starts everything that belongs to a plugin that was just loaded.
fn start_plugin_features(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    match id {
        PLUGIN_SCREEN_TRIGGER => {
            let mut t = lock_or_recover(&eng.color_template);
            if t.is_none() {
                *t = crate::plugins::screen_trigger::load_template().map(Arc::new);
            }
        }
        PLUGIN_FLOATING_BAR => {
            let show = lock_or_recover(&eng.config).safety.hud_enabled;
            ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), show);
        }
        PLUGIN_THEMES => {
            let cfg = lock_or_recover(&eng.config).clone();
            callbacks::themes::refresh_themes_ui(ui, &cfg.theme);
            callbacks::themes::apply_active_background(ui, &mut state.borrow_mut(), &cfg);
        }
        PLUGIN_SCHEDULER => {
            let sc = lock_or_recover(&eng.config).scheduler.clone();
            callbacks::scheduler::refresh_scheduler_ui(ui, &sc);
            let e = eng.clone();
            state.borrow_mut().scheduler =
                scheduler::SchedulerHandle::start(&sc, move |id, finished| scheduler::fire(&e, id, finished));
        }
        _ => {}
    }
}

/// Closes everything that uses a plugin, so its DLL can be unloaded. Saved settings stay.
fn stop_plugin_features(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    match id {
        PLUGIN_SCREEN_TRIGGER => {
            eng.stop_all_and_wait(Duration::from_millis(800));
            let mut s = state.borrow_mut();
            if matches!(s.pick_mode, PickMode::TriggerArea | PickMode::TriggerImage) {
                let cleanup = take_pick_cleanup(&mut s);
                drop(s);
                cleanup.finish(ui, state);
            } else {
                drop(s);
            }
            *lock_or_recover(&eng.color_template) = None;
            *state.borrow().preview_tmpl.borrow_mut() = None;
            ui.set_color_image_preview(slint::Image::default());
            ui.set_is_watching(false);
        }
        PLUGIN_FLOATING_BAR => {
            ensure_hud(ui.as_weak(), eng.clone(), &mut state.borrow_mut(), false);
        }
        PLUGIN_MULTI_SPOT => {
            let (cleanup, gear) = {
                let mut s = state.borrow_mut();
                let cleanup = (s.pick_mode == PickMode::MultiClick).then(|| take_pick_cleanup(&mut s));
                (cleanup, s.spot_gear.take())
            };
            if let Some(gear) = gear {
                let _ = gear.hide();
            }
            if let Some(cleanup) = cleanup {
                cleanup.finish(ui, state);
            }
        }
        PLUGIN_THEMES => {
            let mut s = state.borrow_mut();
            s.live_bg = None;
            callbacks::themes::clear_theme_thumbs(ui);
        }
        // Dropping the handle waits for the plugin's timer thread to end.
        PLUGIN_SCHEDULER => state.borrow_mut().scheduler = None,
        _ => {}
    }
}

fn plugin_name(id: &str) -> &str {
    REGISTRY.iter().find(|m| m.id == id).map_or(id, |m| i18n::t(m.name_key))
}

/// Made for an older Relay, or for another processor type (x64 and ARM64 share one data folder).
fn needs_replacing(meta: &catalog::InstalledPluginMeta) -> bool {
    meta.abi_version != abi::RELAY_PLUGIN_ABI_VERSION || meta.arch != catalog::current_arch_key()
}

fn sync_plugin_state(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    let snap = {
        let mut c = lock_or_recover(&eng.config);
        c.plugins.set_enabled(id, state.borrow().plugin_host.is_loaded(id));
        c.clone()
    };
    save_config_snapshot(snap.clone());
    if id == PLUGIN_THEMES {
        callbacks::themes::apply_active_background(ui, &mut state.borrow_mut(), &snap);
    }
    refresh_plugins_ui(ui, eng, &state.borrow());
    sync_all(ui, eng, &state.borrow(), false);
}

/// Loads an installed plugin and turns its features on.
pub(crate) fn activate_plugin(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) -> bool {
    let loaded = catalog::plugin_dll_path(id).and_then(|dll| {
        let mut s = state.borrow_mut();
        let settings = s.cloud_installed.iter().find(|m| m.id == id).map(|m| m.settings.clone());
        s.plugin_host.seed_settings(id, &settings.unwrap_or_default());
        s.plugin_host.load_and_enable(id, &dll)
    });
    if let Err(err) = &loaded {
        eprintln!("[relay-plugins] {id}: {err}");
        show_toast(ui, &mut state.borrow_mut(), Note::Error, i18n::tf("plugins_load_failed", &[plugin_name(id)]));
    }
    if let Some(m) = state.borrow_mut().cloud_installed.iter_mut().find(|m| m.id == id) {
        if loaded.is_ok() && !m.enabled {
            m.enabled = true;
            let _ = catalog::save_installed_meta(m);
        }
    }
    sync_plugin_state(id, ui, eng, state);
    if loaded.is_ok() {
        start_plugin_features(id, ui, eng, state);
        // A theme picked on the welcome screen can only be shown once its plugin has arrived.
        if id == PLUGIN_THEMES && ui.get_welcome_open() {
            ui.invoke_welcome_select_theme(ui.get_welcome_theme());
        }
        sync_all(ui, eng, &state.borrow(), false);
    }
    loaded.is_ok()
}

/// Turns a plugin's features off and unloads its DLL, so Windows releases the file.
pub(crate) fn deactivate_plugin(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    if !state.borrow().plugin_host.is_loaded(id) {
        return;
    }
    stop_plugin_features(id, ui, eng, state);
    state.borrow_mut().plugin_host.unload(id);
    sync_plugin_state(id, ui, eng, state);
    input::trim_working_set();
}

/// Reads the plugins folder again and loads every plugin that should be on.
pub(crate) fn reload_installed_plugins(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    let installed = catalog::list_installed_plugins();
    state.borrow_mut().cloud_installed = installed.clone();
    for meta in installed.iter().filter(|m| m.enabled && !needs_replacing(m)) {
        activate_plugin(&meta.id, ui, eng, state);
    }
    refresh_plugins_ui(ui, eng, &state.borrow());
}

/// Makes sure a plugin is on, downloading it first when needed.
pub(crate) fn want_plugin(id: &str, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    if state.borrow().plugin_host.is_loaded(id) || !REGISTRY.iter().any(|m| m.id == id) {
        return;
    }
    let ready = state.borrow().cloud_installed.iter().any(|m| m.id == id && !needs_replacing(m))
        && catalog::plugin_dll_path(id).is_ok_and(|p| p.is_file());
    if ready {
        activate_plugin(id, ui, eng, state);
    } else {
        request_install(id, ui, eng, state);
    }
}

/// Queues a download; plugins are fetched one at a time.
pub(crate) fn request_install(id: &str, ui: &MainWindow, eng: &Engine, state: &Rc<RefCell<UiState>>) {
    let mut s = state.borrow_mut();
    if s.cloud_downloading_id.as_deref() == Some(id) {
        s.cloud_cancelled = false;
    } else if !s.cloud_queue.iter().any(|q| q == id) {
        s.cloud_queue.push_back(id.to_string());
    }
    start_next_download(&mut s);
    refresh_plugins_ui(ui, eng, &s);
}

/// Returns whether there was a download to cancel.
fn cancel_install(id: &str, s: &mut UiState) -> bool {
    if s.cloud_downloading_id.as_deref() == Some(id) && !s.cloud_cancelled {
        s.cloud_cancelled = true;
        return true;
    }
    let before = s.cloud_queue.len();
    s.cloud_queue.retain(|q| q != id);
    s.cloud_queue.len() != before
}

pub(crate) fn cancel_all_installs(s: &mut UiState) {
    s.cloud_queue.clear();
    s.cloud_cancelled = s.cloud_downloading_id.is_some();
}

fn start_next_download(s: &mut UiState) {
    if s.cloud_downloading_id.is_some() {
        return;
    }
    let Some(id) = s.cloud_queue.pop_front() else { return };
    s.cloud_downloading_id = Some(id.clone());
    s.cloud_cancelled = false;
    let cached = s.cloud_catalog.iter().find(|p| p.id == id).cloned();
    let tx = s.cloud_tx.clone();
    std::thread::spawn(move || {
        let entry = cached.map_or_else(
            || {
                let found = catalog::fetch_catalog()?.plugins.into_iter().find(|p| p.id == id);
                found.ok_or_else(|| "not in the plugin catalog".to_string())
            },
            Ok,
        );
        let result = entry.and_then(|e| catalog::download_plugin(&e));
        let _ = tx.send(CloudPluginEvent::DownloadDone { id, result });
    });
}

/// Handles a finished catalog check or download. Runs on the UI thread.
pub(crate) fn on_cloud_event(ev: CloudPluginEvent, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    match ev {
        CloudPluginEvent::CatalogLoaded(result) => {
            let outdated: Vec<String> = {
                let mut s = state.borrow_mut();
                s.cloud_loading = false;
                s.cloud_offline = result.is_err();
                if let Ok(catalog) = result {
                    s.cloud_catalog = catalog.plugins;
                }
                s.cloud_installed.iter().filter(|m| needs_replacing(m)).map(|m| m.id.clone()).collect()
            };
            if !outdated.is_empty() {
                let offline = state.borrow().cloud_offline;
                let key = if offline { "plugins_update_offline" } else { "plugins_updating" };
                show_toast(ui, &mut state.borrow_mut(), if offline { Note::Warning } else { Note::Info }, i18n::t(key));
                if !offline {
                    for id in &outdated {
                        request_install(id, ui, eng, state);
                    }
                }
            }
        }
        CloudPluginEvent::DownloadDone { id, result } => {
            let cancelled = {
                let mut s = state.borrow_mut();
                s.cloud_downloading_id = None;
                std::mem::take(&mut s.cloud_cancelled)
            };
            if cancelled {
                catalog::discard_staged_plugin(&id);
            } else if let Err(err) = result.and_then(|meta| finish_install(meta, ui, eng, state)) {
                eprintln!("[relay-plugins] {id}: {err}");
                let msg = i18n::tf("plugins_install_failed", &[plugin_name(&id)]);
                show_toast(ui, &mut state.borrow_mut(), Note::Error, msg);
            }
            start_next_download(&mut state.borrow_mut());
        }
    }
    refresh_plugins_ui(ui, eng, &state.borrow());
}

/// Swaps a downloaded plugin in for the old version, if any, and turns it on.
fn finish_install(
    meta: catalog::InstalledPluginMeta,
    ui: &MainWindow,
    eng: &Arc<Engine>,
    state: &Rc<RefCell<UiState>>,
) -> Result<(), String> {
    let id = meta.id.clone();
    let previous = state.borrow().cloud_installed.iter().find(|m| m.id == id).cloned();
    let was_loaded = state.borrow().plugin_host.is_loaded(&id);
    deactivate_plugin(&id, ui, eng, state);
    let installed = match catalog::install_staged_plugin(meta, previous.as_ref()) {
        Ok(installed) => installed,
        Err(err) => {
            if was_loaded {
                activate_plugin(&id, ui, eng, state);
            }
            return Err(err);
        }
    };
    let turn_on = installed.enabled;
    {
        let mut s = state.borrow_mut();
        s.cloud_installed.retain(|m| m.id != id);
        s.cloud_installed.push(installed);
    }
    if !turn_on || activate_plugin(&id, ui, eng, state) {
        let key = if previous.is_some() { "plugins_updated" } else { "plugins_installed" };
        show_toast(ui, &mut state.borrow_mut(), Note::Done, i18n::tf(key, &[plugin_name(&id)]));
    }
    Ok(())
}

pub(crate) fn wire_plugins(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_search_plugins(move |query| {
            if let Some(u) = uw.upgrade() {
                u.set_plugin_search_text(query);
                refresh_plugins_ui(&u, &e, &st.borrow());
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_set_plugin_filter(move |f| {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_plugin_filter(f);
                refresh_plugins_ui(&u, &e, &st.borrow());
            }
        });
    }
    {
        // Off to on installs (or loads) the plugin; on to off removes it but keeps its settings.
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_plugin(move |id| {
            let Some(u) = uw.upgrade() else { return };
            sounds::play(sounds::Sound::Tap);
            let cancelled = cancel_install(&id, &mut st.borrow_mut());
            if cancelled {
                refresh_plugins_ui(&u, &e, &st.borrow());
            } else if st.borrow().plugin_host.is_loaded(&id) {
                remove_plugin(&id, false, &u, &e, &st);
            } else {
                want_plugin(&id, &u, &e, &st);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_install_plugin(move |id| {
            let Some(u) = uw.upgrade() else { return };
            sounds::play(sounds::Sound::Tap);
            request_install(&id, &u, &e, &st);
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_remove_plugin_confirm(move |id, delete_data| {
            let Some(u) = uw.upgrade() else { return };
            sounds::play(sounds::Sound::Tap);
            remove_plugin(&id, delete_data, &u, &e, &st);
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_refresh_plugin_catalog(move || {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                start_cloud_catalog_fetch(&mut st.borrow_mut());
                refresh_plugins_ui(&u, &e, &st.borrow());
            }
        });
    }
    ui.on_open_plugin_page(|id| {
        sounds::play(sounds::Sound::Tap);
        if REGISTRY.iter().any(|m| m.id == id.as_str()) {
            shell::open_url(&format!("https://github.com/SanderNL10/Relay/tree/main/plugins/{id}"));
        }
    });
}

fn clear_plugin_saved_data(id: &str, eng: &Arc<Engine>, ui: &MainWindow) {
    let _ = std::fs::remove_dir_all(storage::plugin_cache_dir(id));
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
        callbacks::scheduler::refresh_scheduler_ui(ui, &snap.scheduler);
    } else if id == PLUGIN_THEMES {
        callbacks::themes::refresh_themes_ui(ui, &snap.theme);
    }
}

fn remove_plugin(id: &str, delete_data: bool, ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    cancel_install(id, &mut state.borrow_mut());
    deactivate_plugin(id, ui, eng, state);
    if delete_data {
        clear_plugin_saved_data(id, eng, ui);
    }
    let key = match catalog::remove_installed_files(id) {
        Ok(()) => {
            state.borrow_mut().cloud_installed.retain(|m| m.id != id);
            "plugins_removed"
        }
        Err(err) => {
            eprintln!("[relay-plugins] {id}: {err}");
            "plugins_remove_failed"
        }
    };
    show_toast(ui, &mut state.borrow_mut(), if key == "plugins_removed" { Note::Done } else { Note::Error }, i18n::tf(key, &[plugin_name(id)]));
    refresh_plugins_ui(ui, eng, &state.borrow());
    sync_all(ui, eng, &state.borrow(), false);
}

pub(crate) enum CloudPluginEvent {
    CatalogLoaded(Result<catalog::CloudCatalog, String>),
    DownloadDone {
        id: String,
        result: Result<catalog::InstalledPluginMeta, String>,
    },
}

pub(crate) fn start_cloud_catalog_fetch(s: &mut UiState) {
    if s.cloud_loading {
        return;
    }
    s.cloud_loading = true;
    let tx = s.cloud_tx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(CloudPluginEvent::CatalogLoaded(catalog::fetch_catalog()));
    });
}

pub(crate) fn shutdown_plugins(state: &Rc<RefCell<UiState>>) {
    let mut s = state.borrow_mut();
    s.scheduler = None;
    s.hud = None;
    if let Some(sg) = s.spot_gear.take() {
        let _ = sg.hide();
    }
    s.live_bg = None;
    s.live_bg_next_at = None;
    s.media_frames.clear();
    s.media_frames.shrink_to_fit();
    s.plugin_host.unload_all();
}
