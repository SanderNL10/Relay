//! Themes tab: scenes, thumbnails, custom background and theme files.

use crate::plugins::PLUGIN_THEMES;
use crate::app::*;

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
    ui.global::<crate::Mac>().set_themes_moving(cfg.moving);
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
    st.theme_moving = cfg.theme.moving;
    // Before the first show the window has no size to draw for; the event loop then draws it later.
    st.bg_released = ui.window().size().width == 0;
    st.frame_governor = Default::default();

    if themes_on && !cfg.theme.bg_media_path.trim().is_empty() {
        st.live_bg = None;
        themes::apply_chrome_for_background(ui, true, "stock");
        reload_media_bg(ui, st, &cfg.theme);
        return;
    }
    let preset = themes::find_preset(if themes_on { &cfg.theme.active_id } else { "stock" });
    if preset.effect_id == 0 {
        if st.live_bg.take().is_some() {
            input::trim_working_set();
        }
        themes::clear_background(ui);
        themes::apply_chrome_for_background(ui, false, "stock");
        ui.set_theme_status_text(preset_label(preset).into());
        return;
    }

    themes::apply_chrome_for_background(ui, true, preset.id);
    ui.set_theme_status_text(preset_label(preset).into());
    let (size, dim) = (ui.window().size(), cfg.theme.bg_dim);
    let shown = if cfg.safety.effects && cfg.theme.moving && themes::system_motion() {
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

/// Frees the backdrop, decoded media and thumbnails of a window that is not on screen.
pub(crate) fn release_background(ui: &MainWindow, st: &mut UiState) {
    st.live_bg = None;
    st.media_frames = Vec::new();
    st.media_next_at = None;
    st.bg_released = true;
    themes::clear_background(ui);
    // Kept on the Themes tab, so reopening there does not pop the cards in again.
    if ui.get_active_tab() != plugins::TAB_THEMES {
        clear_theme_thumbs(ui);
    }
    input::trim_working_set();
}

thread_local! {
    static RESTORE: RefCell<Option<Box<dyn Fn()>>> = RefCell::new(None);
}

/// Redraws a released backdrop. Call before showing the window, so it never appears black.
pub(crate) fn restore_background() {
    RESTORE.with(|r| {
        if let Some(f) = r.borrow().as_ref() {
            f();
        }
    });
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

static THUMB_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static THUMB_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static THEME_THUMB_CACHE: RefCell<std::collections::HashMap<u8, slint::Image>> =
        RefCell::new(std::collections::HashMap::new());
    static NEW_SCENES: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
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
        swatch_top: parse_hex_rgb(p.swatch_top),
        swatch_mid: parse_hex_rgb(p.swatch_mid),
        swatch_bot: parse_hex_rgb(p.swatch_bot),
        preview_img: thumb.unwrap_or_default(),
        has_preview,
    }
}

/// The themes the installed plugin can draw. Asking it takes a moment, so the answer is kept until
/// the plugin changes.
fn usable_presets() -> impl Iterator<Item = &'static themes::ThemePreset> {
    let all = NEW_SCENES.get().unwrap_or_else(themes::plugin_has_new_scenes);
    NEW_SCENES.set(Some(all));
    themes::PRESETS.iter().filter(move |p| all || p.effect_id < themes::FIRST_NEW_EFFECT)
}

fn build_theme_card_items(render_missing: bool) -> Vec<ThemeCardItem> {
    usable_presets().map(|p| make_theme_card(p, render_missing)).collect()
}

#[cfg(test)]
pub(crate) fn ensure_theme_thumbs_loaded(ui: &MainWindow) {
    ui.set_theme_cards(ModelRc::new(VecModel::from(build_theme_card_items(true))));
    ui.set_welcome_theme_cards(ModelRc::new(VecModel::from(build_theme_card_items(true))));
}

