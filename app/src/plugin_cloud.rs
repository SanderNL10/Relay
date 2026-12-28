//! Cloud `.dll` plugin catalog fetcher, verifier, installer, and local metadata store.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};

use crate::plugin_abi::RELAY_PLUGIN_ABI_VERSION;
use crate::storage;
use crate::updater::{
    is_html_content_type, normalize_sha256, parse_https_url, query_header_string,
    resolve_redirect_url, sha256_file, CURRENT_VERSION,
};

/// Relay 3.0.0 reads `catalog.json`; its plugins use an older interface, so this list is separate.
pub const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/SanderNL10/Relay/main/plugins/catalog-v2.json";

const MAX_REDIRECTS: usize = 5;
const MAX_CATALOG_BYTES: usize = 256 * 1024;
const MAX_DLL_BYTES: u64 = 25 * 1024 * 1024;
const MAX_PLUGIN_ID_LEN: usize = 48;

const ALLOWED_EXACT_HOSTS: &[&str] = &[
    "raw.githubusercontent.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "sourceforge.net",
    "downloads.sourceforge.net",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudAsset {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

fn default_abi_version() -> u32 {
    RELAY_PLUGIN_ABI_VERSION
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudPluginEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "default_abi_version")]
    pub abi_version: u32,
    #[serde(default)]
    pub assets: BTreeMap<String, CloudAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudCatalog {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub plugins: Vec<CloudPluginEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPluginMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    pub abi_version: u32,
    pub arch: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    pub dll_file: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct WinHttpGuard(*mut c_void);
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn is_allowed_plugin_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() || h.contains(['@', ' ', '\t', '\r', '\n', '/', '\\']) {
        return false;
    }
    if ALLOWED_EXACT_HOSTS.iter().any(|allowed| h == *allowed) {
        return true;
    }
    const SF_MIRROR_SUFFIX: &str = ".dl.sourceforge.net";
    if let Some(sub) = h.strip_suffix(SF_MIRROR_SUFFIX) {
        return !sub.is_empty() && !sub.ends_with('.');
    }
    false
}

pub fn is_allowed_plugin_url(url: &str) -> bool {
    let Ok((host, _port, _path)) = parse_https_url(url) else {
        return false;
    };
    is_allowed_plugin_host(&host)
}

pub fn catalog_url() -> String {
    if let Ok(raw) = std::env::var("RELAY_PLUGIN_CATALOG_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && is_allowed_plugin_url(trimmed) {
            return trimmed.to_string();
        }
    }
    DEFAULT_CATALOG_URL.to_string()
}

pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > MAX_PLUGIN_ID_LEN {
        return Err(format!(
            "Plugin ID must be 1..={MAX_PLUGIN_ID_LEN} characters"
        ));
    }
    if id.contains("..") || id.contains('/') || id.contains('\\') {
        return Err("Plugin ID contains forbidden path characters".to_string());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err("Plugin ID may only contain [a-z0-9_-]".to_string());
    }
    Ok(())
}

pub fn plugins_root_dir() -> PathBuf {
    storage::plugins_dir()
}

pub fn current_arch_key() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

pub fn plugin_dir(id: &str) -> Result<PathBuf, String> {
    validate_plugin_id(id)?;
    Ok(plugins_root_dir().join(id))
}

pub fn plugin_dll_path(id: &str) -> Result<PathBuf, String> {
    Ok(plugin_dir(id)?.join(format!("{id}.dll")))
}

