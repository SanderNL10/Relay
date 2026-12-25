use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/SanderNL10/Relay/releases/download/";
const MAX_DOWNLOAD_BYTES: usize = 50 * 1024 * 1024; // 50 MB safety cap
/// x64 keeps the default `Relay.exe` name so older installed builds can still auto-update.
const X64_ASSETS: &[&str] = &["Relay-x64.exe", "Relay.exe"];
const ARM64_ASSETS: &[&str] = &["Relay-arm64.exe", "Relay-aarch64.exe"];
const ALLOWED_ASSETS: &[&str] = &[
    "Relay.exe",
    "Relay-x64.exe",
    "Relay-arm64.exe",
    "Relay-aarch64.exe",
];
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    New = 1,
    Improved = 2,
    Fixed = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogEntry {
    pub kind: ChangeKind,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogNotes {
    pub version: String,
    pub simple: Vec<ChangelogEntry>,
    pub advanced: Vec<ChangelogEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub download_url: String,
    pub sha256: Option<String>,
    pub changelog: ChangelogNotes,
}

fn entry(kind: ChangeKind, label: &str, detail: &str) -> ChangelogEntry {
    ChangelogEntry {
        kind,
        label: label.to_string(),
        detail: detail.to_string(),
    }
}

fn infer_kind(text: &str) -> ChangeKind {
    let lower = text.trim().to_ascii_lowercase();
    if lower.starts_with("fix") || lower.contains("fixed ") || lower.contains("bug") {
        ChangeKind::Fixed
    } else if lower.starts_with("add") || lower.starts_with("new") {
        ChangeKind::New
    } else {
        ChangeKind::Improved
    }
}

/// Groups changelog entries under New / Improved / Fixed section headers `(kind, label, detail)`.
pub fn grouped_rows(entries: &[ChangelogEntry]) -> Vec<(i32, String, String)> {
    let mut out = Vec::new();
    for (kind, title) in [
        (ChangeKind::New, "New"),
        (ChangeKind::Improved, "Improved"),
        (ChangeKind::Fixed, "Fixed"),
    ] {
        let mut iter = entries.iter().filter(|e| e.kind == kind).peekable();
        if iter.peek().is_some() {
            out.push((0, title.to_string(), String::new()));
            for e in iter {
                out.push((kind as i32, e.label.clone(), e.detail.clone()));
            }
        }
    }
    out
}

pub fn current_version_changelog() -> ChangelogNotes {
    ChangelogNotes {
        version: format!("v{CURRENT_VERSION}"),
        simple: vec![
            entry(
                ChangeKind::Improved,
                "40% smaller download",
                "Relay.exe (x64) shrank from 17.59 MB to 10.44 MB without losing any features or speed.",
            ),
            entry(
                ChangeKind::Improved,
                "Faster & lighter runtime",
                "Zero-allocation i18n lookups, dirty-rect overlay redraws, cached live UI updates, and 100 ms idle polling.",
            ),
            entry(
                ChangeKind::Fixed,
                "Clicker & macro reliability",
                "Fixed multi-monitor failsafe corners, background hold mode, stuck-key guards, recorder edit protection, and timed macro exits.",
            ),
            entry(
                ChangeKind::Fixed,
                "Updater, tray & UI polish",
                "Fixed self-updater wait loop and move retries, tray icon cleanup on exit, Capture race, Escape handling, and dynamic dropdown anchoring.",
            ),
        ],
        advanced: vec![
            entry(
                ChangeKind::Improved,
                "Binary size (-7.15 MB)",
                "Added [profile.dist] (opt-level = \"z\", lto = \"fat\", codegen-units = 1), MSVC /OPT:REF /OPT:ICF /INCREMENTAL:NO, Slint with_debug_info(false), and removed unused compat-1-2/UI properties.",
            ),
            entry(
                ChangeKind::Improved,
                "Compile-time packed i18n",
                "build.rs packs all 29 languages into a flat UTF-8 static table with binary_search lookup (no runtime JSON parsing), single-pass tf() formatting, and cached language search keys.",
            ),
            entry(
                ChangeKind::Improved,
                "Overlay & live-tick perf",
                "Shared ScreenSnapshot Arc<[u32]> in FrozenBg (removes duplicate full-screen buffer), added dirty-rect restoration and scratch Vec reuse in Surface, and cached LiveCache + changelog models in ui_sync.rs.",
            ),
            entry(
                ChangeKind::Fixed,
                "Clicker & Win32 input",
                "Virtual-desktop failsafe origin check with checked GetCursorPos, pixel-center VirtualScreen::normalize, IsWindow/IsIconic/ScreenToClient/lparam guards in post_bg_click, bg Hold mode, RAII KeyComboGuard & RunStateGuard, floor fallback wait, 2s VS refresh, and 50 ms CPS throttle.",
            ),
            entry(
                ChangeKind::Fixed,
                "Macro engine & storage",
                "Added lock_or_recover across engine/callbacks, stale down_at step guard and structural-edit lockout during recording, negative-index guards, mid-loop timed exit, sanitize_macro_doc on named loads, sync_all atomic writes, and TOCTOU-safe imports.",
            ),
            entry(
                ChangeKind::Fixed,
                "Color trigger & overlay",
                "Added capture_gen timer cancellation, fallback end_pick when overlay creation fails, checked_mul & saturating_add region clamping, averaged brightness-shift anchors, and per-monitor Fonts::for_dpi.",
            ),
            entry(
                ChangeKind::Fixed,
                "Runtime, tray & updater",
                "Bounded self-updater ping -n 2 wait loop with 5x move /Y retries, stricter download URL checks, pre-release rejection, WM_DESTROY tray cleanup + JoinHandle join, RefCell borrow release before Slint calls, hotkey slot validation, and 40 ms sfx cooldown.",
            ),
            entry(
                ChangeKind::Fixed,
                "Slint UI & localization",
                "Anchored Trigger macro dropdown dynamically to its button, added FocusScope + Escape on modals/dropdowns, added wrap/elide across long translations, replaced fixed floating bar widths with min-width, and handled PointerEventKind.cancel.",
            ),
        ],
    }
}

fn clean_bullet(line: &str, section_kind: Option<ChangeKind>) -> Option<ChangelogEntry> {
    let trimmed = line.trim();
    let body = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))?;
    let clean = body.replace("**", "").replace('`', "").trim().to_string();
    if clean.is_empty()
        || clean.starts_with("SHA-256")
        || clean.starts_with("Built automatically from commit")
    {
        return None;
    }
    let kind = section_kind.unwrap_or_else(|| infer_kind(&clean));
    if let Some((left, right)) = clean.split_once(": ") {
        let l = left.trim();
        let r = right.trim();
        if !l.is_empty() && l.len() <= 32 && !r.is_empty() {
            return Some(entry(kind, l, r));
        }
    }
    Some(entry(kind, "", &clean))
}

