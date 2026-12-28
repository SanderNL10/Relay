//! Slint callbacks for Relay v3 features: Open Relay Folder, .relay backup/import modal,
//! colorful Welcome screen, Themes & Backgrounds, and Scheduler.

use crate::callbacks_plugins::{
    cancel_all_installs, deactivate_plugin, refresh_plugins_ui, reload_installed_plugins, want_plugin,
};
use crate::engine::lock_or_recover;
use crate::plugins::PLUGIN_THEMES;
use crate::relay_file::{
    apply_relay_import, export_full_backup, inspect_relay_file, ConflictAction, RelayKind,
    VersionStatus,
};
use crate::types::ScheduleItem;
use crate::*;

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

pub(crate) fn refresh_scheduler_ui(ui: &MainWindow, cfg: &types::SchedulerConfig) {
    let rows: Vec<ScheduleRowItem> = cfg
        .items
        .iter()
        .map(|item| {
            let when = if item.kind == 0 {
                i18n::tf("scheduler_every_sec", &[&item.countdown_sec.to_string()])
            } else {
                format!("{:02}:{:02}", item.clock_hour, item.clock_min)
            };
            let act = i18n::t(match item.action {
                0 => "scheduler_start_mouse",
                1 => "scheduler_stop_all",
                2 => "scheduler_start_macro",
                _ => "scheduler_start_trigger",
            });
            let mut parts = vec![when, act.to_string()];
            if !item.slot_name.is_empty() {
                parts.push(item.slot_name.clone());
            }
            if item.repeat {
                parts.push(i18n::t("scheduler_repeat").to_string());
            }
            ScheduleRowItem {
                id: item.id as i32,
                label: item.label.as_str().into(),
                summary: parts.join(" · ").into(),
                enabled: item.enabled,
            }
        })
        .collect();
    ui.set_scheduler_rows(ModelRc::new(VecModel::from(rows)));
}

pub(crate) fn refresh_themes_ui(ui: &MainWindow, cfg: &types::ThemeConfig) {
    let preset = themes::find_preset(&cfg.active_id);
    ui.set_theme_selected_preset(preset.effect_id as i32);
    let bg_display = std::path::Path::new(&cfg.bg_media_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&cfg.bg_media_path);
    ui.set_theme_bg_path(bg_display.into());
    ui.set_theme_bg_auto_fit(cfg.bg_fit_mode == 0);
    ui.set_theme_bg_zoom(cfg.bg_zoom as f32);
    ui.set_theme_bg_pan_x(cfg.bg_pan_x as f32);
    ui.set_theme_bg_pan_y(cfg.bg_pan_y as f32);
    ui.set_theme_bg_dim(cfg.bg_dim as f32);
}

fn preset_label(preset: &themes::ThemePreset) -> String {
    let t = i18n::t(preset.name_key);
    if t.is_empty() || t == preset.name_key {
        preset.name.to_string()
    } else {
        t.to_string()
    }
}

/// Applies the active scenic or custom media background with high-contrast dark graphite glass chrome,
/// or resets cleanly back to opaque Stock Graphite when Stock is active or Themes is OFF.
pub(crate) fn apply_active_background(ui: &MainWindow, st: &mut UiState, cfg: &types::AppConfig) {
    if let Some(h) = st.hud.as_ref() {
        h.edit(|s| s.palette = themes::active_palette(cfg));
    }
    let themes_on = cfg.plugins.is_enabled(PLUGIN_THEMES);
    st.media_frames = Vec::new();
    st.media_next_at = None;

    if themes_on && !cfg.theme.bg_media_path.trim().is_empty() {
        st.live_bg = None;
        themes::apply_chrome_for_background(ui, true, "stock");
        reload_media_bg(ui, st, &cfg.theme);
        return;
    }
    let preset = themes::find_preset(if themes_on { &cfg.theme.active_id } else { "stock" });
    if preset.effect_id == 0 {
        if st.live_bg.take().is_some() {
            win32_input::trim_working_set();
        }
        themes::clear_background(ui);
        themes::apply_chrome_for_background(ui, false, "stock");
        ui.set_theme_status_text(preset_label(preset).into());
        return;
    }

    themes::apply_chrome_for_background(ui, true, preset.id);
    ui.set_theme_status_text(preset_label(preset).into());
    let (size, dim) = (ui.window().size(), cfg.theme.bg_dim);
    let shown = if cfg.safety.effects {
        if st.live_bg.is_none() {
            st.live_bg = themes::LiveBgRenderer::for_effect(preset.effect_id);
        }
        st.live_bg.as_mut().and_then(|l| l.draw(preset.effect_id, 0.055, dim, size, true))
    } else {
        st.live_bg = None;
        themes::still_image(preset.effect_id, dim, size)
    };
    if let Some(shown) = shown {
        themes::show_background(ui, shown);
    }
}