fn open_plugin_get_response(
    initial_url: &str,
    accept: Option<&str>,
    timeouts: (i32, i32, i32, i32),
) -> Result<(WinHttpGuard, WinHttpGuard, WinHttpGuard, u64), String> {
    let ua = wide(&format!("Relay-Plugins/{CURRENT_VERSION}"));
    let session = unsafe {
        WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("Offline or unreachable: could not initialize WinHTTP".to_string());
    }
    let sess = WinHttpGuard(session);
    unsafe {
        WinHttpSetTimeouts(sess.0, timeouts.0, timeouts.1, timeouts.2, timeouts.3);
    }

    let verb_w = wide("GET");
    let headers_w = accept.map(|a| wide(&format!("Accept: {a}\r\n")));
    let (hdr_ptr, hdr_len) = match headers_w.as_ref() {
        Some(h) => (h.as_ptr(), (h.len() - 1) as u32),
        None => (ptr::null(), 0),
    };

    let mut current_url = initial_url.to_string();
    for _hop in 0..=MAX_REDIRECTS {
        let (host, port, path) = parse_https_url(&current_url)?;
        if !is_allowed_plugin_host(&host) {
            return Err(format!("Blocked untrusted plugin host: {host}"));
        }

        let host_w = wide(&host);
        let conn_raw = unsafe { WinHttpConnect(sess.0, host_w.as_ptr(), port, 0) };
        if conn_raw.is_null() {
            return Err(format!("Offline or unreachable: could not connect to {host}"));
        }
        let conn = WinHttpGuard(conn_raw);

        let path_w = wide(&path);
        let req_raw = unsafe {
            WinHttpOpenRequest(
                conn.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        if req_raw.is_null() {
            return Err("Offline or unreachable: could not open HTTPS request".to_string());
        }
        let req = WinHttpGuard(req_raw);

        // Enforce manual redirect handling so every hop is re-checked against the host allowlist.
        let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        let policy_ok = unsafe {
            WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &redirect_policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if policy_ok == 0 {
            return Err("Could not configure redirect policy".to_string());
        }

        if unsafe { WinHttpSendRequest(req.0, hdr_ptr, hdr_len, ptr::null(), 0, 0, 0) } == 0 {
            return Err("Offline or unreachable: network request failed".to_string());
        }
        if unsafe { WinHttpReceiveResponse(req.0, ptr::null_mut()) } == 0 {
            return Err("Offline or unreachable: no response from server".to_string());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut status_len,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err("Could not read HTTP status code".to_string());
        }

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_header_string(req.0, WINHTTP_QUERY_LOCATION)
                .ok_or_else(|| "Redirect missing Location header".to_string())?;
            current_url = resolve_redirect_url(&current_url, &location)?;
            continue;
        }
        if status != 200 {
            return Err(format!("Offline or unreachable: server returned HTTP {status}"));
        }

        if let Some(ct) = query_header_string(req.0, WINHTTP_QUERY_CONTENT_TYPE) {
            if is_html_content_type(&ct) {
                return Err("Unexpected HTML response instead of plugin data".to_string());
            }
        }

        let content_len = query_header_string(req.0, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        return Ok((sess, conn, req, content_len));
    }
    Err("Too many redirects while fetching plugin resource".to_string())
}

fn https_get_bytes(url: &str, accept: Option<&str>, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (_sess, _conn, req, total_bytes) =
        open_plugin_get_response(url, accept, (5_000, 6_000, 10_000, 15_000))?;
    let prealloc = (total_bytes as usize).min(max_bytes).min(256 * 1024);
    let mut out = Vec::with_capacity(prealloc);
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
            return Err("Offline or unreachable: failed reading response".to_string());
        }
        if avail == 0 {
            break;
        }
        let chunk_len = (avail as usize).min(64 * 1024);
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err("Catalog response exceeded maximum safe size (256 KB)".to_string());
        }
        let start = out.len();
        out.resize(start + chunk_len, 0);
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                req.0,
                out[start..].as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            )
        } == 0
        {
            return Err("Offline or unreachable: failed reading response body".to_string());
        }
        out.truncate(start + read as usize);
        if read == 0 {
            break;
        }
    }
    Ok(out)
}

pub fn parse_catalog_json(raw: &[u8]) -> Result<CloudCatalog, String> {
    let catalog: CloudCatalog =
        serde_json::from_slice(raw).map_err(|e| format!("Invalid plugin catalog JSON: {e}"))?;
    for entry in &catalog.plugins {
        validate_plugin_id(&entry.id)?;
    }
    Ok(catalog)
}