/// Parses GitHub release notes into Simple and Advanced bullet lists.
/// Supports `### Simple` / `### Advanced` and `### New` / `### Improved` / `### Fixed` headings.
pub fn parse_release_changelog(tag: &str, body: &str) -> ChangelogNotes {
    let mut simple = Vec::new();
    let mut advanced = Vec::new();
    let mut general = Vec::new();
    let mut section = 0u8; // 0=none, 1=simple, 2=advanced
    let mut section_kind: Option<ChangeKind> = None;

    for line in body.lines() {
        let lower = line.trim().to_ascii_lowercase();
        if lower.starts_with('#') {
            if lower.contains("simple") || lower.contains("highlights") {
                section = 1;
                section_kind = None;
            } else if lower.contains("advanced")
                || lower.contains("details")
                || lower.contains("changes")
            {
                section = 2;
                section_kind = None;
            } else if lower.contains("new") || lower.contains("added") {
                section = 1;
                section_kind = Some(ChangeKind::New);
            } else if lower.contains("improved") || lower.contains("changed") {
                section = 1;
                section_kind = Some(ChangeKind::Improved);
            } else if lower.contains("fixed") || lower.contains("bug") {
                section = 1;
                section_kind = Some(ChangeKind::Fixed);
            } else {
                section = 0;
                section_kind = None;
            }
            continue;
        }
        if let Some(item) = clean_bullet(line, section_kind) {
            match section {
                1 => simple.push(item),
                2 => advanced.push(item),
                _ => general.push(item),
            }
        }
    }

    if simple.is_empty() && advanced.is_empty() {
        if general.is_empty() {
            let fallback = entry(
                ChangeKind::New,
                "Update ready",
                &format!("Release {tag} is available on GitHub"),
            );
            simple.push(fallback.clone());
            advanced.push(fallback);
        } else {
            simple = general.clone();
            advanced = general;
        }
    } else if simple.is_empty() {
        simple = advanced.clone();
    } else if advanced.is_empty() {
        advanced = simple.clone();
    }

    ChangelogNotes {
        version: tag.to_string(),
        simple,
        advanced,
    }
}

