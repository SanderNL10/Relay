use crate::types::{AppConfig, MacroDoc, MacroStep};
use std::fs;
use std::path::{Path, PathBuf};

pub const MACRO_SCHEMA_VERSION: u32 = 1;
const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMPORT_STEPS: usize = 5_000;
const MAX_TEXT_CHARS: usize = 4_096;

#[derive(serde::Serialize)]
struct ExportedMacro<'a> {
    schema_version: u32,
    #[serde(flatten)]
    doc: &'a MacroDoc,
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Relay");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn sanitize_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(60)
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn unique_macro_name(base: &str, existing: &[String]) -> String {
    let clean = sanitize_name(base);
    let taken = |cand: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(cand));
    if !taken(&clean) {
        return clean;
    }
    for n in 2..=9999 {
        let cand = format!("{clean} {n}");
        if !taken(&cand) {
            return cand;
        }
    }
    format!("{clean} {}", std::process::id())
}

pub fn export_macro_to_path(path: &Path, doc: &MacroDoc) -> Result<(), String> {
    let payload = ExportedMacro {
        schema_version: MACRO_SCHEMA_VERSION,
        doc,
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to encode macro: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Couldn't save file: {e}"))
}

pub fn import_macro_from_path(path: &Path) -> Result<MacroDoc, String> {
    let meta = fs::metadata(path).map_err(|_| "Couldn't read that file.".to_string())?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err("Macro file is too large (max 2 MB).".to_string());
    }
    let raw = fs::read_to_string(path)
        .map_err(|_| "Couldn't read that file — pick a Relay macro .json file.".to_string())?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| "Couldn't read that file — pick a Relay macro .json file.".to_string())?;
    let obj = val
        .as_object()
        .ok_or_else(|| "Couldn't read that file — pick a Relay macro .json file.".to_string())?;
    if !obj.get("steps").is_some_and(|s| s.is_array()) {
        return Err("That file doesn't look like a Relay macro.".to_string());
    }
    if let Some(sv) = obj.get("schema_version") {
        let ver = sv
            .as_u64()
            .ok_or_else(|| "Invalid macro schema version.".to_string())?;
        if ver > MACRO_SCHEMA_VERSION as u64 {
            return Err(
                "This macro was made in a newer version of Relay — update Relay to import it."
                    .to_string(),
            );
        }
    }
    let mut doc = parse_macro_json(&raw)
        .ok_or_else(|| "Couldn't read that file — pick a Relay macro .json file.".to_string())?;
    if doc.steps.is_empty() {
        return Err("That macro has no steps.".to_string());
    }
    if doc.steps.len() > MAX_IMPORT_STEPS {
        return Err(format!("Macro has too many steps (max {MAX_IMPORT_STEPS})."));
    }

    if doc.name.trim().is_empty() || doc.name.eq_ignore_ascii_case("untitled") {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let trimmed = stem.strip_suffix(".relay").unwrap_or(stem);
            doc.name = trimmed.to_string();
        }
    }
    doc.name = sanitize_name(&doc.name);
    // Never let an external file hijack the user's global hotkeys or HUD layout.
    doc.hotkeys = None;
    doc.hud = None;

    doc.playback.repeat_mode = doc.playback.repeat_mode.min(2);
    doc.playback.loop_count = doc.playback.loop_count.clamp(1, 100_000);
    doc.playback.duration_sec = doc.playback.duration_sec.clamp(1, 86_400);
    if !doc.playback.speed_multiplier.is_finite() {
        doc.playback.speed_multiplier = 1.0;
    }
    doc.playback.speed_multiplier = doc.playback.speed_multiplier.clamp(0.1, 10.0);
    doc.playback.default_step_delay_ms = doc.playback.default_step_delay_ms.min(60_000);
    doc.playback.default_key_hold_ms = doc.playback.default_key_hold_ms.min(5_000);
    doc.playback.loop_delay_ms = doc.playback.loop_delay_ms.min(60_000);
    doc.playback.min_safety_delay_ms = doc.playback.min_safety_delay_ms.min(1_000);

    for step in &mut doc.steps {
        step.step_type = step.step_type.min(4);
        step.button = step.button.min(4);
        if step.step_type == 0 {
            step.delay_ms = step.delay_ms.clamp(1, 60_000);
            step.max_delay_ms = if step.max_delay_ms > step.delay_ms {
                step.max_delay_ms.min(60_000)
            } else {
                0
            };
        } else {
            step.max_delay_ms = 0;
        }
        step.hold_ms = step.hold_ms.min(60_000);
        step.delay_after_ms = step.delay_after_ms.clamp(-1, 60_000);
        step.repeat_count = step.repeat_count.clamp(1, 1000);
        step.text = step.text.chars().take(MAX_TEXT_CHARS).collect();
        step.name = step.name.chars().take(40).collect();
    }
    Ok(doc)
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

