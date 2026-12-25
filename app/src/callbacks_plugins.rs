//! Slint callbacks for the extensible built-in Plugins tab.

use crate::engine::lock_or_recover;
use crate::plugins::{build_plugin_items, plugin_status_text, REGISTRY};
use crate::*;

fn refresh_plugins_ui(ui: &MainWindow, eng: &Engine) {
    let cfg = lock_or_recover(&eng.config).plugins.clone();
    let query = ui.get_plugin_search_text().to_string();
    let count = cfg.enabled_count();

    ui.set_plugins_enabled_count(count as i32);
    ui.set_plugins_status_text(SharedString::from(plugin_status_text(count)));
    ui.set_plugins(ModelRc::new(VecModel::from(build_plugin_items(
        &cfg, &query,
    ))));
}

fn save_config_snapshot(cfg: crate::types::AppConfig) {
    std::thread::spawn(move || {
        storage::save_config(&cfg);
    });
}

pub(crate) fn wire_plugins(ui: &MainWindow, eng: &Arc<Engine>, _state: &Rc<RefCell<UiState>>) {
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
        ui.on_toggle_plugin(move |id| {
            let Some(meta) = REGISTRY.iter().find(|m| m.id == id.as_str()) else {
                return;
            };
            sfx::play(sfx::Sound::Tap);
            let Some(u) = uw.upgrade() else { return };
            let snapshot = {
                let mut cfg = lock_or_recover(&e.config);
                let next = !cfg.plugins.is_enabled(meta.id);
                cfg.plugins.set_enabled(meta.id, next);
                cfg.clone()
            };
            save_config_snapshot(snapshot);
            refresh_plugins_ui(&u, &e);
        });
    }

    {
        ui.on_set_plugin_setting_text(move |_plugin_id, _key, _val| {});
    }

    {
        ui.on_plugin_setting_action(move |_plugin_id, _key| {});
    }
}
