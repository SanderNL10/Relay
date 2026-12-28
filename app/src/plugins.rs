//! Permanent official plugins registry and lifecycle manager.
//!
//! All official plugins ship permanently listed here and default to OFF
//! (0 extra RAM, 0 background threads). Third-party plugins are never bundled
//! into `Relay.exe`.

use crate::i18n;
use crate::types::PluginConfig;
use crate::{PluginItem, PluginSettingItem};
use slint::{ModelRc, VecModel};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const PLUGIN_SCREEN_TRIGGER: &str = "screen_trigger";
pub const PLUGIN_FLOATING_BAR: &str = "floating_bar";
pub const PLUGIN_MULTI_SPOT: &str = "multi_spot";
pub const PLUGIN_HUMANIZE: &str = "humanize";
pub const PLUGIN_THEMES: &str = "themes";
pub const PLUGIN_SCHEDULER: &str = "scheduler";

pub const TAB_MOUSE: i32 = 0;
pub const TAB_MACRO: i32 = 1;
pub const TAB_PLUGINS: i32 = 2;
pub const TAB_SETTINGS: i32 = 3;
pub const TAB_TRIGGER: i32 = 4;
pub const TAB_THEMES: i32 = 5;
pub const TAB_SCHEDULER: i32 = 6;

static ACTIVE_PLUGIN_THREADS: AtomicUsize = AtomicUsize::new(0);

pub fn register_plugin_thread() {
    ACTIVE_PLUGIN_THREADS.fetch_add(1, Ordering::Relaxed);
}

pub fn unregister_plugin_thread() {
    let _ = ACTIVE_PLUGIN_THREADS.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(v.saturating_sub(1))
    });
}

#[cfg(test)]
pub fn active_plugin_thread_count() -> usize {
    ACTIVE_PLUGIN_THREADS.load(Ordering::Relaxed)
}

pub struct PluginMeta {
    pub id: &'static str,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub icon_kind: i32,
    pub tab_id: Option<i32>,
    pub has_disk_cache: bool,
}

/// Permanent list of official Relay plugins. All start OFF by default.
pub static REGISTRY: &[PluginMeta] = &[
    PluginMeta {
        id: PLUGIN_SCREEN_TRIGGER,
        name_key: "plugin_screen_trigger_name",
        desc_key: "plugin_screen_trigger_desc",
        icon_kind: 0,
        tab_id: Some(TAB_TRIGGER),
        has_disk_cache: false,
    },
    PluginMeta {
        id: PLUGIN_FLOATING_BAR,
        name_key: "plugin_floating_bar_name",
        desc_key: "plugin_floating_bar_desc",
        icon_kind: 1,
        tab_id: None,
        has_disk_cache: false,
    },
    PluginMeta {
        id: PLUGIN_MULTI_SPOT,
        name_key: "plugin_multi_spot_name",
        desc_key: "plugin_multi_spot_desc",
        icon_kind: 2,
        tab_id: None,
        has_disk_cache: false,
    },
    PluginMeta {
        id: PLUGIN_HUMANIZE,
        name_key: "plugin_humanize_name",
        desc_key: "plugin_humanize_desc",
        icon_kind: 3,
        tab_id: None,
        has_disk_cache: false,
    },
    PluginMeta {
        id: PLUGIN_THEMES,
        name_key: "plugin_themes_name",
        desc_key: "plugin_themes_desc",
        icon_kind: 4,
        tab_id: Some(TAB_THEMES),
        has_disk_cache: false,
    },
    PluginMeta {
        id: PLUGIN_SCHEDULER,
        name_key: "plugin_scheduler_name",
        desc_key: "plugin_scheduler_desc",
        icon_kind: 5,
        tab_id: Some(TAB_SCHEDULER),
        has_disk_cache: false,
    },
];

pub fn plugin_status_text(count: usize) -> String {
    if count == 0 {
        i18n::t("plugins_status_none").to_string()
    } else {
        i18n::tf("plugins_status_active", &[&count.to_string()])
    }
}

