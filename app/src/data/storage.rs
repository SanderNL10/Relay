//! Reads and writes settings and macros in the data folder.

use crate::data::types::{AppConfig, MacroDoc, MacroStep};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const MACRO_SCHEMA_VERSION: u32 = 1;
const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_IMPORT_STEPS: usize = 5_000;
const MAX_TEXT_CHARS: usize = 4_096;

/// True while the latest settings save failed; the window polls it.
pub(crate) static SAVE_FAILED: AtomicBool = AtomicBool::new(false);
/// Set when settings were reset or restored from the backup; the window takes it once.
pub(crate) static CONFIG_RECOVERED: AtomicBool = AtomicBool::new(false);
/// A settings file that could be neither read nor copied aside; it must be preserved before saving over it.
static UNPRESERVED: Mutex<Option<PathBuf>> = Mutex::new(None);
const DRAFT_FILE: &str = "macro_draft.json";

#[derive(serde::Serialize)]
struct ExportedMacro<'a> {
    schema_version: u32,
    #[serde(flatten)]
    doc: &'a MacroDoc,
}

#[cfg(test)]
thread_local! {
    static TEST_DATA_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) struct TestDataDirGuard {
    dir: PathBuf,
}

#[cfg(test)]
impl TestDataDirGuard {
    pub(crate) fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "relay_test_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        TEST_DATA_DIR.with(|slot| *slot.borrow_mut() = Some(dir.clone()));
        Self { dir }
    }
}

#[cfg(test)]
impl Drop for TestDataDirGuard {
    fn drop(&mut self) {
        TEST_DATA_DIR.with(|slot| *slot.borrow_mut() = None);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn data_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = TEST_DATA_DIR.with(|slot| slot.borrow().clone()) {
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Relay");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn plugins_dir() -> PathBuf {
    data_dir().join("plugins")
}

pub fn plugin_cache_dir(id: &str) -> PathBuf {
    plugins_dir().join(sanitize_name(id))
}

pub fn mouse_slots_dir() -> PathBuf {
    data_dir().join("mouse")
}

pub fn themes_dir() -> PathBuf {
    data_dir().join("themes")
}

/// Selectively removes Relay data under `dir`. When all 5 flags are true, removes `dir` itself.
pub fn wipe_selected_in_dir(
    dir: &Path,
    wipe_settings: bool,
    wipe_macros: bool,
    wipe_mouse: bool,
    wipe_plugins: bool,
    wipe_themes: bool,
) -> std::io::Result<()> {
    let rm_file = |p: PathBuf| -> std::io::Result<()> {
        match fs::remove_file(p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    };
    let rm_dir = |p: PathBuf| -> std::io::Result<()> {
        match fs::remove_dir_all(p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    };
    if wipe_settings && wipe_macros && wipe_mouse && wipe_plugins && wipe_themes {
        return rm_dir(dir.to_path_buf());
    }
    if wipe_settings {
        rm_file(dir.join("config_rs.json"))?;
        rm_file(dir.join("config_rs.json.bak"))?;
        rm_file(dir.join("config_rs.json.corrupt"))?;
    }
    if wipe_macros {
        rm_dir(dir.join("macros"))?;
        rm_file(dir.join(DRAFT_FILE))?;
    }
    if wipe_mouse {
        rm_dir(dir.join("mouse"))?;
    }
    if wipe_plugins {
        rm_dir(dir.join("plugins"))?;
        rm_file(dir.join("color_template.bin"))?;
    }
    if wipe_themes {
        rm_dir(dir.join("themes"))?;
        rm_file(dir.join("crash.log"))?;
    }
    Ok(())
}

pub fn wipe_selected_data(
    wipe_settings: bool,
    wipe_macros: bool,
    wipe_mouse: bool,
    wipe_plugins: bool,
    wipe_themes: bool,
) -> std::io::Result<()> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    wipe_selected_in_dir(
        &base.join("Relay"),
        wipe_settings,
        wipe_macros,
        wipe_mouse,
        wipe_plugins,
        wipe_themes,
    )
}

/// Writes bytes to a sibling temp file, then renames it over `path` so a crash
/// or power loss mid-write never leaves a truncated file behind.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("relay");
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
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
    } else if is_reserved_device_name(trimmed) {
        format!("{trimmed}_")
    } else {
        trimmed.to_string()
    }
}

pub fn unique_macro_name(base: &str, existing: &[String]) -> String {
    let clean = sanitize_name(base);
    // NTFS is case-insensitive for Unicode, so "ä" and "Ä" are the same file.
    let taken = |cand: &str| {
        let lower = cand.to_lowercase();
        existing.iter().any(|e| e.to_lowercase() == lower)
    };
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
    write_atomic(path, json.as_bytes()).map_err(|e| format!("Couldn't save file: {e}"))
}

pub(crate) fn sanitize_macro_doc(doc: &mut MacroDoc) {
    doc.steps.truncate(MAX_IMPORT_STEPS);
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
        step.step_type = step.step_type.min(5);
        step.button = step.button.min(4);
        step.vk_code = step.vk_code.min(0xFF);
        step.modifiers &= 0x7;
        if step.step_type != 1 {
            step.drag_to = None;
        }
        step.scroll_delta = step.scroll_delta.clamp(-12_000, 12_000);
        if step.step_type == 2 && step.vk_code == 0 {
            step.enabled = false;
        }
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
        step.wait_screen_mode = step.wait_screen_mode.min(1);
        step.wait_screen_text = step.wait_screen_text.chars().take(256).collect();
        step.wait_screen_timeout_ms = step.wait_screen_timeout_ms.clamp(500, 300_000);
    }
}

