//! Welcome screen shown on first start.

use crate::app::callbacks::plugins::{cancel_all_installs, refresh_plugins_ui, want_plugin};
use crate::app::callbacks::themes::{
    apply_active_background, ensure_theme_thumbs_loaded_async, refresh_themes_ui,
};
use crate::plugins::PLUGIN_THEMES;
use crate::app::*;

pub(crate) fn sync_welcome_hotkeys(ui: &MainWindow, cfg: &types::AppConfig) {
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

pub(crate) fn wire_welcome(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {

    // Welcome Screen (4-step walkthrough; live animated backdrops on Step 2)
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
            sounds::play(sounds::Sound::Tap);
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
            sounds::play(sounds::Sound::Success);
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

    let language = i18n::current_meta();
    ui.set_welcome_lang(language.native_name.into());
    ui.set_welcome_lang_flag(i18n::flags::flag_image(language.code));
    sync_welcome_hotkeys(ui, &lock_or_recover(&eng.config));
}