pub fn fetch_catalog() -> Result<CloudCatalog, String> {
    let url = catalog_url();
    let raw = https_get_bytes(&url, Some("application/json"), MAX_CATALOG_BYTES)?;
    parse_catalog_json(&raw)
}

fn select_asset<'a>(entry: &'a CloudPluginEntry, arch_key: &str) -> Result<&'a CloudAsset, String> {
    entry
        .assets
        .get(arch_key)
        .ok_or_else(|| format!("Plugin '{}' has no build for {arch_key}", entry.id))
}

/// Checks a download against `expected_sha256`; a file that does not match is deleted.
fn verify_download(path: &Path, expected_sha256: &str) -> Result<String, String> {
    let expected = normalize_sha256(expected_sha256)
        .ok_or_else(|| "Plugin asset is missing a valid 64-char hex SHA-256".to_string())?;
    let checked = sha256_file(path).and_then(|actual| {
        if actual == expected {
            Ok(actual)
        } else {
            Err(format!("SHA-256 mismatch (expected {expected}, got {actual})"))
        }
    });
    if checked.is_err() {
        let _ = fs::remove_file(path);
    }
    checked
}

fn staged_path(id: &str) -> Result<PathBuf, String> {
    Ok(plugin_dir(id)?.join(format!("{id}.dll.part")))
}

/// Puts a downloaded plugin in place. The old version must be unloaded first, because Windows
/// locks a DLL that is in use. Settings and the on/off choice of the old version are kept.
pub fn install_staged_plugin(
    mut meta: InstalledPluginMeta,
    previous: Option<&InstalledPluginMeta>,
) -> Result<InstalledPluginMeta, String> {
    let staged = staged_path(&meta.id)?;
    // `rename` replaces the old file in one step, so a failure leaves the old version working.
    fs::rename(&staged, plugin_dll_path(&meta.id)?).map_err(|e| {
        let _ = fs::remove_file(&staged);
        format!("Could not install plugin DLL: {e}")
    })?;
    if let Some(old) = previous {
        meta.settings = old.settings.clone();
        meta.enabled = old.enabled;
    }
    save_installed_meta(&meta)?;
    Ok(meta)
}

/// Throws away a download that is no longer wanted.
pub fn discard_staged_plugin(id: &str) {
    if let Ok(path) = staged_path(id) {
        let _ = fs::remove_file(path);
    }
    if let Ok(dir) = plugin_dir(id) {
        // Only succeeds when the folder is empty, so an installed version is safe.
        let _ = fs::remove_dir(dir);
    }
}

