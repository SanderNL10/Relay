//! Permanent official plugins registry and lifecycle manager.
//!
//! This is only the list: names, texts and tabs. The features themselves are in the DLLs that
//! are built from `plugins/` and downloaded when the user installs them.

pub mod abi;
pub mod catalog;
pub mod floating_bar;
pub mod host;
pub mod scheduler;
pub mod screen_trigger;
pub mod themes;

use crate::i18n;
use crate::data::types::PluginConfig;
use crate::PluginItem;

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

pub struct PluginMeta {
    pub id: &'static str,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub icon_kind: i32,
    pub tab_id: Option<i32>,
}

/// Every official plugin.
pub static REGISTRY: &[PluginMeta] = &[
    PluginMeta {
        id: PLUGIN_SCREEN_TRIGGER,
        name_key: "plugin_screen_trigger_name",
        desc_key: "plugin_screen_trigger_desc",
        icon_kind: 0,
        tab_id: Some(TAB_TRIGGER),
    },
    PluginMeta {
        id: PLUGIN_FLOATING_BAR,
        name_key: "plugin_floating_bar_name",
        desc_key: "plugin_floating_bar_desc",
        icon_kind: 1,
        tab_id: None,
    },
    PluginMeta {
        id: PLUGIN_MULTI_SPOT,
        name_key: "plugin_multi_spot_name",
        desc_key: "plugin_multi_spot_desc",
        icon_kind: 2,
        tab_id: None,
    },
    PluginMeta {
        id: PLUGIN_HUMANIZE,
        name_key: "plugin_humanize_name",
        desc_key: "plugin_humanize_desc",
        icon_kind: 3,
        tab_id: None,
    },
    PluginMeta {
        id: PLUGIN_THEMES,
        name_key: "plugin_themes_name",
        desc_key: "plugin_themes_desc",
        icon_kind: 4,
        tab_id: Some(TAB_THEMES),
    },
    PluginMeta {
        id: PLUGIN_SCHEDULER,
        name_key: "plugin_scheduler_name",
        desc_key: "plugin_scheduler_desc",
        icon_kind: 5,
        tab_id: Some(TAB_SCHEDULER),
    },
];

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Splits a "how to use" text into its sentences, at most three; the last keeps any rest.
fn how_steps(text: &str) -> [String; 3] {
    let marked = text.replace(". ", ".\n").replace('。', "。\n").replace("। ", "।\n");
    let mut steps = marked
        .trim_end()
        .splitn(3, '\n')
        .map(|s| s.trim_end_matches(['.', '。', '।']).replace('\n', " "));
    std::array::from_fn(|_| steps.next().unwrap_or_default())
}

pub fn build_plugin_items(query: &str) -> Vec<PluginItem> {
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
            let what_key = format!("plugin_{}_detail_what", meta.id);
            let [how_1, how_2, how_3] = how_steps(&i18n::t(&format!("plugin_{}_detail_how", meta.id)));
            Some(PluginItem {
                id: meta.id.into(),
                name: name.into(),
                desc: desc.into(),
                detail_what: i18n::t(&what_key).into(),
                how_1: how_1.into(),
                how_2: how_2.into(),
                how_3: how_3.into(),
                tab_id: meta.tab_id.unwrap_or(-1),
                icon_kind: meta.icon_kind,
                ..Default::default()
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
    fn how_to_use_splits_into_steps() {
        assert_eq!(how_steps("Enable it. Pick a scene."), ["Enable it", "Pick a scene", ""]);
        assert_eq!(how_steps("启用。选择场景。"), ["启用", "选择场景", ""]);
        assert_eq!(how_steps("One. Two. Three. Four"), ["One", "Two", "Three. Four"]);
        assert_eq!(how_steps("Pick PNG/v2.0"), ["Pick PNG/v2.0", "", ""]);
    }

    #[test]
    fn default_plugins_all_listed_and_disabled() {
        let cfg = PluginConfig::default();
        assert_eq!(REGISTRY.len(), 6);
        assert_eq!(cfg.enabled_count(), 0);
        for meta in REGISTRY {
            assert!(!cfg.is_enabled(meta.id));
        }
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
    fn build_plugin_items_lists_all_and_searches() {
        assert_eq!(build_plugin_items("").len(), 6);
        assert_eq!(build_plugin_items(PLUGIN_FLOATING_BAR).len(), 1);
        assert_eq!(format_size(300 * 1024), "300 KB");
    }
}