pub fn format_cache_size(bytes: u64) -> String {
    if bytes == 0 {
        "0 MB".to_string()
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn clean_disk_cache(id: &str) -> Result<u64, String> {
    let dir = crate::storage::plugin_cache_dir(id);
    if !dir.exists() {
        return Ok(0);
    }
    let bytes = crate::storage::dir_size_bytes(&dir);
    std::fs::remove_dir_all(&dir)
        .map_err(|e| i18n::tf("plugins_cache_remove_err", &[&e.to_string()]))?;
    Ok(bytes)
}

fn plugin_tag_label(icon_kind: i32) -> &'static str {
    match icon_kind {
        1 => "plugins_tag_overlay",
        2 | 3 => "plugins_tag_extends_mouse",
        _ => "plugins_tag_adds_tab",
    }
}

pub fn build_plugin_items(cfg: &PluginConfig, query: &str) -> Vec<PluginItem> {
    let q = query.trim().to_lowercase();
    REGISTRY
        .iter()
        .filter_map(|meta| {
            let name = i18n::t(meta.name_key);
            let desc = i18n::t(meta.desc_key);
            if !q.is_empty()
                && !name.to_lowercase().contains(&q)
                && !desc.to_lowercase().contains(&q)
                && !meta.id.to_lowercase().contains(&q)
            {
                return None;
            }
            let enabled = cfg.is_enabled(meta.id);
            let mut settings = Vec::new();
            if meta.has_disk_cache {
                let bytes = crate::storage::dir_size_bytes(&crate::storage::plugin_cache_dir(meta.id));
                if bytes > 0 {
                    settings.push(PluginSettingItem {
                        key: "clean_cache".into(),
                        label: i18n::tf("plugins_cache_label", &[&format_cache_size(bytes)]).into(),
                        kind: 1,
                        value: "".into(),
                        placeholder: "".into(),
                        action_label: i18n::t("plugins_clean_cache").into(),
                    });
                }
            }
            let what_key = format!("plugin_{}_detail_what", meta.id);
            let how_key = format!("plugin_{}_detail_how", meta.id);
            Some(PluginItem {
                id: meta.id.into(),
                name: name.into(),
                desc: desc.into(),
                tag_label: i18n::t(plugin_tag_label(meta.icon_kind)).into(),
                detail_what: i18n::t(&what_key).into(),
                detail_how: i18n::t(&how_key).into(),
                tab_id: meta.tab_id.unwrap_or(-1),
                icon_kind: meta.icon_kind,
                enabled,
                installed: false,
                downloading: false,
                settings: ModelRc::new(VecModel::from(settings)),
            })
        })
        .collect()
}

/// Returns the ordered list of visible sidebar tab IDs for the current plugin state.
pub fn visible_tab_ids(cfg: &PluginConfig) -> Vec<i32> {
    let mut tabs = vec![TAB_MOUSE, TAB_MACRO];
    for meta in REGISTRY {
        if let Some(tab_id) = meta.tab_id {
            if cfg.is_enabled(meta.id) {
                tabs.push(tab_id);
            }
        }
    }
    tabs.push(TAB_PLUGINS);
    tabs.push(TAB_SETTINGS);
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plugins_all_listed_and_disabled() {
        let cfg = PluginConfig::default();
        assert_eq!(REGISTRY.len(), 6);
        assert_eq!(cfg.enabled_count(), 0);
        for meta in REGISTRY {
            assert!(!cfg.is_enabled(meta.id));
        }
        assert_eq!(active_plugin_thread_count(), 0);
        let tabs = visible_tab_ids(&cfg);
        assert_eq!(tabs, vec![TAB_MOUSE, TAB_MACRO, TAB_PLUGINS, TAB_SETTINGS]);
    }

    #[test]
    fn enabling_plugin_reveals_tab_and_disabling_hides_it() {
        let mut cfg = PluginConfig::default();
        cfg.set_enabled(PLUGIN_SCREEN_TRIGGER, true);
        assert!(visible_tab_ids(&cfg).contains(&TAB_TRIGGER));
        cfg.set_enabled(PLUGIN_HUMANIZE, true);
        // Humanize has no tab of its own
        assert_eq!(visible_tab_ids(&cfg).len(), 5);
        cfg.set_enabled(PLUGIN_SCREEN_TRIGGER, false);
        assert!(!visible_tab_ids(&cfg).contains(&TAB_TRIGGER));
    }

    #[test]
    fn build_plugin_items_keeps_official_plugins_permanently_listed() {
        let mut cfg = PluginConfig::default();
        let all = build_plugin_items(&cfg, "");
        assert_eq!(all.len(), 6);
        assert!(all.iter().all(|p| !p.enabled));
        cfg.set_enabled(PLUGIN_FLOATING_BAR, true);
        let filtered = build_plugin_items(&cfg, PLUGIN_FLOATING_BAR);
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].enabled);
    }
}