/// Downloads and verifies a plugin next to the installed one, ready for [`install_staged_plugin`].
pub fn download_plugin(entry: &CloudPluginEntry) -> Result<InstalledPluginMeta, String> {
    validate_plugin_id(&entry.id)?;
    if entry.abi_version != RELAY_PLUGIN_ABI_VERSION {
        return Err(format!(
            "Plugin '{}' requires ABI v{}, but Relay supports ABI v{}",
            entry.id, entry.abi_version, RELAY_PLUGIN_ABI_VERSION
        ));
    }
    let arch_key = current_arch_key();
    let asset = select_asset(entry, arch_key)?;
    let expected_sha = normalize_sha256(&asset.sha256)
        .ok_or_else(|| format!("Plugin '{}' is missing a valid 64-char hex SHA-256", entry.id))?;
    if !is_allowed_plugin_url(&asset.url) {
        return Err(format!("Blocked untrusted download URL for '{}'", entry.id));
    }

    let dir = plugin_dir(&entry.id)?;
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create plugin folder: {e}"))?;
    let dll_file = format!("{}.dll", entry.id);
    let part_path = staged_path(&entry.id)?;
    let _ = fs::remove_file(&part_path);

    let (_sess, _conn, req, content_len) =
        open_plugin_get_response(&asset.url, None, (10_000, 15_000, 30_000, 120_000))?;
    if content_len > MAX_DLL_BYTES {
        return Err("Plugin download exceeded maximum safe size (25 MB)".to_string());
    }
    let mut file =
        fs::File::create(&part_path).map_err(|e| format!("Could not create temp plugin file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];

    let dl_res = (|| -> Result<(), String> {
        loop {
            let mut avail: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
                return Err("Offline or unreachable: failed while downloading plugin".to_string());
            }
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(buf.len());
            if downloaded.saturating_add(chunk_len as u64) > MAX_DLL_BYTES {
                return Err("Plugin download exceeded maximum safe size (25 MB)".to_string());
            }
            let mut read: u32 = 0;
            if unsafe {
                WinHttpReadData(
                    req.0,
                    buf.as_mut_ptr() as *mut c_void,
                    chunk_len as u32,
                    &mut read,
                )
            } == 0
            {
                return Err("Offline or unreachable: failed while reading plugin bytes".to_string());
            }
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read as usize])
                .map_err(|e| format!("Could not write plugin file: {e}"))?;
            downloaded = downloaded.saturating_add(read as u64);
        }
        file.sync_all()
            .map_err(|e| format!("Could not flush plugin file: {e}"))?;
        Ok(())
    })();

    drop(file);
    if let Err(e) = dl_res {
        let _ = fs::remove_file(&part_path);
        return Err(e);
    }

    let verified_sha = verify_download(&part_path, &expected_sha)?;
    Ok(InstalledPluginMeta {
        id: entry.id.clone(),
        name: entry.name.clone(),
        version: entry.version.clone(),
        description: entry.description.clone(),
        author: entry.author.clone(),
        abi_version: entry.abi_version,
        arch: arch_key.to_string(),
        sha256: verified_sha,
        size_bytes: downloaded,
        dll_file,
        enabled: true,
        settings: BTreeMap::new(),
    })
}

pub fn save_installed_meta(meta: &InstalledPluginMeta) -> Result<(), String> {
    let dir = plugin_dir(&meta.id)?;
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create plugin folder: {e}"))?;
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|e| format!("Could not serialize plugin metadata: {e}"))?;
    storage::write_atomic(&dir.join("installed.json"), &json)
        .map_err(|e| format!("Could not save installed.json: {e}"))
}