/// Draws the current frame of the custom background.
pub(crate) fn show_media_frame(ui: &MainWindow, st: &mut UiState, dim: u32) {
    if st.live_bg.is_none() {
        st.live_bg = themes::LiveBgRenderer::for_effect(0);
    }
    let frame = st.media_frames.get(st.media_frame_idx);
    let shown = frame.and_then(|f| st.live_bg.as_mut()?.draw_picture(f, dim, ui.window().size()));
    if let Some(shown) = shown {
        themes::show_background(ui, shown);
    }
}

fn sync_welcome_hotkeys(ui: &MainWindow, cfg: &types::AppConfig) {
    ui.set_hotkey_clicker_text(
        format_hotkey(cfg.hotkeys.clicker_toggle.vk, cfg.hotkeys.clicker_toggle.modifiers).into(),
    );
    ui.set_hotkey_macro_rec_text(
        format_hotkey(cfg.hotkeys.macro_record.vk, cfg.hotkeys.macro_record.modifiers).into(),
    );
    ui.set_hotkey_macro_play_text(
        format_hotkey(cfg.hotkeys.macro_play.vk, cfg.hotkeys.macro_play.modifiers).into(),
    );
}

fn parse_hex_rgb(hex: &str) -> slint::Color {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(24);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(24);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(28);
        return slint::Color::from_rgb_u8(r, g, b);
    }
    slint::Color::from_rgb_u8(24, 24, 28)
}

fn reload_media_bg(ui: &MainWindow, st: &mut UiState, cfg: &types::ThemeConfig) {
    st.media_frame_idx = 0;
    // Half of the window's resolution keeps long animations small in memory.
    match themes::load_media(cfg, 390, 340) {
        Ok(frames) if !frames.is_empty() => {
            if frames.len() > 1 {
                st.media_next_at = Some(Instant::now() + Duration::from_millis(frames[0].3.max(50) as u64));
            }
            st.media_frames = frames;
            show_media_frame(ui, st, cfg.bg_dim);
            ui.set_theme_status_text(
                i18n::tf("themes_status_loaded", &[&st.media_frames.len().to_string()]).into(),
            );
        }
        Ok(_) => ui.set_theme_status_text(i18n::t("themes_status_no_frames").into()),
        Err(e) => ui.set_theme_status_text(e.into()),
    }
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

static THUMB_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static THUMB_PENDING_MASK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

thread_local! {
    static THEME_THUMB_CACHE: RefCell<std::collections::HashMap<u8, slint::Image>> =
        RefCell::new(std::collections::HashMap::new());
}

fn cached_theme_thumb(effect_id: u8, render_missing: bool) -> Option<slint::Image> {
    if effect_id == 0 {
        return None;
    }
    THEME_THUMB_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(img) = map.get(&effect_id) {
            return Some(img.clone());
        }
        if !render_missing {
            return None;
        }
        let (rgba, w, h) = themes::render_theme_thumb(effect_id)?;
        let img = themes::rgba_image(&rgba, w, h)?;
        map.insert(effect_id, img.clone());
        Some(img)
    })
}

fn make_theme_card(p: &themes::ThemePreset, render_missing: bool) -> ThemeCardItem {
    let thumb = cached_theme_thumb(p.effect_id, render_missing);
    let has_preview = thumb.is_some();
    ThemeCardItem {
        id: p.id.into(),
        effect_id: p.effect_id as i32,
        name: preset_label(p).into(),
        category: p.category,
        swatch_top: parse_hex_color_safe(p.swatch_top),
        swatch_mid: parse_hex_color_safe(p.swatch_mid),
        swatch_bot: parse_hex_color_safe(p.swatch_bot),
        accent: parse_hex_color_safe(p.accent_hex),
        is_pixel: p.is_pixel,
        preview_img: thumb.unwrap_or_default(),
        has_preview,
    }
}