#[derive(Clone, Debug)]
pub enum UpdateEvent {
    CheckDone {
        manual: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    Progress {
        pct: f32,
        downloaded_bytes: usize,
        total_bytes: usize,
    },
    DownloadDone(Result<PathBuf, String>),
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let main = clean.split(['-', '+']).next()?;
    let mut parts = main.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let clean_latest = latest.trim().trim_start_matches(['v', 'V']);
    if clean_latest.contains('-') {
        return false;
    }
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn asset_names_for_arch(arch: &str) -> &'static [&'static str] {
    match arch {
        "aarch64" => ARM64_ASSETS,
        "x86_64" => X64_ASSETS,
        _ => &[],
    }
}

fn arch_label(arch: &str) -> &'static str {
    match arch {
        "aarch64" => "ARM64",
        _ => "x64",
    }
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(ALLOWED_DOWNLOAD_PREFIX) else {
        return false;
    };
    let Some((tag, file)) = rest.split_once('/') else {
        return false;
    };
    !tag.is_empty()
        && tag != "."
        && tag != ".."
        && !tag.contains(['\\', '?', '#'])
        && !file.contains('/')
        && !file.contains(['?', '#'])
        && ALLOWED_ASSETS.iter().any(|name| file.eq_ignore_ascii_case(name))
}

fn sha256_token(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
        }
    }
    None
}

/// Extracts the first 64-character hex SHA-256 digest in GitHub Release notes.
/// Kept for legacy releases and old updaters (x64 hash comes first in the notes).
pub fn extract_sha256_from_notes(notes: &str) -> Option<String> {
    sha256_token(notes)
}

/// Extracts the SHA-256 digest whose release-note line names this exact asset.
pub fn extract_sha256_for_asset(notes: &str, asset_name: &str) -> Option<String> {
    let wanted = asset_name.to_ascii_lowercase();
    for line in notes.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("sha-256") && lower.contains(&wanted) {
            if let Some(hash) = sha256_token(line) {
                return Some(hash);
            }
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PickedAsset {
    name: String,
    download_url: String,
    digest: Option<String>,
}

fn normalize_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// Picks the GitHub release asset for this PC's processor (x64 or ARM64).
fn pick_release_asset(assets: &[serde_json::Value], arch: &str) -> Option<PickedAsset> {
    for wanted in asset_names_for_arch(arch) {
        for asset in assets {
            let Some(name) = asset.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            if !name.eq_ignore_ascii_case(wanted) {
                continue;
            }
            let Some(url) = asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let digest = asset
                .get("digest")
                .and_then(|v| v.as_str())
                .and_then(normalize_sha256);
            return Some(PickedAsset {
                name: name.to_string(),
                download_url: url.to_string(),
                digest,
            });
        }
    }
    None
}

fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS URLs are allowed".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err("Empty host in URL".to_string());
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "Invalid port".to_string())?),
        None => (host_port, 443u16),
    };
    Ok((host.to_string(), port, path.to_string()))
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

fn https_get(url: &str, accept: Option<&str>, max_bytes: usize) -> Result<Vec<u8>, String> {
    https_get_with_progress(url, accept, max_bytes, |_, _| {})
}