pub fn list_installed_plugins() -> Vec<InstalledPluginMeta> {
    let root = plugins_root_dir();
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let meta_path = path.join("installed.json");
        let Ok(raw) = fs::read(&meta_path) else {
            continue;
        };
        if let Ok(meta) = serde_json::from_slice::<InstalledPluginMeta>(&raw) {
            if validate_plugin_id(&meta.id).is_ok() {
                out.push(meta);
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn remove_installed_files(id: &str) -> Result<(), String> {
    let dir = plugin_dir(id)?;
    if !dir.exists() {
        return Ok(());
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("Could not remove plugin folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_plugin_id_rules() {
        assert!(validate_plugin_id("anti_afk").is_ok());
        assert!(validate_plugin_id("a-1_b").is_ok());
        assert!(validate_plugin_id(&"a".repeat(48)).is_ok());

        assert!(validate_plugin_id("").is_err());
        assert!(validate_plugin_id(&"a".repeat(49)).is_err());
        assert!(validate_plugin_id("Anti_AFK").is_err());
        assert!(validate_plugin_id("../evil").is_err());
        assert!(validate_plugin_id("a..b").is_err());
        assert!(validate_plugin_id("a/b").is_err());
        assert!(validate_plugin_id("a\\b").is_err());
        assert!(validate_plugin_id("has space").is_err());
    }

    #[test]
    fn host_allowlist_rules() {
        assert!(is_allowed_plugin_host("raw.githubusercontent.com"));
        assert!(is_allowed_plugin_host("github.com"));
        assert!(is_allowed_plugin_host("objects.githubusercontent.com"));
        assert!(is_allowed_plugin_host("release-assets.githubusercontent.com"));
        assert!(is_allowed_plugin_host("sourceforge.net"));
        assert!(is_allowed_plugin_host("downloads.sourceforge.net"));
        assert!(is_allowed_plugin_host("ixpeering.dl.sourceforge.net"));

        assert!(!is_allowed_plugin_host(""));
        assert!(!is_allowed_plugin_host("evil.com"));
        assert!(!is_allowed_plugin_host("dl.sourceforge.net"));
        assert!(!is_allowed_plugin_host(".dl.sourceforge.net"));
        assert!(!is_allowed_plugin_host("github.com.evil.com"));
        assert!(!is_allowed_plugin_host("user@github.com"));
        assert!(!is_allowed_plugin_url("http://github.com/a/b.dll"));
    }

    #[test]
    fn catalog_json_and_arch_selection() {
        let json = r#"{
            "schema_version": 1,
            "plugins": [
                {
                    "id": "anti_afk",
                    "name": "Anti-AFK",
                    "version": "1.0.0",
                    "description": "Keeps PC awake.",
                    "author": "Relay",
                    "abi_version": 1,
                    "assets": {
                        "x64": {
                            "url": "https://github.com/SanderNL10/Relay/releases/download/plugins-v1/relay_anti_afk-x64.dll",
                            "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                            "size_bytes": 12345
                        }
                    }
                }
            ]
        }"#;
        let catalog = parse_catalog_json(json.as_bytes()).expect("valid catalog");
        assert_eq!(catalog.schema_version, 1);
        assert_eq!(catalog.plugins.len(), 1);
        let p = &catalog.plugins[0];
        assert!(select_asset(p, "x64").is_ok());
        assert!(select_asset(p, "arm64").is_err());
    }

    #[test]
    fn sha256_mismatch_deletes_part_and_fails_closed() {
        let _guard = storage::TestDataDirGuard::new("plugin_cloud_sha");
        let dir = plugin_dir("anti_afk").expect("valid dir");
        fs::create_dir_all(&dir).expect("mkdir");
        let part = dir.join("anti_afk.dll.part");
        let final_dll = dir.join("anti_afk.dll");
        fs::write(&part, b"corrupt-bytes").expect("write part");

        let wrong = "0".repeat(64);
        assert!(verify_download(&part, &wrong).is_err());
        assert!(!part.exists(), ".part file must be deleted on mismatch");
        assert!(!final_dll.exists(), "final DLL must not exist on mismatch");

        // An update keeps the settings and the on/off choice of the version it replaces.
        fs::write(&final_dll, b"old-bytes").expect("write old version");
        fs::write(&part, b"good-bytes").expect("write good part");
        let good_sha = sha256_file(&part).expect("hash");
        verify_download(&part, &good_sha).expect("verify ok");
        let meta = |version: &str| InstalledPluginMeta {
            id: "anti_afk".into(),
            name: "Anti AFK".into(),
            version: version.into(),
            description: String::new(),
            author: String::new(),
            abi_version: RELAY_PLUGIN_ABI_VERSION,
            arch: current_arch_key().into(),
            sha256: good_sha.clone(),
            size_bytes: 10,
            dll_file: "anti_afk.dll".into(),
            enabled: true,
            settings: BTreeMap::new(),
        };
        let mut old = meta("1.0.0");
        old.enabled = false;
        old.settings.insert("speed".into(), "7".into());
        let new = install_staged_plugin(meta("2.0.0"), Some(&old)).expect("install");
        assert!(!part.exists());
        assert_eq!(fs::read(&final_dll).unwrap(), b"good-bytes");
        assert_eq!((new.version.as_str(), new.enabled), ("2.0.0", false));
        let saved = list_installed_plugins();
        assert_eq!(saved.iter().find(|m| m.id == "anti_afk").unwrap().settings["speed"], "7");
    }
}