/// Parses both current snake_case MacroDoc JSON and legacy v1 camelCase macro files
/// (which used `"type"`, `"delayMs"`, `"vkCode"`, `"scrollDelta"`).
pub fn parse_macro_json(raw: &str) -> Option<MacroDoc> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let is_legacy = val
        .get("steps")
        .and_then(|s| s.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.as_object())
        .map(|obj| obj.contains_key("type") && !obj.contains_key("step_type"))
        .unwrap_or(false);

    if !is_legacy {
        return serde_json::from_value(val).ok();
    }

    let mut doc = MacroDoc::default();
    if let Some(name) = val.get("name").and_then(|v| v.as_str()) {
        doc.name = name.to_string();
    }
    if let Some(arr) = val.get("steps").and_then(|s| s.as_array()) {
        for item in arr {
            let t = item.get("type").and_then(|v| v.as_u64()).unwrap_or(99);
            let delay_ms = item.get("delayMs").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
            let x = item.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y = item.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let button = item.get("button").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
            let scroll = item
                .get("scrollDelta")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let vk = item.get("vkCode").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let mods = item.get("modifiers").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let text = item
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let mapped = match t {
                0 => {
                    // Coalesce consecutive waits left after stripping MouseMove / KeyUp noise
                    if let Some(prev) = doc.steps.last_mut() {
                        if prev.step_type == 0 {
                            prev.delay_ms = prev.delay_ms.saturating_add(delay_ms).min(60_000);
                            continue;
                        }
                    }
                    Some(MacroStep {
                        step_type: 0,
                        enabled: true,
                        delay_ms: delay_ms.min(60_000),
                        ..Default::default()
                    })
                }
                1 | 2 => Some(MacroStep {
                    step_type: 1,
                    enabled: true,
                    button,
                    x,
                    y,
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                }),
                5 => Some(MacroStep {
                    step_type: 4,
                    enabled: true,
                    scroll_delta: scroll,
                    x,
                    y,
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                }),
                6 | 7 if vk != 0 => Some(MacroStep {
                    step_type: 2,
                    enabled: true,
                    vk_code: vk,
                    modifiers: mods,
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                }),
                9 => Some(MacroStep {
                    step_type: 3,
                    enabled: true,
                    text,
                    delay_after_ms: -1,
                    repeat_count: 1,
                    ..Default::default()
                }),
                _ => None, // Skip legacy MouseUp (3), MouseMove (4), KeyUp (8)
            };
            if let Some(step) = mapped {
                doc.steps.push(step);
            }
        }
    }
    Some(doc)
}

#[allow(dead_code)]
pub fn load_last_macro() -> MacroDoc {
    let path = data_dir().join("last_macro_rs.json");
    let doc = fs::read_to_string(path)
        .ok()
        .and_then(|s| parse_macro_json(&s))
        .unwrap_or_default();
    // Self-heal if last_macro_rs.json was previously corrupted by pre-fix legacy load (all default Key A)
    let all_default_a = doc.steps.len() >= 2
        && doc
            .steps
            .iter()
            .all(|s| s.step_type == 2 && s.vk_code == 0x41 && s.modifiers == 0);
    if all_default_a && !doc.name.is_empty() && doc.name != "Untitled" {
        if let Some(recovered) = load_named_macro(&doc.name) {
            save_last_macro(&recovered);
            return recovered;
        }
    }
    doc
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
        .and_then(|s| parse_macro_json(&s))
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
        cfg.hud.pos_x = 480;
        cfg.hud.pos_y = 64;
        assert!(cfg.hud.bar_width() < default_w);

        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.hud, cfg.hud);
        assert_eq!(parsed.hud.pos_x, 480);
        assert_eq!(parsed.hud.pos_y, 64);
    }

    #[test]
    fn parse_legacy_v1_macro_json_maps_keys_waits_and_clicks() {
        let legacy = r#"{
            "name": "old police",
            "steps": [
                {"type": 7, "delayMs": 50, "vkCode": 87, "modifiers": 0},
                {"type": 0, "delayMs": 200},
                {"type": 8, "delayMs": 50, "vkCode": 87, "modifiers": 0},
                {"type": 0, "delayMs": 50},
                {"type": 4, "x": 100, "y": 200},
                {"type": 2, "x": 640, "y": 400, "button": 0},
                {"type": 3, "x": 640, "y": 400, "button": 0}
            ]
        }"#;
        let doc = parse_macro_json(legacy).expect("legacy macro should parse");
        assert_eq!(doc.name, "old police");
        assert_eq!(doc.steps.len(), 3); // Key W, coalesced Wait 250ms, Left click (640, 400)
        assert_eq!(doc.steps[0].step_type, 2);
        assert_eq!(doc.steps[0].vk_code, 87);
        assert_eq!(doc.steps[1].step_type, 0);
        assert_eq!(doc.steps[1].delay_ms, 250);
        assert_eq!(doc.steps[2].step_type, 1);
        assert_eq!((doc.steps[2].x, doc.steps[2].y), (640, 400));
    }
}
