//! The `.relay` file format: export, inspect and import.

use crate::data::storage;
use crate::data::types::{AppConfig, MacroDoc, MouseSlot, SchedulerConfig, ThemeConfig};
use crate::system::hash::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const RELAY_FORMAT_TAG: &str = "relay";
pub const RELAY_FORMAT_VERSION: u32 = 3;
pub const MIN_RELAY_FORMAT_VERSION: u32 = 3;
pub const MAX_RELAY_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_BACKUP_SLOTS: usize = 500;
pub const MAX_IMPORT_STEPS: usize = 5_000;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum RelayKind {
    MouseSlot,
    MacroSlot,
    FullBackup,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayEnvelope {
    pub format: String,
    pub format_version: u32,
    pub min_app_version: String,
    pub app_version: String,
    pub kind: RelayKind,
    pub created_unix: u64,
    pub sha256: String,
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullBackupPayload {
    pub mouse_slots: Vec<MouseSlot>,
    pub macro_slots: Vec<MacroDoc>,
    pub config_plugins_enabled: Vec<String>,
    pub theme: ThemeConfig,
    pub scheduler: SchedulerConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAction {
    Replace,
    KeepBoth,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionStatus {
    Ok,
    TooOld { found_version: u32 },
}

#[derive(Clone, Debug)]
pub struct RelayImportPreview {
    pub path: PathBuf,
    pub file_name: String,
    pub kind: RelayKind,
    pub version_status: VersionStatus,
    pub summary: String,
    pub mouse_slots: Vec<MouseSlot>,
    pub macro_slots: Vec<MacroDoc>,
    pub backup: Option<FullBackupPayload>,
    pub conflicts: Vec<String>,
}

/// Recursively sorts JSON object keys with `BTreeMap` and serializes compactly.
pub fn canonical_json_value(v: &serde_json::Value) -> String {
    let mut out = String::new();
    write_canonical(v, &mut out);
    out
}

fn write_canonical(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::Null => out.push_str("null"),
        serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        serde_json::Value::Number(n) => out.push_str(&n.to_string()),
        serde_json::Value::String(s) => {
            out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()));
        }
        serde_json::Value::Array(arr) => {
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        serde_json::Value::Object(map) => {
            let sorted: BTreeMap<&str, &serde_json::Value> =
                map.iter().map(|(k, val)| (k.as_str(), val)).collect();
            out.push('{');
            for (i, (k, val)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_else(|_| "\"\"".to_string()));
                out.push(':');
                write_canonical(val, out);
            }
            out.push('}');
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_envelope(path: &Path, kind: RelayKind, payload: serde_json::Value) -> Result<(), String> {
    let canonical = canonical_json_value(&payload);
    let digest = sha256_hex(canonical.as_bytes())?;
    let envelope = RelayEnvelope {
        format: RELAY_FORMAT_TAG.to_string(),
        format_version: RELAY_FORMAT_VERSION,
        min_app_version: APP_VERSION.to_string(),
        app_version: APP_VERSION.to_string(),
        kind,
        created_unix: now_unix(),
        sha256: digest,
        payload,
    };
    let json = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("Failed to encode .relay file: {e}"))?;
    if json.len() as u64 > MAX_RELAY_FILE_BYTES {
        return Err("Export exceeds the 4 MB .relay file size limit".to_string());
    }
    storage::write_atomic(path, json.as_bytes())
        .map_err(|e| format!("Couldn't save .relay file: {e}"))
}

#[cfg(test)]
pub fn export_mouse_slot(path: &Path, slot: &MouseSlot) -> Result<(), String> {
    let mut copy = slot.clone();
    copy.name = storage::sanitize_name(&copy.name);
    copy.config.slot_name = copy.name.clone();
    copy.config.ensure_multi_spots();
    let payload = serde_json::to_value(&copy)
        .map_err(|e| format!("Failed to serialize mouse slot: {e}"))?;
    write_envelope(path, RelayKind::MouseSlot, payload)
}

#[cfg(test)]
pub fn export_macro_slot(path: &Path, doc: &MacroDoc) -> Result<(), String> {
    let mut copy = doc.clone();
    copy.name = storage::sanitize_name(&copy.name);
    storage::sanitize_macro_doc(&mut copy);
    let payload =
        serde_json::to_value(&copy).map_err(|e| format!("Failed to serialize macro slot: {e}"))?;
    write_envelope(path, RelayKind::MacroSlot, payload)
}

pub fn export_full_backup(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    let mut mouse_slots = Vec::new();
    for name in storage::list_mouse_slots().into_iter().take(MAX_BACKUP_SLOTS) {
        if let Some(mut slot) = storage::load_mouse_slot(&name) {
            slot.name = storage::sanitize_name(&slot.name);
            slot.config.slot_name = slot.name.clone();
            slot.config.ensure_multi_spots();
            mouse_slots.push(slot);
        }
    }

    let mut macro_slots = Vec::new();
    for name in storage::list_named_macros().into_iter().take(MAX_BACKUP_SLOTS) {
        if let Some(mut doc) = storage::load_named_macro(&name) {
            doc.name = storage::sanitize_name(&doc.name);
            storage::sanitize_macro_doc(&mut doc);
            macro_slots.push(doc);
        }
    }

    let backup = FullBackupPayload {
        mouse_slots,
        macro_slots,
        config_plugins_enabled: cfg.plugins.enabled_ids.clone(),
        theme: cfg.theme.clone(),
        scheduler: cfg.scheduler.clone(),
    };
    let payload = serde_json::to_value(&backup)
        .map_err(|e| format!("Failed to serialize full backup: {e}"))?;
    write_envelope(path, RelayKind::FullBackup, payload)
}

fn sanitize_mouse_slot(slot: &mut MouseSlot, fallback_name: Option<&str>) {
    if slot.name.trim().is_empty() || slot.name.eq_ignore_ascii_case("untitled") {
        if let Some(name) = fallback_name {
            slot.name = name.to_string();
        }
    }
    slot.name = storage::sanitize_name(&slot.name);
    slot.config.slot_name = slot.name.clone();
    slot.config.hotkey = Some(slot.hotkey);
    slot.config.cps = slot.config.cps.clamp(crate::data::types::MIN_CPS, 10_000.0);
    slot.config.scroll_amount = slot.config.scroll_amount.clamp(1, 20);
    slot.config.burst_count = slot.config.burst_count.clamp(1, 1_000);
    slot.config.repeat_count = slot.config.repeat_count.clamp(1, 1_000_000);
    slot.config.start_delay_sec = slot.config.start_delay_sec.clamp(0, 60);
    slot.config.speed_cap_cps = slot.config.speed_cap_cps.clamp(1.0, 10_000.0);
    slot.config.multi_spots.truncate(MAX_IMPORT_STEPS);
    slot.config.ensure_multi_spots();
}

fn sanitize_macro_slot(doc: &mut MacroDoc, fallback_name: Option<&str>) {
    if doc.name.trim().is_empty() || doc.name.eq_ignore_ascii_case("untitled") {
        if let Some(name) = fallback_name {
            doc.name = name.to_string();
        }
    }
    doc.name = storage::sanitize_name(&doc.name);
    // Never let an external file hijack global hotkeys or HUD layout.
    doc.hotkeys = None;
    doc.hud = None;
    doc.steps.truncate(MAX_IMPORT_STEPS);
    storage::sanitize_macro_doc(doc);
}

fn has_name_conflict(name: &str, existing: &[String]) -> bool {
    let lower = name.to_lowercase();
    existing.iter().any(|e| e.to_lowercase() == lower)
}

fn file_display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file.relay")
        .to_string()
}

fn file_stem_clean(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.strip_suffix(".relay").unwrap_or(s).to_string())
}

pub fn inspect_relay_file(path: &Path) -> Result<RelayImportPreview, String> {
    let file = fs::File::open(path).map_err(|e| format!("Couldn't open file: {e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_RELAY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Couldn't read file: {e}"))?;
    if bytes.len() as u64 > MAX_RELAY_FILE_BYTES {
        return Err(format!(
            "File is too large (max {} MB)",
            MAX_RELAY_FILE_BYTES / (1024 * 1024)
        ));
    }

    let raw = String::from_utf8(bytes).map_err(|_| "File is not valid UTF-8 JSON".to_string())?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|_| "File is not valid JSON".to_string())?;
    let obj = val
        .as_object()
        .ok_or_else(|| "Invalid .relay file: expected a JSON object".to_string())?;

    let file_name = file_display_name(path);
    let fallback_stem = file_stem_clean(path);

    // Legacy v1/v2 detection: missing `format` field and has `steps` array.
    if !obj.contains_key("format") && obj.get("steps").is_some_and(|s| s.is_array()) {
        let found_version = obj
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(u32::MAX as u64) as u32)
            .unwrap_or(1);
        let mut doc = storage::parse_macro_json(&raw)
            .ok_or_else(|| "Failed to parse legacy macro JSON".to_string())?;
        if doc.steps.is_empty() {
            return Err("Legacy macro file contains no steps".to_string());
        }
        sanitize_macro_slot(&mut doc, fallback_stem.as_deref());

        let existing_macros = storage::list_named_macros();
        let mut conflicts = Vec::new();
        if has_name_conflict(&doc.name, &existing_macros) {
            conflicts.push(doc.name.clone());
        }
        let step_count = doc.steps.len();
        return Ok(RelayImportPreview {
            path: path.to_path_buf(),
            file_name,
            kind: RelayKind::MacroSlot,
            version_status: VersionStatus::TooOld { found_version },
            summary: format!("Macro \"{}\" ({} steps, legacy v{found_version})", doc.name, step_count),
            mouse_slots: Vec::new(),
            macro_slots: vec![doc],
            backup: None,
            conflicts,
        });
    }

    let envelope: RelayEnvelope = serde_json::from_value(val)
        .map_err(|e| format!("Invalid .relay envelope: {e}"))?;

    if envelope.format != RELAY_FORMAT_TAG {
        return Err(format!(
            "Unsupported file format \"{}\" (expected \"{RELAY_FORMAT_TAG}\")",
            envelope.format
        ));
    }
    if envelope.format_version > RELAY_FORMAT_VERSION {
        return Err(format!(
            "File format v{} is newer than supported v{RELAY_FORMAT_VERSION}. Update Relay first.",
            envelope.format_version
        ));
    }

    let canonical = canonical_json_value(&envelope.payload);
    let actual_sha = sha256_hex(canonical.as_bytes())?;
    let expected_sha = envelope.sha256.trim().to_ascii_lowercase();
    if expected_sha.len() != 64 || actual_sha.to_ascii_lowercase() != expected_sha {
        return Err("Checksum mismatch: file is corrupt or tampered".to_string());
    }

    let version_status = if envelope.format_version < MIN_RELAY_FORMAT_VERSION {
        VersionStatus::TooOld {
            found_version: envelope.format_version,
        }
    } else {
        VersionStatus::Ok
    };

    let existing_mouse = storage::list_mouse_slots();
    let existing_macros = storage::list_named_macros();
    let mut conflicts = Vec::new();

    match envelope.kind {
        RelayKind::MouseSlot => {
            let mut slot: MouseSlot = serde_json::from_value(envelope.payload)
                .map_err(|e| format!("Invalid MouseSlot payload: {e}"))?;
            sanitize_mouse_slot(&mut slot, fallback_stem.as_deref());
            if has_name_conflict(&slot.name, &existing_mouse) {
                conflicts.push(slot.name.clone());
            }
            let summary = format!("Mouse slot \"{}\"", slot.name);
            Ok(RelayImportPreview {
                path: path.to_path_buf(),
                file_name,
                kind: RelayKind::MouseSlot,
                version_status,
                summary,
                mouse_slots: vec![slot],
                macro_slots: Vec::new(),
                backup: None,
                conflicts,
            })
        }
        RelayKind::MacroSlot => {
            let mut doc: MacroDoc = serde_json::from_value(envelope.payload)
                .map_err(|e| format!("Invalid MacroSlot payload: {e}"))?;
            sanitize_macro_slot(&mut doc, fallback_stem.as_deref());
            if has_name_conflict(&doc.name, &existing_macros) {
                conflicts.push(doc.name.clone());
            }
            let summary = format!("Macro \"{}\" ({} steps)", doc.name, doc.steps.len());
            Ok(RelayImportPreview {
                path: path.to_path_buf(),
                file_name,
                kind: RelayKind::MacroSlot,
                version_status,
                summary,
                mouse_slots: Vec::new(),
                macro_slots: vec![doc],
                backup: None,
                conflicts,
            })
        }
        RelayKind::FullBackup => {
            let mut backup: FullBackupPayload = serde_json::from_value(envelope.payload)
                .map_err(|e| format!("Invalid FullBackup payload: {e}"))?;
            backup.mouse_slots.truncate(MAX_BACKUP_SLOTS);
            backup.macro_slots.truncate(MAX_BACKUP_SLOTS);
            // Strip arbitrary local/UNC media paths from imported backups.
            backup.theme.bg_media_path.clear();
            backup.theme.bg_dim = backup.theme.bg_dim.clamp(0, 80);
            backup.theme.bg_zoom = backup.theme.bg_zoom.clamp(50, 300);
            backup.theme.bg_pan_x = backup.theme.bg_pan_x.clamp(-100, 100);
            backup.theme.bg_pan_y = backup.theme.bg_pan_y.clamp(-100, 100);
            backup.scheduler.items.truncate(MAX_BACKUP_SLOTS);
            for item in &mut backup.scheduler.items {
                item.clock_hour = item.clock_hour.min(23);
                item.clock_min = item.clock_min.min(59);
                item.countdown_sec = item.countdown_sec.clamp(1, 86_400 * 7);
                item.label = item.label.trim().chars().take(60).collect();
            }
            for slot in &mut backup.mouse_slots {
                sanitize_mouse_slot(slot, None);
                if has_name_conflict(&slot.name, &existing_mouse) {
                    conflicts.push(slot.name.clone());
                }
            }
            for doc in &mut backup.macro_slots {
                sanitize_macro_slot(doc, None);
                if has_name_conflict(&doc.name, &existing_macros) {
                    conflicts.push(doc.name.clone());
                }
            }
            let mouse_count = backup.mouse_slots.len();
            let macro_count = backup.macro_slots.len();
            let summary = format!(
                "Full backup ({mouse_count} mouse, {macro_count} macro slots)"
            );
            Ok(RelayImportPreview {
                path: path.to_path_buf(),
                file_name,
                kind: RelayKind::FullBackup,
                version_status,
                summary,
                mouse_slots: backup.mouse_slots.clone(),
                macro_slots: backup.macro_slots.clone(),
                backup: Some(backup),
                conflicts,
            })
        }
    }
}

