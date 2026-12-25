//! Built-in optional plugins registry.
//!
//! Intentionally ships empty so Relay carries zero unused feature code or
//! runtime overhead until optional modules are registered here.

use crate::i18n;
use crate::types::PluginConfig;
use crate::PluginItem;

#[allow(dead_code)]
pub struct PluginMeta {
    pub id: &'static str,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub icon_kind: i32,
}

/// Registered built-in plugins (empty by default).
pub static REGISTRY: &[PluginMeta] = &[];

pub fn plugin_status_text(count: usize) -> String {
    if count == 0 {
        i18n::t("plugins_status_none").to_string()
    } else {
        i18n::tf("plugins_status_active", &[&count.to_string()])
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
            Some(PluginItem {
                id: meta.id.into(),
                name: name.into(),
                desc: desc.into(),
                icon_kind: meta.icon_kind,
                enabled: cfg.is_enabled(meta.id),
                settings: Default::default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plugins_empty_and_disabled() {
        let cfg = PluginConfig::default();
        assert_eq!(REGISTRY.len(), 0);
        assert_eq!(cfg.enabled_count(), 0);
        assert!(!cfg.is_enabled("any_future_plugin"));
    }

    #[test]
    fn toggle_plugin_id_round_trips() {
        let mut cfg = PluginConfig::default();
        cfg.set_enabled("sample", true);
        cfg.set_enabled("sample", true);
        assert_eq!(cfg.enabled_count(), 1);
        assert!(cfg.is_enabled("sample"));
        cfg.set_enabled("sample", false);
        assert_eq!(cfg.enabled_count(), 0);
        assert!(!cfg.is_enabled("sample"));
    }

    #[test]
    fn build_plugin_items_empty_registry() {
        let cfg = PluginConfig::default();
        assert!(build_plugin_items(&cfg, "").is_empty());
        assert!(build_plugin_items(&cfg, "pause").is_empty());
    }
}