fn https_get_with_progress<F>(
    url: &str,
    accept: Option<&str>,
    max_bytes: usize,
    mut on_progress: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(usize, usize),
{
    let (host, port, path) = parse_https_url(url)?;
    let ua = wide(&format!("Relay/{CURRENT_VERSION}"));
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
        return Err("Could not initialize WinHTTP".to_string());
    }
    let _sess = WinHttpGuard(session);
    unsafe {
        WinHttpSetTimeouts(session, 5_000, 6_000, 10_000, 20_000);
    }

    let host_w = wide(&host);
    let conn = unsafe { WinHttpConnect(session, host_w.as_ptr(), port, 0) };
    if conn.is_null() {
        return Err("Could not connect to GitHub".to_string());
    }
    let _conn = WinHttpGuard(conn);

    let verb_w = wide("GET");
    let path_w = wide(&path);
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req.is_null() {
        return Err("Could not open HTTPS request".to_string());
    }
    let _req = WinHttpGuard(req);

    let headers_w = accept.map(|a| wide(&format!("Accept: {a}\r\n")));
    let (hdr_ptr, hdr_len) = match headers_w.as_ref() {
        Some(h) => (h.as_ptr(), (h.len() - 1) as u32),
        None => (ptr::null(), 0),
    };

    let sent = unsafe { WinHttpSendRequest(req, hdr_ptr, hdr_len, ptr::null(), 0, 0, 0) };
    if sent == 0 {
        return Err("Network request failed (offline?)".to_string());
    }
    if unsafe { WinHttpReceiveResponse(req, ptr::null_mut()) } == 0 {
        return Err("No response from GitHub".to_string());
    }

    let mut status: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 || status != 200 {
        return Err(format!("GitHub returned HTTP {status}"));
    }

    let mut content_len: u32 = 0;
    let mut cl_size = std::mem::size_of::<u32>() as u32;
    let has_len = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut content_len as *mut u32 as *mut c_void,
            &mut cl_size,
            ptr::null_mut(),
        )
    } != 0;
    let total_bytes = if has_len { content_len as usize } else { 0 };

    const MAX_PREALLOC_BYTES: usize = 4 * 1024 * 1024;
    let mut out = Vec::with_capacity(total_bytes.min(max_bytes).min(MAX_PREALLOC_BYTES));
    let mut last_reported: usize = 0;
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req, &mut avail) } == 0 {
            return Err("Failed while reading response".to_string());
        }
        if avail == 0 {
            break;
        }
        let chunk_len = (avail as usize).min(64 * 1024);
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err("Download exceeded maximum safe size".to_string());
        }
        let start = out.len();
        out.resize(start + chunk_len, 0);
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                req,
                out[start..].as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            )
        } == 0
        {
            return Err("Failed while downloading data".to_string());
        }
        out.truncate(start + read as usize);
        if out.len().saturating_sub(last_reported) >= 128 * 1024
            || (total_bytes > 0 && out.len() >= total_bytes)
        {
            last_reported = out.len();
            on_progress(out.len(), total_bytes);
        }
        if read == 0 {
            break;
        }
    }
    on_progress(out.len(), total_bytes.max(out.len()));
    Ok(out)
}

pub fn sha256_hex(data: &[u8]) -> Result<String, String> {
    let alg_name = wide("SHA256");
    let mut alg: BCRYPT_ALG_HANDLE = ptr::null_mut();
    let status =
        unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_name.as_ptr(), ptr::null(), 0) };
    if status != 0 {
        return Err("Could not open SHA-256 provider".to_string());
    }

    let mut hash: BCRYPT_HASH_HANDLE = ptr::null_mut();
    let mut digest = [0u8; 32];
    let res = unsafe {
        let s1 = BCryptCreateHash(alg, &mut hash, ptr::null_mut(), 0, ptr::null(), 0, 0);
        if s1 != 0 {
            Err("Could not create SHA-256 hash".to_string())
        } else {
            let s2 = if data.is_empty() {
                0
            } else {
                BCryptHashData(hash, data.as_ptr(), data.len() as u32, 0)
            };
            let s3 = if s2 == 0 {
                BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0)
            } else {
                s2
            };
            BCryptDestroyHash(hash);
            if s3 != 0 {
                Err("SHA-256 calculation failed".to_string())
            } else {
                Ok(())
            }
        }
    };
    unsafe {
        BCryptCloseAlgorithmProvider(alg, 0);
    }
    res?;

    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Checks GitHub Releases for a newer version of Relay. Returns `Ok(Some(ReleaseInfo))`