pub fn import_macro_from_path(path: &Path) -> Result<MacroDoc, String> {
    let file = fs::File::open(path).map_err(|_| crate::i18n::t("storage_err_read").to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_IMPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| crate::i18n::t("storage_err_read").to_string())?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(crate::i18n::t("storage_err_too_large").to_string());
    }
    let raw = String::from_utf8(bytes)
        .map_err(|_| crate::i18n::t("storage_err_pick_json").to_string())?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| crate::i18n::t("storage_err_pick_json").to_string())?;
    let obj = val
        .as_object()
        .ok_or_else(|| crate::i18n::t("storage_err_pick_json").to_string())?;
    if !obj.get("steps").is_some_and(|s| s.is_array()) {
        return Err(crate::i18n::t("storage_err_not_macro").to_string());
    }
    if let Some(sv) = obj.get("schema_version") {
        let ver = sv
            .as_u64()
            .ok_or_else(|| crate::i18n::t("storage_err_bad_schema").to_string())?;
        if ver > MACRO_SCHEMA_VERSION as u64 {
            return Err(crate::i18n::t("storage_err_newer").to_string());
        }
    }
    let mut doc = parse_macro_value(val)
        .ok_or_else(|| crate::i18n::t("storage_err_pick_json").to_string())?;
    if doc.steps.is_empty() {
        return Err(crate::i18n::t("storage_err_no_steps").to_string());
    }
    if doc.steps.len() > MAX_IMPORT_STEPS {
        return Err(crate::i18n::tf(
            "storage_err_too_many_steps",
            &[&MAX_IMPORT_STEPS.to_string()],
        ));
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

    sanitize_macro_doc(&mut doc);
    Ok(doc)
}

pub fn load_config() -> AppConfig {
    load_config_from_dir(&data_dir())
}

fn read_retrying(path: &Path) -> std::io::Result<String> {
    let mut result = fs::read_to_string(path);
    // Antivirus or sync tools can hold the file for a moment.
    for _ in 0..3 {
        match &result {
            Err(e) if !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                result = fs::read_to_string(path);
            }
            _ => break,
        }
    }
    result
}