pub fn apply_relay_import(
    preview: &RelayImportPreview,
    conflict_action: ConflictAction,
    allow_upgrade_old: bool,
) -> Result<usize, String> {
    if let VersionStatus::TooOld { found_version } = preview.version_status {
        if !allow_upgrade_old {
            return Err(format!(
                "File uses older format v{found_version}. Confirm upgrade to import."
            ));
        }
    }

    let mut existing_mouse = storage::list_mouse_slots();
    let mut existing_macros = storage::list_named_macros();
    let mut imported = 0usize;

    let mouse_list: &[MouseSlot] = if let Some(backup) = &preview.backup {
        &backup.mouse_slots
    } else {
        &preview.mouse_slots
    };
    let macro_list: &[MacroDoc] = if let Some(backup) = &preview.backup {
        &backup.macro_slots
    } else {
        &preview.macro_slots
    };

    for slot in mouse_list.iter().take(MAX_BACKUP_SLOTS) {
        let mut copy = slot.clone();
        sanitize_mouse_slot(&mut copy, None);
        let conflict = has_name_conflict(&copy.name, &existing_mouse);
        let target_name = if conflict {
            match conflict_action {
                ConflictAction::Replace => copy.name.clone(),
                ConflictAction::KeepBoth => storage::unique_mouse_name(&copy.name, &existing_mouse),
                ConflictAction::Skip => continue,
            }
        } else {
            copy.name.clone()
        };
        let saved = storage::try_save_mouse_slot(&target_name, &copy)?;
        if !has_name_conflict(&saved, &existing_mouse) {
            existing_mouse.push(saved);
        }
        imported += 1;
    }

    for doc in macro_list.iter().take(MAX_BACKUP_SLOTS) {
        let mut copy = doc.clone();
        sanitize_macro_slot(&mut copy, None);
        let conflict = has_name_conflict(&copy.name, &existing_macros);
        let target_name = if conflict {
            match conflict_action {
                ConflictAction::Replace => copy.name.clone(),
                ConflictAction::KeepBoth => storage::unique_macro_name(&copy.name, &existing_macros),
                ConflictAction::Skip => continue,
            }
        } else {
            copy.name.clone()
        };
        let saved = storage::try_save_named_macro(&target_name, &copy)?;
        if !has_name_conflict(&saved, &existing_macros) {
            existing_macros.push(saved);
        }
        imported += 1;
    }

    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::types::MacroStep;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_path(label: &str) -> PathBuf {
        let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "relay-file-test-{}-{n}-{label}.relay",
            std::process::id()
        ))
    }

    struct SlotGuard {
        mouse: Vec<String>,
        macros: Vec<String>,
        files: Vec<PathBuf>,
    }

    impl SlotGuard {
        fn new() -> Self {
            Self {
                mouse: Vec::new(),
                macros: Vec::new(),
                files: Vec::new(),
            }
        }
    }

    impl Drop for SlotGuard {
        fn drop(&mut self) {
            for m in &self.mouse {
                storage::delete_mouse_slot(m);
            }
            for m in &self.macros {
                storage::delete_named_macro(m);
            }
            for f in &self.files {
                let _ = fs::remove_file(f);
            }
        }
    }

    fn unique_slot_name(prefix: &str) -> String {
        let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("_relaytest_{prefix}_{}_{n}", std::process::id())
    }

    fn sample_macro(name: &str) -> MacroDoc {
        let mut doc = MacroDoc::default();
        doc.name = name.to_string();
        doc.steps.push(MacroStep {
            step_type: 2,
            enabled: true,
            vk_code: 0x41,
            ..Default::default()
        });
        doc
    }

    fn sample_mouse(name: &str, cps: f64) -> MouseSlot {
        let mut slot = MouseSlot::default();
        slot.name = name.to_string();
        slot.config.cps = cps;
        slot
    }

    #[test]
    fn canonical_json_sorts_keys_recursively() {
        let a: serde_json::Value =
            serde_json::from_str(r#"{"b":1,"a":{"z":true,"y":[3,2,1]}}"#).unwrap();
        let b: serde_json::Value =
            serde_json::from_str(r#"{"a":{"y":[3,2,1],"z":true},"b":1}"#).unwrap();
        assert_eq!(canonical_json_value(&a), canonical_json_value(&b));
    }

    #[test]
    fn round_trip_mouse_macro_and_full_backup() {
        let mut g = SlotGuard::new();

        let mouse_name = unique_slot_name("mouse");
        let mouse_path = temp_path("mouse");
        g.files.push(mouse_path.clone());
        let mouse = sample_mouse(&mouse_name, 25.5);
        export_mouse_slot(&mouse_path, &mouse).unwrap();
        let preview = inspect_relay_file(&mouse_path).unwrap();
        assert_eq!(preview.kind, RelayKind::MouseSlot);
        assert_eq!(preview.version_status, VersionStatus::Ok);
        assert_eq!(preview.mouse_slots.len(), 1);
        assert_eq!(preview.mouse_slots[0].name, mouse_name);
        assert_eq!(preview.mouse_slots[0].config.cps, 25.5);

        let macro_name = unique_slot_name("macro");
        let macro_path = temp_path("macro");
        g.files.push(macro_path.clone());
        let mac = sample_macro(&macro_name);
        export_macro_slot(&macro_path, &mac).unwrap();
        let preview = inspect_relay_file(&macro_path).unwrap();
        assert_eq!(preview.kind, RelayKind::MacroSlot);
        assert_eq!(preview.version_status, VersionStatus::Ok);
        assert_eq!(preview.macro_slots.len(), 1);
        assert_eq!(preview.macro_slots[0].name, macro_name);
        assert_eq!(preview.macro_slots[0].steps.len(), 1);

        let mut cfg = AppConfig::default();
        cfg.plugins.set_enabled("themes", true);
        cfg.theme.active_id = "midnight".to_string();
        let backup_path = temp_path("backup");
        g.files.push(backup_path.clone());
        export_full_backup(&backup_path, &cfg).unwrap();
        let preview = inspect_relay_file(&backup_path).unwrap();
        assert_eq!(preview.kind, RelayKind::FullBackup);
        assert_eq!(preview.version_status, VersionStatus::Ok);
        let backup = preview.backup.expect("full backup payload expected");
        assert_eq!(backup.config_plugins_enabled, vec!["themes".to_string()]);
        assert_eq!(backup.theme.active_id, "midnight");
    }

    #[test]
    fn tamper_corrupt_oversize_and_future_version_are_rejected() {
        let mut g = SlotGuard::new();
        let path = temp_path("tamper");
        g.files.push(path.clone());
        export_macro_slot(&path, &sample_macro(&unique_slot_name("tamper"))).unwrap();

        // 1-byte tamper in payload
        let raw = fs::read_to_string(&path).unwrap();
        let tampered = raw.replacen("true", "false", 1);
        assert_ne!(raw, tampered);
        fs::write(&path, tampered).unwrap();
        let err = inspect_relay_file(&path).unwrap_err();
        assert!(err.contains("Checksum mismatch"), "unexpected err: {err}");

        // Corrupt JSON
        fs::write(&path, "{not valid json").unwrap();
        assert!(inspect_relay_file(&path).is_err());

        // Oversized file
        let big = vec![b' '; (MAX_RELAY_FILE_BYTES + 1) as usize];
        fs::write(&path, big).unwrap();
        assert!(inspect_relay_file(&path).is_err());

        // Future version
        let payload = serde_json::json!({ "name": "future", "steps": [] });
        let sha = sha256_hex(canonical_json_value(&payload).as_bytes()).unwrap();
        let env = RelayEnvelope {
            format: RELAY_FORMAT_TAG.to_string(),
            format_version: RELAY_FORMAT_VERSION + 1,
            min_app_version: "99.0.0".to_string(),
            app_version: "99.0.0".to_string(),
            kind: RelayKind::MacroSlot,
            created_unix: 0,
            sha256: sha,
            payload,
        };
        fs::write(&path, serde_json::to_string(&env).unwrap()).unwrap();
        let err = inspect_relay_file(&path).unwrap_err();
        assert!(err.contains("newer"), "unexpected err: {err}");
    }

    #[test]
    fn legacy_v1_warns_too_old_and_upgrades_when_allowed() {
        let mut g = SlotGuard::new();
        let name = unique_slot_name("legacy");
        g.macros.push(name.clone());
        let path = temp_path("legacy");
        g.files.push(path.clone());
        let legacy = format!(
            r#"{{"name":"{name}","steps":[{{"type":7,"delayMs":50,"vkCode":65,"modifiers":0}}]}}"#
        );
        fs::write(&path, legacy).unwrap();

        let preview = inspect_relay_file(&path).unwrap();
        assert_eq!(preview.kind, RelayKind::MacroSlot);
        assert_eq!(preview.version_status, VersionStatus::TooOld { found_version: 1 });
        assert!(apply_relay_import(&preview, ConflictAction::Replace, false).is_err());
        let count = apply_relay_import(&preview, ConflictAction::Replace, true).unwrap();
        assert_eq!(count, 1);
        assert!(storage::load_named_macro(&name).is_some());
    }

    #[test]
    fn conflict_actions_replace_keep_both_and_skip() {
        let mut g = SlotGuard::new();
        let base_name = unique_slot_name("conflict");
        g.mouse.push(base_name.clone());
        g.mouse.push(format!("{base_name} 2"));

        let initial = sample_mouse(&base_name, 10.0);
        storage::try_save_mouse_slot(&base_name, &initial).unwrap();

        let path = temp_path("conflict");
        g.files.push(path.clone());
        export_mouse_slot(&path, &sample_mouse(&base_name, 42.0)).unwrap();

        let preview = inspect_relay_file(&path).unwrap();
        assert_eq!(preview.conflicts, vec![base_name.clone()]);

        // Skip keeps original unchanged and imports 0.
        let skipped = apply_relay_import(&preview, ConflictAction::Skip, false).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(storage::load_mouse_slot(&base_name).unwrap().config.cps, 10.0);

        // KeepBoth creates a new slot without overwriting original.
        let kept = apply_relay_import(&preview, ConflictAction::KeepBoth, false).unwrap();
        assert_eq!(kept, 1);
        assert_eq!(storage::load_mouse_slot(&base_name).unwrap().config.cps, 10.0);
        assert_eq!(
            storage::load_mouse_slot(&format!("{base_name} 2"))
                .unwrap()
                .config
                .cps,
            42.0
        );

        // Replace overwrites the original slot.
        let replaced = apply_relay_import(&preview, ConflictAction::Replace, false).unwrap();
        assert_eq!(replaced, 1);
        assert_eq!(storage::load_mouse_slot(&base_name).unwrap().config.cps, 42.0);
    }

    #[test]
    fn full_backup_import_strips_bg_media_and_clamps_fields() {
        let mut g = SlotGuard::new();
        let path = temp_path("backup_clamp");
        g.files.push(path.clone());

        let mut mouse = sample_mouse(&unique_slot_name("clamp_m"), 50_000.0);
        mouse.config.scroll_amount = 999;
        mouse.config.burst_count = 0;
        mouse.config.repeat_count = 5_000_000;
        mouse.config.start_delay_sec = 999;
        mouse.config.speed_cap_cps = 0.0;

        let mut theme = ThemeConfig::default();
        theme.bg_media_path = r"\\evil\share\x.png".to_string();
        theme.bg_dim = 250;
        theme.bg_zoom = 999;
        theme.bg_pan_x = -500;
        theme.bg_pan_y = 500;

        let mut scheduler = SchedulerConfig::default();
        scheduler.items.push(crate::data::types::ScheduleItem {
            label: format!("  {}  ", "x".repeat(80)),
            clock_hour: 99,
            clock_min: 99,
            countdown_sec: 0,
            ..Default::default()
        });

        let backup = FullBackupPayload {
            mouse_slots: vec![mouse],
            macro_slots: Vec::new(),
            config_plugins_enabled: Vec::new(),
            theme,
            scheduler,
        };
        let payload = serde_json::to_value(&backup).unwrap();
        write_envelope(&path, RelayKind::FullBackup, payload).unwrap();

        let preview = inspect_relay_file(&path).unwrap();
        assert_eq!(preview.kind, RelayKind::FullBackup);
        let imported = preview.backup.expect("backup payload expected");

        assert_eq!(imported.theme.bg_media_path, "");
        assert_eq!(imported.theme.bg_dim, 80);
        assert_eq!(imported.theme.bg_zoom, 300);
        assert_eq!(imported.theme.bg_pan_x, -100);
        assert_eq!(imported.theme.bg_pan_y, 100);

        let m = &imported.mouse_slots[0].config;
        assert_eq!(m.cps, 10_000.0);
        assert_eq!(m.scroll_amount, 20);
        assert_eq!(m.burst_count, 1);
        assert_eq!(m.repeat_count, 1_000_000);
        assert_eq!(m.start_delay_sec, 60);
        assert_eq!(m.speed_cap_cps, 1.0);

        let item = &imported.scheduler.items[0];
        assert_eq!(item.clock_hour, 23);
        assert_eq!(item.clock_min, 59);
        assert_eq!(item.countdown_sec, 1);
        assert_eq!(item.label.chars().count(), 60);
    }
}