fn build_theme_card_items(category_filter: i32, render_missing: bool) -> Vec<ThemeCardItem> {
    themes::PRESETS
        .iter()
        .filter(|p| category_filter == 0 || p.category == (category_filter - 1))
        .map(|p| make_theme_card(p, render_missing))
        .collect()
}

fn parse_hex_color_safe(hex: &str) -> slint::Color {
    parse_hex_rgb(hex)
}

const WELCOME_FLAGSHIP_IDS: [&str; 6] = [
    "stock",
    "sunset",
    "aurora",
    "sakura_breeze",
    "px_night_city",
    "px_campfire",
];

fn build_welcome_theme_cards(render_missing: bool) -> Vec<ThemeCardItem> {
    WELCOME_FLAGSHIP_IDS
        .iter()
        .map(|id| make_theme_card(themes::find_preset(id), render_missing))
        .collect()
}

#[cfg(test)]
pub(crate) fn ensure_theme_thumbs_loaded(ui: &MainWindow) {
    let items = build_theme_card_items(ui.get_theme_category(), true);
    ui.set_theme_cards(ModelRc::new(VecModel::from(items)));
    ui.set_welcome_theme_cards(ModelRc::new(VecModel::from(build_welcome_theme_cards(true))));
}

/// Immediately shows swatch-gradient cards, then renders missing thumbnails off the UI thread.
pub(crate) fn ensure_theme_thumbs_loaded_async(ui: &MainWindow, welcome_only: bool) {
    if !welcome_only {
        let items = build_theme_card_items(ui.get_theme_category(), false);
        ui.set_theme_cards(ModelRc::new(VecModel::from(items)));
    }
    ui.set_welcome_theme_cards(ModelRc::new(VecModel::from(build_welcome_theme_cards(false))));

    let category = ui.get_theme_category();
    let gen = THUMB_GEN.load(Ordering::Acquire);
    let mut to_render = Vec::new();
    let mut claimed_mask = 0u32;

    THEME_THUMB_CACHE.with(|cache| {
        let map = cache.borrow();
        let mut queue = |id: u8| {
            if id == 0 || id >= 32 || map.contains_key(&id) {
                return;
            }
            let bit = 1u32 << id;
            if (claimed_mask & bit) != 0 {
                return;
            }
            let prev = THUMB_PENDING_MASK.fetch_or(bit, Ordering::AcqRel);
            if (prev & bit) == 0 {
                claimed_mask |= bit;
                to_render.push(id);
            }
        };
        if welcome_only {
            for wid in WELCOME_FLAGSHIP_IDS {
                queue(themes::find_preset(wid).effect_id);
            }
        } else {
            for p in themes::PRESETS {
                if category == 0 || p.category == (category - 1) {
                    queue(p.effect_id);
                }
            }
            for p in themes::PRESETS {
                queue(p.effect_id);
            }
        }
    });

    if to_render.is_empty() {
        return;
    }

    let uw = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let rendered: Vec<(u8, Vec<u8>, u32, u32)> = to_render
                .into_iter()
                .filter_map(|id| {
                    if THUMB_GEN.load(Ordering::Acquire) != gen {
                        return None;
                    }
                    let (rgba, w, h) = themes::render_theme_thumb(id)?;
                    Some((id, rgba, w, h))
                })
                .collect();

            if THUMB_GEN.load(Ordering::Acquire) != gen || rendered.is_empty() {
                if THUMB_GEN.load(Ordering::Acquire) == gen {
                    THUMB_PENDING_MASK.fetch_and(!claimed_mask, Ordering::AcqRel);
                }
                return;
            }

            let sent = slint::invoke_from_event_loop(move || {
                if THUMB_GEN.load(Ordering::Acquire) != gen {
                    return;
                }
                THUMB_PENDING_MASK.fetch_and(!claimed_mask, Ordering::AcqRel);
                THEME_THUMB_CACHE.with(|cache| {
                    let mut map = cache.borrow_mut();
                    for (id, rgba, w, h) in rendered {
                        map.extend(themes::rgba_image(&rgba, w, h).map(|img| (id, img)));
                    }
                });
                if let Some(u) = uw.upgrade() {
                    if !welcome_only || u.get_active_tab() == plugins::TAB_THEMES {
                        let items = build_theme_card_items(u.get_theme_category(), false);
                        u.set_theme_cards(ModelRc::new(VecModel::from(items)));
                    }
                    u.set_welcome_theme_cards(ModelRc::new(VecModel::from(
                        build_welcome_theme_cards(false),
                    )));
                }
            });
            if sent.is_err() && THUMB_GEN.load(Ordering::Acquire) == gen {
                THUMB_PENDING_MASK.fetch_and(!claimed_mask, Ordering::AcqRel);
            }
        });
    if spawned.is_err() && THUMB_GEN.load(Ordering::Acquire) == gen {
        THUMB_PENDING_MASK.fetch_and(!claimed_mask, Ordering::AcqRel);
    }
}