/// `Ok(None)` means the file does not exist, `Err` that it cannot be read or parsed.
fn read_config(path: &Path) -> Result<Option<AppConfig>, ()> {
    match read_retrying(path) {
        Ok(s) => serde_json::from_str(&s).map(Some).map_err(|_| ()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

fn load_config_from_dir(dir: &Path) -> AppConfig {
    let path = dir.join("config_rs.json");
    let primary = read_config(&path);
    let mut cfg = match primary {
        Ok(Some(cfg)) => cfg,
        _ => {
            let primary_broken = primary.is_err();
            if primary_broken && fs::copy(&path, dir.join("config_rs.json.corrupt")).is_err() {
                *UNPRESERVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.clone());
            }
            let backup = read_config(&dir.join("config_rs.json.bak"));
            // Both files absent is a first run, not a recovery.
            if primary_broken || !matches!(backup, Ok(None)) {
                CONFIG_RECOVERED.store(true, Ordering::Relaxed);
            }
            backup.ok().flatten().unwrap_or_default()
        }
    };
    cfg.plugins
        .enabled_ids
        .retain(|id| crate::plugins::REGISTRY.iter().any(|m| m.id == id));
    cfg
}

pub fn save_config(cfg: &AppConfig) {
    save_config_to_dir(&data_dir(), cfg);
}

fn save_config_to_dir(dir: &Path, cfg: &AppConfig) {
    let path = dir.join("config_rs.json");
    {
        let mut unread = UNPRESERVED.lock().unwrap_or_else(|e| e.into_inner());
        if unread.as_deref() == Some(path.as_path()) {
            // Never overwrite settings that were not read and have no copy yet.
            if path.exists() && fs::copy(&path, dir.join("config_rs.json.corrupt")).is_err() {
                SAVE_FAILED.store(true, Ordering::Relaxed);
                return;
            }
            *unread = None;
        }
    }
    let saved = serde_json::to_string_pretty(cfg).is_ok_and(|json| {
        let ok = write_atomic(&path, json.as_bytes()).is_ok();
        if ok {
            // Keep a last-known-good copy in case the main file is later damaged.
            let _ = write_atomic(&dir.join("config_rs.json.bak"), json.as_bytes());
        }
        ok
    });
    SAVE_FAILED.store(!saved, Ordering::Relaxed);
}

/// Keeps the unsaved macro for the next start, or removes the draft when there is nothing unsaved.
pub(crate) fn save_draft(doc: Option<&MacroDoc>) {
    let path = data_dir().join(DRAFT_FILE);
    match doc {
        Some(doc) => {
            if let Ok(json) = serde_json::to_string_pretty(doc) {
                let _ = write_atomic(&path, json.as_bytes());
            }
        }
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

/// The macro left unsaved at the last quit; a damaged draft is ignored.
pub(crate) fn load_draft() -> Option<MacroDoc> {
    let raw = read_retrying(&data_dir().join(DRAFT_FILE)).ok()?;
    let mut doc = parse_macro_json(&raw)?;
    doc.hotkeys = None;
    doc.hud = None;
    sanitize_macro_doc(&mut doc);
    Some(doc)
}

/// Parses both current snake_case MacroDoc JSON and legacy v1 camelCase macro files
/// (which used `"type"`, `"delayMs"`, `"vkCode"`, `"scrollDelta"`).
pub fn parse_macro_json(raw: &str) -> Option<MacroDoc> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    parse_macro_value(val)
}

fn parse_macro_value(val: serde_json::Value) -> Option<MacroDoc> {
    let is_legacy = val
        .get("steps")
        .and_then(|s| s.as_array())
        .is_some_and(|arr| {
            arr.iter().any(|s| {
                s.as_object()
                    .is_some_and(|o| o.contains_key("type") && !o.contains_key("step_type"))
            })
        });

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
            let clamp_i32 = |v: i64| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            let delay_ms = item
                .get("delayMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .min(60_000) as u32;
            let x = clamp_i32(item.get("x").and_then(|v| v.as_i64()).unwrap_or(0));
            let y = clamp_i32(item.get("y").and_then(|v| v.as_i64()).unwrap_or(0));
            let button = item.get("button").and_then(|v| v.as_u64()).unwrap_or(0).min(2) as u8;
            let scroll = clamp_i32(item.get("scrollDelta").and_then(|v| v.as_i64()).unwrap_or(0));
            let vk = item.get("vkCode").and_then(|v| v.as_u64()).unwrap_or(0).min(0xFF) as u32;
            let mods = (item.get("modifiers").and_then(|v| v.as_u64()).unwrap_or(0) as u32) & 0x7;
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

pub fn try_save_named_macro(name: &str, doc: &MacroDoc) -> Result<String, String> {
    let safe = sanitize_name(name);
    let dir = data_dir().join("macros");
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create macro folder: {e}"))?;
    let mut copy = doc.clone();
    copy.name = safe.clone();
    let json = serde_json::to_string_pretty(&copy)
        .map_err(|e| format!("Failed to encode macro: {e}"))?;
    write_atomic(&dir.join(format!("{safe}.json")), json.as_bytes())
        .map_err(|e| format!("Couldn't save \"{safe}\": {e}"))?;
    Ok(safe)
}

pub fn load_named_macro(name: &str) -> Option<MacroDoc> {
    let safe = sanitize_name(name);
    let path = data_dir().join("macros").join(format!("{safe}.json"));
    let mut doc = fs::read_to_string(path)
        .ok()
        .and_then(|s| parse_macro_json(&s))?;
    sanitize_macro_doc(&mut doc);
    Some(doc)
}

pub fn delete_named_macro(name: &str) {
    let safe = sanitize_name(name);
    let _ = fs::remove_file(data_dir().join("macros").join(format!("{safe}.json")));
}

pub fn list_named_macros() -> Vec<String> {
    list_json_stems(data_dir().join("macros"))
}

pub fn unique_mouse_name(base: &str, existing: &[String]) -> String {
    unique_macro_name(base, existing)
}

pub fn try_save_mouse_slot(name: &str, slot: &crate::data::types::MouseSlot) -> Result<String, String> {
    let safe = sanitize_name(name);
    let dir = mouse_slots_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create mouse folder: {e}"))?;
    let mut copy = slot.clone();
    copy.name = safe.clone();
    copy.config.slot_name = safe.clone();
    copy.config.hotkey = Some(copy.hotkey);
    let json = serde_json::to_string_pretty(&copy)
        .map_err(|e| format!("Failed to encode mouse slot: {e}"))?;
    write_atomic(&dir.join(format!("{safe}.json")), json.as_bytes())
        .map_err(|e| format!("Couldn't save \"{safe}\": {e}"))?;
    Ok(safe)
}

pub fn load_mouse_slot(name: &str) -> Option<crate::data::types::MouseSlot> {
    let safe = sanitize_name(name);
    let path = mouse_slots_dir().join(format!("{safe}.json"));
    let mut slot: crate::data::types::MouseSlot = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())?;
    slot.config.ensure_multi_spots();
    Some(slot)
}

#[cfg(test)]
pub fn delete_mouse_slot(name: &str) {
    let safe = sanitize_name(name);
    let _ = fs::remove_file(mouse_slots_dir().join(format!("{safe}.json")));
}

pub fn list_mouse_slots() -> Vec<String> {
    list_json_stems(mouse_slots_dir())
}

fn is_reserved_device_name(name: &str) -> bool {
    let upper = name.trim_end_matches([' ', '.']).to_ascii_uppercase();
    let prefix3 = upper.get(..3);
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    match prefix3 {
        Some("COM" | "LPT") => {
            let rest = &upper[3..];
            rest.len() == 1 && matches!(rest.as_bytes()[0], b'1'..=b'9')
        }
        _ => false,
    }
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
    use crate::data::types::MacroStep;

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
    fn reserved_device_names_and_unicode_case_are_handled() {
        assert_eq!(sanitize_name("CON"), "CON_");
        assert_eq!(sanitize_name("nul"), "nul_");
        assert_eq!(sanitize_name("com1"), "com1_");
        assert_eq!(sanitize_name("LPT9"), "LPT9_");
        assert_eq!(sanitize_name("Console"), "Console");
        assert_eq!(sanitize_name("COM10"), "COM10");
        let existing = vec!["Ä".to_string()];
        assert_ne!(unique_macro_name("ä", &existing), "ä");
    }

    #[test]
    fn load_config_falls_back_to_backup_when_primary_is_corrupt() {
        let dir = std::env::temp_dir().join(format!("relay-cfg-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("config_rs.json"), "{broken").unwrap();
        let mut good = AppConfig::default();
        good.clicker.cps = 42.0;
        fs::write(
            dir.join("config_rs.json.bak"),
            serde_json::to_string(&good).unwrap(),
        )
        .unwrap();
        let loaded = load_config_from_dir(&dir);
        assert_eq!(loaded.clicker.cps, 42.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_keeps_a_copy_of_a_broken_file_and_save_reports_failure() {
        let guard = TestDataDirGuard::new("cfg_broken");
        fs::write(guard.dir.join("config_rs.json"), "{broken").unwrap();
        load_config_from_dir(&guard.dir);
        let copy = fs::read_to_string(guard.dir.join("config_rs.json.corrupt")).unwrap();
        assert_eq!(copy, "{broken");

        // A folder that does not exist cannot be written.
        save_config_to_dir(&guard.dir.join("missing"), &AppConfig::default());
        assert!(SAVE_FAILED.load(Ordering::Relaxed));
        save_config_to_dir(&guard.dir, &AppConfig::default());
    }

    #[test]
    fn draft_round_trips_and_a_damaged_one_is_ignored() {
        let guard = TestDataDirGuard::new("draft");
        let mut doc = MacroDoc::default();
        doc.steps.push(MacroStep { step_type: 1, enabled: true, x: 7, ..Default::default() });
        save_draft(Some(&doc));
        assert_eq!(load_draft().unwrap().steps[0].x, 7);
        fs::write(guard.dir.join(DRAFT_FILE), "{broken").unwrap();
        assert!(load_draft().is_none());
        save_draft(None);
        assert!(!guard.dir.join(DRAFT_FILE).exists());
    }

    #[test]
    fn wipe_selected_in_dir_respects_individual_and_full_flags() {
        let dir = std::env::temp_dir().join(format!("relay_wipe_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("macros")).unwrap();
        fs::create_dir_all(dir.join("mouse")).unwrap();
        fs::create_dir_all(dir.join("plugins").join("cache_sample")).unwrap();
        fs::create_dir_all(dir.join("themes")).unwrap();
        fs::write(dir.join("config_rs.json"), "{}").unwrap();
        fs::write(dir.join("color_template.bin"), [1u8, 2, 3]).unwrap();
        fs::write(dir.join("crash.log"), "err").unwrap();
        fs::write(dir.join("macros").join("a.json"), "{}").unwrap();

        // Wipe only macros + plugins
        wipe_selected_in_dir(&dir, false, true, false, true, false).unwrap();
        assert!(!dir.join("macros").exists());
        assert!(!dir.join("plugins").exists());
        assert!(!dir.join("color_template.bin").exists());
        assert!(dir.join("config_rs.json").exists());
        assert!(dir.join("mouse").exists());
        assert!(dir.join("themes").exists());

        // Full wipe removes root dir cleanly
        wipe_selected_in_dir(&dir, true, true, true, true, true).unwrap();
        assert!(!dir.exists());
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

    #[test]
    fn sanitize_macro_doc_clamps_bounds_and_disables_zero_vk_key() {
        let mut doc = MacroDoc::default();
        doc.playback.loop_count = 999_999;
        doc.playback.speed_multiplier = 99.0;
        doc.steps.push(MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 9999,
            scroll_delta: 999_999,
            repeat_count: 5_000,
            text: "x".repeat(10_000),
            ..Default::default()
        });
        doc.steps.push(MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 0,
            ..Default::default()
        });
        sanitize_macro_doc(&mut doc);
        assert_eq!(doc.playback.loop_count, 100_000);
        assert_eq!(doc.playback.speed_multiplier, 10.0);
        assert_eq!(doc.steps[0].vk_code, 0xFF);
        assert_eq!(doc.steps[0].scroll_delta, 12_000);
        assert_eq!(doc.steps[0].repeat_count, 1000);
        assert_eq!(doc.steps[0].text.chars().count(), MAX_TEXT_CHARS);
        assert!(!doc.steps[1].enabled);
    }

    #[test]
    fn import_macro_rejects_oversized_file() {
        let path = std::env::temp_dir().join(format!("relay-oversize-{}.json", std::process::id()));
        let oversized = vec![b' '; (MAX_IMPORT_BYTES + 1) as usize];
        fs::write(&path, oversized).unwrap();
        let res = import_macro_from_path(&path);
        let _ = fs::remove_file(&path);
        assert!(res.is_err());
    }

    #[test]
    fn legacy_detection_handles_malformed_first_step() {
        let legacy = r#"{
            "name": "mixed",
            "steps": [
                {"note": "missing type field"},
                {"type": 7, "delayMs": 50, "vkCode": 65, "modifiers": 0}
            ]
        }"#;
        let doc = parse_macro_json(legacy).expect("legacy macro should parse");
        assert_eq!(doc.name, "mixed");
        assert_eq!(doc.steps.len(), 1);
        assert_eq!(doc.steps[0].step_type, 2);
        assert_eq!(doc.steps[0].vk_code, 65);
    }
}