/// when a newer release with an asset for this PC's processor (x64 or ARM64) exists.
pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let raw = https_get(
        "https://api.github.com/repos/SanderNL10/Relay/releases/latest",
        Some("application/vnd.github+json"),
        512 * 1024,
    )?;
    let val: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| "Invalid response from GitHub".to_string())?;
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Release missing tag_name".to_string())?
        .to_string();
    if !is_newer(&tag, CURRENT_VERSION) {
        return Ok(None);
    }
    let body = val.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let arch = std::env::consts::ARCH;
    if asset_names_for_arch(arch).is_empty() {
        return Err(format!(
            "Relay updates are not available for {} PCs (use x64 or ARM64)",
            arch
        ));
    }
    let empty = Vec::new();
    let assets = val
        .get("assets")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let picked = pick_release_asset(assets, arch).ok_or_else(|| {
        let expected = asset_names_for_arch(arch)
            .first()
            .copied()
            .unwrap_or("Relay.exe");
        format!(
            "Release {tag} has no {expected} asset for {} PCs",
            arch_label(arch)
        )
    })?;
    let sha256 = picked
        .digest
        .clone()
        .or_else(|| extract_sha256_for_asset(body, &picked.name))
        .or_else(|| {
            // Legacy releases only list one hash for Relay.exe (x64). Never use it for ARM64.
            if picked.name.eq_ignore_ascii_case("Relay.exe") {
                extract_sha256_from_notes(body)
            } else {
                None
            }
        });

    if !is_allowed_download_url(&picked.download_url) {
        return Err("Blocked unexpected download URL".to_string());
    }
    // Never advertise an update that the installer would refuse to apply.
    let Some(sha256) = sha256 else {
        return Err(format!("Release {tag} has no SHA-256 checksum"));
    };

    let changelog = parse_release_changelog(&tag, body);
    Ok(Some(ReleaseInfo {
        tag,
        download_url: picked.download_url,
        sha256: Some(sha256),
        changelog,
    }))
}

fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(format!(".relay_write_probe_{}", std::process::id()));
    fs::write(&probe, b"").map_err(|e| format!("Update folder is not writable: {e}"))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

/// Downloads the matching Relay executable from the official GitHub Release, reporting
/// progress, requires a SHA-256 checksum, verifies PE magic bytes and the hash, and
/// writes the file beside the running binary as a staged `.exe.new` file.
pub fn download_and_stage_update<F>(
    info: &ReleaseInfo,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(usize, usize),
{
    if !is_allowed_download_url(&info.download_url) {
        return Err("Blocked unexpected download URL".to_string());
    }
    let expected = info
        .sha256
        .as_deref()
        .ok_or_else(|| "Update has no SHA-256 checksum".to_string())?;
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    ensure_dir_writable(exe_dir)?;
    let bytes =
        https_get_with_progress(&info.download_url, None, MAX_DOWNLOAD_BYTES, |dl, tot| {
            on_progress(dl, tot);
        })?;
    if bytes.len() < 64 * 1024 || &bytes[0..2] != b"MZ" {
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }
    let actual = sha256_hex(&bytes)?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err("SHA-256 verification failed — update aborted".to_string());
    }
    let staged = exe_path.with_extension("exe.new");
    fs::write(&staged, &bytes).map_err(|e| format!("Could not write staged update: {e}"))?;
    Ok(staged)
}

fn build_update_script(pid: u32) -> String {
    format!(
        "@echo off\r\n\
         setlocal\r\n\
         set /a waits=0\r\n\
         :wait\r\n\
         set /a waits+=1\r\n\
         tasklist /FI \"PID eq {pid}\" 2>nul | find \" {pid} \" >nul\r\n\
         if not errorlevel 1 (\r\n\
           if %waits% LSS 30 (\r\n\
             ping -n 2 127.0.0.1 >nul\r\n\
             goto wait\r\n\
           )\r\n\
           exit /b 1\r\n\
         )\r\n\
         set /a tries=0\r\n\
         :move_loop\r\n\
         set /a tries+=1\r\n\
         move /Y \"%RELAY_STAGED%\" \"%RELAY_EXE%\" >nul 2>&1\r\n\
         if errorlevel 1 (\r\n\
           if %tries% LSS 5 (\r\n\
             ping -n 2 127.0.0.1 >nul\r\n\
             goto move_loop\r\n\
           )\r\n\
           exit /b 1\r\n\
         )\r\n\
         if exist \"%RELAY_EXE%\" start \"\" \"%RELAY_EXE%\"\r\n\
         del \"%~f0\" >nul 2>&1\r\n"
    )
}