/// Immediately shows swatch-gradient cards, then renders missing thumbnails off the UI thread.
pub(crate) fn ensure_theme_thumbs_loaded_async(ui: &MainWindow, welcome_only: bool) {
    if !welcome_only {
        ui.set_theme_cards(ModelRc::new(VecModel::from(build_theme_card_items(false))));
    }
    ui.set_welcome_theme_cards(ModelRc::new(VecModel::from(build_theme_card_items(false))));

    let to_render: Vec<u8> = THEME_THUMB_CACHE.with(|cache| {
        let map = cache.borrow();
        usable_presets().map(|p| p.effect_id).filter(|id| *id != 0 && !map.contains_key(id)).collect()
    });
    if to_render.is_empty() || THUMB_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }

    let gen = THUMB_GEN.load(Ordering::Acquire);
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

            if THUMB_GEN.load(Ordering::Acquire) != gen {
                return;
            }
            if rendered.is_empty() {
                THUMB_PENDING.store(false, Ordering::Release);
                return;
            }

            let sent = slint::invoke_from_event_loop(move || {
                if THUMB_GEN.load(Ordering::Acquire) != gen {
                    return;
                }
                THUMB_PENDING.store(false, Ordering::Release);
                THEME_THUMB_CACHE.with(|cache| {
                    let mut map = cache.borrow_mut();
                    for (id, rgba, w, h) in rendered {
                        map.extend(themes::rgba_image(&rgba, w, h).map(|img| (id, img)));
                    }
                });
                if let Some(u) = uw.upgrade() {
                    if !welcome_only || u.get_active_tab() == plugins::TAB_THEMES {
                        u.set_theme_cards(ModelRc::new(VecModel::from(build_theme_card_items(false))));
                    }
                    u.set_welcome_theme_cards(ModelRc::new(VecModel::from(
                        build_theme_card_items(false),
                    )));
                }
            });
            if sent.is_err() && THUMB_GEN.load(Ordering::Acquire) == gen {
                THUMB_PENDING.store(false, Ordering::Release);
            }
        });
    if spawned.is_err() {
        THUMB_PENDING.store(false, Ordering::Release);
    }
}

pub(crate) fn clear_theme_thumbs(ui: &MainWindow) {
    THUMB_GEN.fetch_add(1, Ordering::AcqRel);
    NEW_SCENES.set(None);
    THUMB_PENDING.store(false, Ordering::Release);
    THEME_THUMB_CACHE.with(|cache| {
        cache.borrow_mut().clear();
    });
    ui.set_theme_cards(ModelRc::default());
    ui.set_welcome_theme_cards(ModelRc::default());
}

pub(crate) fn wire_themes(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {

    // Themes & Backgrounds
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.global::<crate::Mac>().on_set_themes_moving(move |moving| {
            let snap = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.moving = moving;
                storage::save_config(&c);
                c.clone()
            };
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                s.live_bg = None;
                apply_active_background(&u, &mut s, &snap);
                refresh_themes_ui(&u, &snap.theme);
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
            sounds::play(sounds::Sound::Tap);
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
            let Some(path) = shell::save_json_dialog("relay-background.json") else {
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
            let Some(path) = shell::open_json_dialog() else {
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
            let Some(path) = shell::open_media_dialog() else {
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
            let moving = {
                let mut c = lock_or_recover(&e.config);
                if !c.plugins.is_enabled(PLUGIN_THEMES) {
                    return;
                }
                c.theme.bg_dim = dim;
                storage::save_config(&c);
                c.safety.effects && c.theme.moving && themes::system_motion()
            };
            let Some(u) = uw.upgrade() else { return };
            let mut s = st.borrow_mut();
            let (fx, size) = (u.get_theme_selected_preset().max(0) as u8, u.window().size());
            if !s.media_frames.is_empty() {
                show_media_frame(&u, &mut s, dim);
            } else if fx != 0 {
                let shown = match s.live_bg.as_mut() {
                    Some(live) if moving => live.draw(fx, 0.0, dim, size, true),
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
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        RESTORE.with(|r| {
            *r.borrow_mut() = Some(Box::new(move || {
                let Some(u) = uw.upgrade() else { return };
                let Ok(mut s) = st.try_borrow_mut() else { return };
                if std::mem::take(&mut s.bg_released) {
                    let cfg = lock_or_recover(&e.config).clone();
                    apply_active_background(&u, &mut s, &cfg);
                }
            }));
        });
    }
    // Thumbnails are rendered later, when the Themes tab or the welcome theme step opens.
    let cfg = lock_or_recover(&eng.config).clone();
    if cfg.plugins.is_enabled(plugins::PLUGIN_THEMES) {
        refresh_themes_ui(ui, &cfg.theme);
    }
}
