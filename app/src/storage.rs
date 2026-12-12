use crate::types::{AppConfig, MacroDoc};
use std::fs;
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Relay");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn sanitize_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn load_config() -> AppConfig {
    let path = data_dir().join("config_rs.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) {
    let path = data_dir().join("config_rs.json");
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}

pub fn load_last_macro() -> MacroDoc {
    let path = data_dir().join("last_macro_rs.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_last_macro(doc: &MacroDoc) {
    let path = data_dir().join("last_macro_rs.json");
    if let Ok(json) = serde_json::to_string_pretty(doc) {
        let _ = fs::write(path, json);
    }
}

pub fn save_named_macro(name: &str, doc: &MacroDoc) -> String {
    let safe = sanitize_name(name);
    let dir = data_dir().join("macros");
    let _ = fs::create_dir_all(&dir);
    let mut copy = doc.clone();
    copy.name = safe.clone();
    if let Ok(json) = serde_json::to_string_pretty(&copy) {
        let _ = fs::write(dir.join(format!("{safe}.json")), json);
    }
    safe
}

pub fn load_named_macro(name: &str) -> Option<MacroDoc> {
    let safe = sanitize_name(name);
    let path = data_dir().join("macros").join(format!("{safe}.json"));
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn delete_named_macro(name: &str) {
    let safe = sanitize_name(name);
    let _ = fs::remove_file(data_dir().join("macros").join(format!("{safe}.json")));
}

pub fn list_named_macros() -> Vec<String> {
    list_json_stems(data_dir().join("macros"))
}

fn list_json_stems(dir: PathBuf) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    out.push(stem.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MacroStep;

    #[test]
    fn round_trip_macro_timing_fields() {
        let mut doc = MacroDoc::default();
        doc.playback.default_step_delay_ms = 35;
        doc.playback.default_key_hold_ms = 18;
        doc.playback.loop_delay_ms = 250;
        doc.playback.min_safety_delay_ms = 8;
        doc.steps.push(MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 0x45,
            modifiers: 1,
            hold_ms: 40,
            delay_after_ms: 15,
            repeat_count: 3,
            ..Default::default()
        });
        let json = serde_json::to_string(&doc).unwrap();
        let parsed: MacroDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.playback.default_step_delay_ms, 35);
        assert_eq!(parsed.playback.default_key_hold_ms, 18);
        assert_eq!(parsed.playback.loop_delay_ms, 250);
        assert_eq!(parsed.playback.min_safety_delay_ms, 8);
        assert_eq!(parsed.steps.len(), 1);
        assert_eq!(parsed.steps[0].hold_ms, 40);
        assert_eq!(parsed.steps[0].delay_after_ms, 15);
        assert_eq!(parsed.steps[0].repeat_count, 3);
    }

    #[test]
    fn round_trip_hud_widget_config() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.hud.enabled_count(), 6);
        let default_w = cfg.hud.bar_width();
        cfg.hud.show_clicks = false;
        cfg.hud.show_rec_btn = false;
        cfg.hud.show_play_btn = true;
        assert!(cfg.hud.bar_width() < default_w);

        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.hud, cfg.hud);
    }
}