pub(crate) fn clear_theme_thumbs(ui: &MainWindow) {
    THUMB_GEN.fetch_add(1, Ordering::AcqRel);
    THUMB_PENDING_MASK.store(0, Ordering::Release);
    THEME_THUMB_CACHE.with(|cache| {
        cache.borrow_mut().clear();
    });
    ui.set_theme_cards(ModelRc::default());
    ui.set_welcome_theme_cards(ModelRc::default());
}

pub(crate) fn wire_v3(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    // Open Relay Folder
    ui.on_open_relay_folder(|| {
        sfx::play(sfx::Sound::Tap);
        win_app::open_folder(&storage::data_dir());
    });

    // Selective Reset & Start Fresh
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_reset_relay_data(
            move |wipe_settings, wipe_macros, wipe_mouse, wipe_plugins, wipe_themes, wipe_windows_app| {
                let Some(u) = uw.upgrade() else { return };
                sfx::play(sfx::Sound::Tap);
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
                    let _ = win_app::unregister_windows_app();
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
                    show_toast(&u, &mut st.borrow_mut(), &format!("{err}"));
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
                        s.windows.clear();
                        s.update_available = None;
                        s.update_status = None;
                    }
                    let lang_meta = i18n::set_language(&fresh.safety.language);
                    i18n::apply_to_main(&u);
                    u.set_active_tab(plugins::TAB_MOUSE);
                    u.set_whats_new_open(false);
                    u.set_relay_import_open(false);
                    u.set_lang_menu_open(false);
                    u.set_win_menu_open(false);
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
                    show_toast(&u, &mut st.borrow_mut(), i18n::t("reset_toast_done"));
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
            sfx::play(sfx::Sound::Tap);
            let Some(path) = win_app::save_relay_dialog("relay-backup") else {
                return;
            };
            let cfg = lock_or_recover(&e.config).clone();
            if let Some(u) = uw.upgrade() {
                match export_full_backup(&path, &cfg) {
                    Ok(()) => {
                        sfx::play(sfx::Sound::Success);
                        show_toast(&u, &mut st.borrow_mut(), i18n::t("toast_backup_exported"));
                    }
                    Err(err) => show_toast(&u, &mut st.borrow_mut(), err),
                }
            }
        });
    }

    // Import .relay files (multi-select + preview/confirm modal)
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_import_relay_files(move || {
            sfx::play(sfx::Sound::Tap);
            let paths = win_app::open_relay_files_dialog();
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
                        conflicts.push(ConflictAction::KeepBoth);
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
                    show_toast(&u, &mut st.borrow_mut(), err);
                }
                return;
            }
            let mut s = st.borrow_mut();
            s.relay_previews = previews;
            s.relay_conflicts = conflicts;
            refresh_relay_import_ui(&u, &s);
            u.set_relay_import_open(true);
            if let Some(err) = first_err {
                show_toast(&u, &mut s, err);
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
                            let (theme_snap, sched_snap) = {
                                let mut c = lock_or_recover(&e.config);
                                c.theme = b.theme.clone();
                                c.theme.bg_media_path.clear();
                                c.scheduler = b.scheduler.clone();
                                storage::save_config(&c);
                                (c.clone(), c.scheduler.clone())
                            };
                            for pid in &b.config_plugins_enabled {
                                want_plugin(pid, &u, &e, &st);
                            }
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
                show_toast(&u, &mut s, err);
            } else {
                sfx::play(sfx::Sound::Success);
                show_toast(&u, &mut s, i18n::tf("toast_imported_items", &[&imported.to_string()]));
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

    // Welcome Screen (4-step unslopped walkthrough; live animated backdrops on Step 2)
    let render_welcome_preview = |u: &MainWindow, st: &Rc<RefCell<UiState>>, effect_id: u8| {
        if effect_id == 0 {
            st.borrow_mut().live_bg = None;
            u.set_welcome_bg_preview(slint::Image::default());
            return;
        }
        let want_dims = themes::live_dimensions_for_effect(effect_id);
        if u.global::<Fx>().get_on() {
            let mut s = st.borrow_mut();
            if s.live_bg.is_none() {
                s.live_bg = themes::LiveBgRenderer::for_effect(effect_id);
            }
            let frame = s.live_bg.as_mut().and_then(|l| l.step(effect_id, 0.055, 0));
            u.set_welcome_bg_preview(frame.unwrap_or_default());
        } else {
            st.borrow_mut().live_bg = None;
            let (w, h) = want_dims;
            let still = themes::render_static_scene(effect_id, w, h)
                .and_then(|rgba| themes::rgba_image(&rgba, w, h));
            u.set_welcome_bg_preview(still.unwrap_or_default());
        }
    };
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_welcome_select_theme(move |effect_id| {
            let Some(u) = uw.upgrade() else { return };
            let preset = themes::find_preset_by_effect(effect_id.max(0) as u8);
            u.set_welcome_theme(preset.effect_id as i32);
            if preset.effect_id != 0 {
                // The previews are drawn by the plugin, and picking a background needs it anyway.
                want_plugin(PLUGIN_THEMES, &u, &e, &st);
            }
            render_welcome_preview(&u, &st, preset.effect_id);
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_welcome_preload_themes(move || {
            if let Some(u) = uw.upgrade() {
                ensure_theme_thumbs_loaded_async(&u, true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_welcome_skip(move || {
            sfx::play(sfx::Sound::Tap);
            cancel_all_installs(&mut st.borrow_mut());
            let snap = {
                let mut c = lock_or_recover(&e.config);
                c.theme = types::ThemeConfig::default();
                c.safety.welcome_completed = true;
                storage::save_config(&c);
                c.clone()
            };
            if let Some(u) = uw.upgrade() {
                u.set_welcome_bg_preview(slint::Image::default());
                u.set_welcome_anim_t(0.0);
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                u.set_welcome_open(false);
                refresh_plugins_ui(&u, &e, &st.borrow());
                sync_all(&u, &e, &st.borrow(), true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_welcome_finish(move || {
            sfx::play(sfx::Sound::Success);
            let Some(u) = uw.upgrade() else { return };
            let fx = u.get_welcome_theme().max(0) as u8;
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if fx > 0 {
                    let preset = themes::find_preset_by_effect(fx);
                    c.theme.active_id = preset.id.to_string();
                    c.theme.live_effect = preset.effect_id;
                    c.theme.bg_media_path.clear();
                } else {
                    c.theme.active_id = "stock".to_string();
                    c.theme.live_effect = 0;
                }
                c.safety.welcome_completed = true;
                storage::save_config(&c);
                c.clone()
            };
            u.set_welcome_bg_preview(slint::Image::default());
            u.set_welcome_anim_t(0.0);
            u.set_welcome_open(false);
            if fx > 0 {
                want_plugin(PLUGIN_THEMES, &u, &e, &st);
            }
            apply_active_background(&u, &mut st.borrow_mut(), &snap);
            if snap.plugins.is_enabled(PLUGIN_THEMES) {
                refresh_themes_ui(&u, &snap.theme);
            }
            refresh_plugins_ui(&u, &e, &st.borrow());
            sync_all(&u, &e, &st.borrow(), true);
        });
    }

    // Themes & Backgrounds
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        ui.on_select_theme_category(move |cat| {
            if !lock_or_recover(&e.config).plugins.is_enabled(PLUGIN_THEMES) {
                return;
            }
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_theme_category(cat.clamp(0, 4));
                ensure_theme_thumbs_loaded_async(&u, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_select_preset(move |effect_id| {
            let preset = themes::find_preset_by_effect(effect_id.max(0) as u8);
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.active_id = preset.id.to_string();
                c.theme.live_effect = preset.effect_id;
                c.theme.bg_media_path.clear();
                storage::save_config(&c);
                c.clone()
            };
            sfx::play(sfx::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                ensure_theme_thumbs_loaded_async(&u, false);
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                refresh_themes_ui(&u, &snap.theme);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        ui.on_theme_export_json(move || {
            let tc = {
                let c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.clone()
            };
            let _ = std::fs::create_dir_all(storage::themes_dir());
            let Some(path) = win_app::save_json_dialog("relay-background.json") else {
                return;
            };
            if let Some(u) = uw.upgrade() {
                match themes::export_theme_json(&path, &tc) {
                    Ok(()) => u.set_theme_status_text(i18n::t("toast_bg_exported").into()),
                    Err(err) => u.set_theme_status_text(err.into()),
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_import_json(move || {
            if !lock_or_recover(&e.config).plugins.is_enabled(PLUGIN_THEMES) {
                return;
            }
            let _ = std::fs::create_dir_all(storage::themes_dir());
            let Some(path) = win_app::open_json_dialog() else {
                return;
            };
            if let Some(u) = uw.upgrade() {
                match themes::import_theme_json(&path) {
                    Ok(tc) => {
                        let snap = {
                            let mut c = lock_or_recover(&e.config);
                            if !c.plugins.is_enabled(PLUGIN_THEMES) {
                                return;
                            }
                            c.theme = tc;
                            storage::save_config(&c);
                            c.clone()
                        };
                        ensure_theme_thumbs_loaded_async(&u, false);
                        apply_active_background(&u, &mut st.borrow_mut(), &snap);
                        refresh_themes_ui(&u, &snap.theme);
                        u.set_theme_status_text(
                            i18n::tf(
                                "themes_status_loaded",
                                &[&preset_label(themes::find_preset(&snap.theme.active_id))],
                            )
                            .into(),
                        );
                    }
                    Err(err) => u.set_theme_status_text(err.into()),
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_pick_bg(move || {
            if !lock_or_recover(&e.config).plugins.is_enabled(PLUGIN_THEMES) {
                return;
            }
            let Some(path) = win_app::open_media_dialog() else {
                return;
            };
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_media_path = path.to_string_lossy().to_string();
                storage::save_config(&c);
                c.clone()
            };
            if let Some(u) = uw.upgrade() {
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                refresh_themes_ui(&u, &snap.theme);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_set_autofit(move |af| {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) || c.theme.bg_media_path.trim().is_empty() {
                    return;
                }
                c.theme.bg_fit_mode = if af { 0 } else { 1 };
                storage::save_config(&c);
                c.clone()
            };
            if let Some(u) = uw.upgrade() {
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                refresh_themes_ui(&u, &snap.theme);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_set_zoom(move |z| {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_zoom = (z.round() as u32).clamp(50, 300);
                storage::save_config(&c);
                c.clone()
            };
            if !snap.theme.bg_media_path.trim().is_empty() {
                if let Some(u) = uw.upgrade() {
                    reload_media_bg(&u, &mut st.borrow_mut(), &snap.theme);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_set_pan_x(move |x| {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_pan_x = (x.round() as i32).clamp(-100, 100);
                storage::save_config(&c);
                c.clone()
            };
            if !snap.theme.bg_media_path.trim().is_empty() {
                if let Some(u) = uw.upgrade() {
                    reload_media_bg(&u, &mut st.borrow_mut(), &snap.theme);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_set_pan_y(move |y| {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_pan_y = (y.round() as i32).clamp(-100, 100);
                storage::save_config(&c);
                c.clone()
            };
            if !snap.theme.bg_media_path.trim().is_empty() {
                if let Some(u) = uw.upgrade() {
                    reload_media_bg(&u, &mut st.borrow_mut(), &snap.theme);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_reset_framing(move || {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) || c.theme.bg_media_path.trim().is_empty() {
                    return;
                }
                c.theme.bg_zoom = 100;
                c.theme.bg_pan_x = 0;
                c.theme.bg_pan_y = 0;
                storage::save_config(&c);
                c.clone()
            };
            if let Some(u) = uw.upgrade() {
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                refresh_themes_ui(&u, &snap.theme);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_set_dim(move |d| {
            let dim = (d.round() as u32).clamp(0, 80);
            let effects = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_dim = dim;
                storage::save_config(&c);
                c.safety.effects
            };
            let Some(u) = uw.upgrade() else { return };
            let mut s = st.borrow_mut();
            let (fx, size) = (u.get_theme_selected_preset().max(0) as u8, u.window().size());
            if !s.media_frames.is_empty() {
                show_media_frame(&u, &mut s, dim);
            } else if fx != 0 {
                let shown = match s.live_bg.as_mut() {
                    Some(live) if effects => live.draw(fx, 0.0, dim, size, true),
                    _ => themes::still_image(fx, dim, size),
                };
                if let Some(shown) = shown {
                    themes::show_background(&u, shown);
                }
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_theme_clear_bg(move || {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_media_path.clear();
                storage::save_config(&c);
                c.clone()
            };
            if let Some(u) = uw.upgrade() {
                apply_active_background(&u, &mut st.borrow_mut(), &snap);
                refresh_themes_ui(&u, &snap.theme);
            }
        });
    }

    // Scheduler
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_add(move |mode, time_txt, action, repeat, rep_sec, slot_name| {
            let mut item = ScheduleItem {
                kind: mode.clamp(0, 1) as u8,
                action: action.clamp(0, 3) as u8,
                repeat,
                repeat_interval_sec: rep_sec.trim().parse::<u32>().unwrap_or(300).max(5),
                slot_name: slot_name.trim().to_string(),
                enabled: true,
                ..Default::default()
            };
            if item.kind == 0 {
                item.countdown_sec = time_txt.trim().parse::<u32>().unwrap_or(60).max(1);
                item.label = i18n::tf("scheduler_every_sec", &[&item.countdown_sec.to_string()]);
            } else {
                let mut parts = time_txt.trim().split(':');
                item.clock_hour = parts.next().and_then(|s| s.parse().ok()).unwrap_or(9).min(23);
                item.clock_min = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0).min(59);
                item.label = format!("{:02}:{:02}", item.clock_hour, item.clock_min);
            }
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                let next_id = c.scheduler.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                item.id = next_id;
                c.scheduler.items.push(item);
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_toggle(move |id| {
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                if let Some(it) = c.scheduler.items.iter_mut().find(|x| x.id == id as u64) {
                    it.enabled = !it.enabled;
                }
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_scheduler_delete(move |id| {
            let sc = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
                    return;
                }
                c.scheduler.items.retain(|x| x.id != id as u64);
                storage::save_config(&c);
                c.scheduler.clone()
            };
            if let Some(h) = st.borrow_mut().scheduler.as_mut() {
                h.update(&sc);
            }
            if let Some(u) = uw.upgrade() {
                refresh_scheduler_ui(&u, &sc);
            }
        });
    }

    // Initial UI sync for v3 panels — truly lazy: defer theme thumbnails until Themes tab or Welcome Step 2.
    let cfg = lock_or_recover(&eng.config).clone();
    if cfg.plugins.is_enabled(plugins::PLUGIN_THEMES) {
        refresh_themes_ui(ui, &cfg.theme);
    }
    if cfg.plugins.is_enabled(plugins::PLUGIN_SCHEDULER) {
        refresh_scheduler_ui(ui, &cfg.scheduler);
    }
    let cur_meta = i18n::current_meta();
    ui.set_welcome_lang(cur_meta.native_name.into());
    ui.set_welcome_lang_flag(i18n::flags::flag_image(cur_meta.code));
    sync_welcome_hotkeys(ui, &cfg);
    callbacks_plugins::refresh_plugin_flags_and_nav(ui, eng);
}