/// Spawns a hidden one-shot batch helper that waits for this PID to exit, atomically swaps
/// `Relay.exe.new` over `Relay.exe`, relaunches Relay, and deletes itself.
pub fn apply_staged_update_and_relaunch(staged: &Path) -> Result<(), String> {
    if !staged.is_file() {
        return Err("Staged update file is missing".to_string());
    }
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("relay_update_{pid}.cmd"));

    // Paths travel through the Unicode environment so spaces, '%', and non-ASCII
    // characters in the install folder are not mangled by the batch parser.
    let script = build_update_script(pid);
    fs::write(&script_path, script).map_err(|e| format!("Could not write updater script: {e}"))?;

    std::process::Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .env("RELAY_STAGED", staged)
        .env("RELAY_EXE", &exe_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&script_path);
            format!("Could not launch updater helper: {e}")
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("v2.3.1", "2.3.0"));
        assert!(is_newer("v3.0.0", "2.9.9"));
        assert!(!is_newer("v2.3.0", "2.3.0"));
        assert!(!is_newer("v2.2.9", "2.3.0"));
        assert!(!is_newer("invalid", "2.3.0"));
        assert!(!is_newer("v2.8.0-rc.1", "2.7.9"));
        assert!(!is_newer("v2.8.0-beta.1", "2.8.0"));
    }

    #[test]
    fn update_script_is_bounded_and_retries_move() {
        let s = build_update_script(4242);
        assert!(s.contains("ping -n 2 127.0.0.1 >nul"));
        assert!(!s.contains("ping -n 1 -w 250"));
        assert!(s.contains("LSS 30"));
        assert!(s.contains("LSS 5"));
        assert!(s.contains("move /Y \"%RELAY_STAGED%\" \"%RELAY_EXE%\""));
        assert!(s.contains("if errorlevel 1"));
        assert!(s.contains("exit /b 1"));
    }

    #[test]
    fn extracts_sha256_from_ci_release_notes() {
        let notes = "Built automatically from commit `76d5a0c`.\n\n**SHA-256 (`Relay.exe`):** `0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef`";
        assert_eq!(
            extract_sha256_from_notes(notes).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(extract_sha256_from_notes("No hash here"), None);
    }

    #[test]
    fn validates_official_github_release_urls_only() {
        assert!(is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.4.0/Relay.exe"
        ));
        assert!(is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/Relay-arm64.exe"
        ));
        assert!(is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/Relay-x64.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example/SanderNL10/Relay/releases/download/v2.4.0/Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.4.0/other.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.4.0/../Relay-arm64.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/../Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/./Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v1.0.0?x=1/Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v1.0.0/Relay.exe#frag"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v1.0.0\\x/Relay.exe"
        ));
    }

    #[test]
    fn picks_release_asset_for_each_architecture() {
        let hash_x64 = "b".repeat(64);
        let hash_arm = "a".repeat(64);
        let assets = vec![
            serde_json::json!({
                "name": "trailer.mp4",
                "browser_download_url": "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/trailer.mp4"
            }),
            serde_json::json!({
                "name": "Relay-arm64.exe",
                "browser_download_url": "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/Relay-arm64.exe",
                "digest": format!("sha256:{hash_arm}")
            }),
            serde_json::json!({
                "name": "Relay.exe",
                "browser_download_url": "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/Relay.exe",
                "digest": format!("sha256:{hash_x64}")
            }),
        ];
        let x64 = pick_release_asset(&assets, "x86_64").expect("x64 asset");
        assert_eq!(x64.name, "Relay.exe");
        assert_eq!(x64.digest.as_deref(), Some(hash_x64.as_str()));
        let arm = pick_release_asset(&assets, "aarch64").expect("ARM64 asset");
        assert_eq!(arm.name, "Relay-arm64.exe");
        assert_eq!(arm.digest.as_deref(), Some(hash_arm.as_str()));

        // An explicit x64-named asset is preferred when both names exist.
        let both = vec![
            serde_json::json!({
                "name": "Relay-x64.exe",
                "browser_download_url": "https://github.com/SanderNL10/Relay/releases/download/v2.8.0/Relay-x64.exe"
            }),
            assets[2].clone(),
        ];
        assert_eq!(
            pick_release_asset(&both, "x86_64").map(|a| a.name),
            Some("Relay-x64.exe".to_string())
        );
        // Old releases without an ARM64 build are not offered to ARM64 PCs.
        assert!(pick_release_asset(&[assets[2].clone()], "aarch64").is_none());
    }

    #[test]
    fn extracts_sha256_for_matching_asset_only() {
        let x64 = "1".repeat(64);
        let arm = "2".repeat(64);
        let notes = format!(
            "**SHA-256 (`Relay.exe`):** `{x64}`\n**SHA-256 (`Relay-arm64.exe`):** `{arm}`"
        );
        assert_eq!(extract_sha256_for_asset(&notes, "Relay.exe").as_deref(), Some(x64.as_str()));
        assert_eq!(
            extract_sha256_for_asset(&notes, "Relay-arm64.exe").as_deref(),
            Some(arm.as_str())
        );
        // Legacy notes only list the x64 hash: never apply it to ARM64 notes.
        let legacy = format!("**SHA-256 (`Relay.exe`):** `{x64}`");
        assert_eq!(extract_sha256_from_notes(&legacy).as_deref(), Some(x64.as_str()));
        assert_eq!(extract_sha256_for_asset(&legacy, "Relay-arm64.exe"), None);
    }

    #[test]
    fn bcrypt_sha256_matches_standard_vector() {
        let h = sha256_hex(b"abc").expect("BCrypt SHA-256 should succeed");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn update_without_sha256_is_refused() {
        let info = ReleaseInfo {
            tag: "v9.9.9".to_string(),
            download_url:
                "https://github.com/SanderNL10/Relay/releases/download/v9.9.9/Relay.exe".to_string(),
            sha256: None,
            changelog: current_version_changelog(),
        };
        let err =
            download_and_stage_update(&info, |_, _| {}).expect_err("missing hash must be refused");
        assert_eq!(err, "Update has no SHA-256 checksum");
    }

    #[test]
    fn current_changelog_matches_crate_version() {
        let notes = current_version_changelog();
        assert_eq!(notes.version, format!("v{CURRENT_VERSION}"));
        assert!(!notes.simple.is_empty());
        assert!(!notes.advanced.is_empty());
        let rows = grouped_rows(&notes.simple);
        assert_eq!(rows.first().map(|r| r.0), Some(0));
    }

    #[test]
    fn parses_simple_and_advanced_release_notes() {
        let body = "\
### Simple
- **Speed boost:** Faster and lighter
- Cleaner settings layout

### Advanced
- **91% less RAM:** Idle RAM cut from 25.1 MB to 2.3 MB
- **Settings tabs:** Split into 4 zero-scroll tabs

**SHA-256 (`Relay.exe`):** `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`";
        let notes = parse_release_changelog("v2.4.0", body);
        assert_eq!(notes.version, "v2.4.0");
        assert_eq!(
            notes.simple,
            vec![
                entry(ChangeKind::Improved, "Speed boost", "Faster and lighter"),
                entry(ChangeKind::Improved, "", "Cleaner settings layout")
            ]
        );
        assert_eq!(
            notes.advanced,
            vec![
                entry(ChangeKind::Improved, "91% less RAM", "Idle RAM cut from 25.1 MB to 2.3 MB"),
                entry(ChangeKind::Improved, "Settings tabs", "Split into 4 zero-scroll tabs")
            ]
        );
        let rows = grouped_rows(&notes.simple);
        assert_eq!(rows[0], (0, "Improved".to_string(), String::new()));
        assert_eq!(rows.len(), 3);
    }
}
