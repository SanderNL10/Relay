use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const SF_BEST_RELEASE_URL: &str = "https://sourceforge.net/projects/relay/best_release.json";
const SF_FILES_PREFIX: &str = "https://sourceforge.net/projects/relay/files/";
const MAX_REDIRECTS: usize = 6;
const MAX_DOWNLOAD_BYTES: u64 = 50 * 1024 * 1024; // 50 MB safety cap
const ALLOWED_ASSETS: &[&str] = &["Relay.exe", "Relay-arm64.exe"];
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
                ChangeKind::New,
                "Cozier themes",
                "Redrawn scenes with more detail: a snow cabin, a lighthouse, a campfire, a sleeping cat and more.",
            ),
            entry(
                ChangeKind::New,
                "Frosted glass",
                "The background is blurred behind panels, so text is easy to read.",
            ),
            entry(
                ChangeKind::New,
                "Drag to reorder",
                "Drag macro steps into a new order, with a springy wobble when animations are on.",
            ),
            entry(
                ChangeKind::Improved,
                "Lighter live themes",
                "They use about half the CPU at the same frame rate, with a sharper picture.",
            ),
            entry(
                ChangeKind::Improved,
                "Themes everywhere",
                "Themes also color the mini bar, pop-ups, dialogs and the spot editor, and fade softly when you switch.",
            ),
            entry(
                ChangeKind::Improved,
                "Always live",
                "The Static choice is gone. Turn animations off in Settings to keep themes still.",
            ),
            entry(
                ChangeKind::Improved,
                "Themes page and welcome screen",
                "Bigger pictures, less clutter, and a preview that looks like the real app.",
            ),
            entry(
                ChangeKind::New,
                "Plugins are real downloads",
                "Relay no longer has plugins inside. Install only what you want; it needs internet once and then works offline.",
            ),
            entry(
                ChangeKind::New,
                "Undo in the macro editor",
                "Press Undo or Ctrl+Z to bring back a step you deleted or changed.",
            ),
            entry(
                ChangeKind::New,
                "Better recording",
                "Macros now record drags, scrolling, and the back and forward mouse buttons.",
            ),
            entry(
                ChangeKind::New,
                "Admin app warning",
                "Relay tells you when Windows blocks clicks in an app that runs as administrator.",
            ),
            entry(
                ChangeKind::Improved,
                "Plugin pages and updates",
                "Each plugin has its own page with version, size and a GitHub link. Updating keeps your settings.",
            ),
            entry(
                ChangeKind::Improved,
                "Keyboard and screen readers",
                "Most buttons work with Tab, Enter and Space, and more text is translated in all 29 languages.",
            ),
            entry(
                ChangeKind::Fixed,
                "Safer Scheduler",
                "It no longer replaces your open macro, skips deleted macros with a message, and starts together with Relay.",
            ),
        ],
        advanced: vec![
            entry(
                ChangeKind::Improved,
                "Theme CPU use",
                "Window drawing is built for speed, not small size. Aurora, one core: 26.6% before, 13.6% now.",
            ),
            entry(
                ChangeKind::New,
                "Plugin ABI v2",
                "All six plugins moved out of Relay.exe into DLLs with C service tables. Source and ready-made DLLs are in plugins/ on GitHub.",
            ),
            entry(
                ChangeKind::New,
                "Drag, wheel and X-button steps",
                "Click steps have a drag_to target, and playback supports drags for normal and background clicking.",
            ),
            entry(
                ChangeKind::Improved,
                "Plugin install",
                "SHA-256 is checked before the old version is unloaded, then swapped with one rename. Settings and on/off state carry over.",
            ),
            entry(
                ChangeKind::Improved,
                "Accessibility",
                "Slint accessibility is on, with roles, labels, actions and a visible focus ring on shared controls.",
            ),
            entry(
                ChangeKind::Fixed,
                "Scheduler runs",
                "Saved macros and mouse slots run without touching the open document or config; missing, empty and busy cases are skipped.",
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

/// Parses release notes into Simple and Advanced bullet lists.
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
                &format!("Release {tag} is available on SourceForge"),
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

fn asset_filename_for_arch(arch: &str) -> Result<&'static str, String> {
    match arch {
        "x86_64" => Ok("Relay.exe"),
        "aarch64" => Ok("Relay-arm64.exe"),
        _ => Err(format!(
            "Relay updates are not available for {arch} PCs (use x64 or ARM64)"
        )),
    }
}

pub fn is_allowed_sf_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() || h.contains(['@', ' ', '\t', '\r', '\n', '/', '\\']) {
        return false;
    }
    if h == "sourceforge.net" || h == "downloads.sourceforge.net" {
        return true;
    }
    const SUFFIX: &str = ".dl.sourceforge.net";
    if let Some(sub) = h.strip_suffix(SUFFIX) {
        return !sub.is_empty() && !sub.ends_with('.');
    }
    false
}

fn is_sf_directory_redirect(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("/directory/") || lower == "/directory"
}

pub(crate) fn is_html_content_type(content_type: &str) -> bool {
    content_type.to_ascii_lowercase().contains("text/html")
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(SF_FILES_PREFIX) else {
        return false;
    };
    let Some(inner) = rest.strip_suffix("/download") else {
        return false;
    };
    let Some((tag, file)) = inner.split_once('/') else {
        return false;
    };
    !tag.is_empty()
        && tag != "."
        && tag != ".."
        && !tag.contains(['\\', '?', '#', '/'])
        && !file.contains(['/', '\\', '?', '#'])
        && ALLOWED_ASSETS.iter().any(|name| file.eq_ignore_ascii_case(name))
}

pub(crate) fn normalize_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// Parses `SHA256SUMS.txt` lines (`<64-hex>  <filename>`) for an exact filename match.
pub fn parse_sha256sums_for_asset(text: &str, asset_name: &str) -> Option<String> {
    let wanted = asset_name.to_ascii_lowercase();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(file_raw) = parts.next() else {
            continue;
        };
        let clean_name = file_raw
            .trim_start_matches('*')
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(file_raw);
        if clean_name.eq_ignore_ascii_case(&wanted) {
            if let Some(hash) = normalize_sha256(hash_raw) {
                return Some(hash);
            }
        }
    }
    None
}

/// Parses SourceForge `best_release.json`, returning `(tag, optional_x64_sha256)`.
fn parse_sf_best_release(raw: &[u8]) -> Result<(String, Option<String>), String> {
    let val: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| "Invalid response from SourceForge".to_string())?;
    let windows = val
        .get("platform_releases")
        .and_then(|p| p.get("windows"))
        .ok_or_else(|| "SourceForge response missing Windows release".to_string())?;
    let filename = windows
        .get("filename")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "SourceForge Windows release missing filename".to_string())?;
    let trimmed = filename.trim().trim_start_matches('/');
    let (tag, _file) = trimmed
        .split_once('/')
        .ok_or_else(|| "Invalid SourceForge release path".to_string())?;
    if tag.is_empty() || tag == "." || tag == ".." || tag.contains(['\\', '?', '#']) {
        return Err("Invalid release tag from SourceForge".to_string());
    }
    let sha256 = windows
        .get("sha256sum")
        .and_then(|v| v.as_str())
        .and_then(normalize_sha256);
    Ok((tag.to_string(), sha256))
}

/// Resolves the required SHA-256 for an asset. ARM64 fails closed without an entry in `SHA256SUMS.txt`.
fn resolve_sf_sha256(
    arch: &str,
    tag: &str,
    asset_name: &str,
    sums_text: Option<&str>,
    best_release_sha256: Option<&str>,
) -> Result<String, String> {
    if let Some(text) = sums_text {
        if let Some(hash) = parse_sha256sums_for_asset(text, asset_name) {
            return Ok(hash);
        }
    }
    // Legacy best_release.json only carries the x64 hash; never apply it to ARM64.
    if arch == "x86_64" {
        if let Some(hash) = best_release_sha256.and_then(normalize_sha256) {
            return Ok(hash);
        }
    }
    Err(format!(
        "Release {tag} has no verified SHA-256 checksum for {asset_name}"
    ))
}

pub(crate) fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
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

pub(crate) fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err("Empty redirect Location header".to_string());
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with("http://") {
        return Err("Blocked insecure HTTP redirect".to_string());
    }
    if loc.starts_with("//") {
        return Ok(format!("https:{loc}"));
    }
    if loc.starts_with('/') {
        let rest = current_url
            .strip_prefix("https://")
            .ok_or_else(|| "Only HTTPS URLs are allowed".to_string())?;
        let authority = rest.split('/').next().unwrap_or(rest);
        return Ok(format!("https://{authority}{loc}"));
    }
    Err("Unsupported relative redirect URL".to_string())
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

pub(crate) fn query_header_string(req: *mut c_void, query: u32) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut byte_len = (buf.len() * std::mem::size_of::<u16>()) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            query,
            ptr::null(),
            buf.as_mut_ptr() as *mut c_void,
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        let needed_u16 = (byte_len as usize).div_ceil(2);
        if needed_u16 == 0 || needed_u16 > 8192 {
            return None;
        }
        buf.resize(needed_u16, 0);
        let mut retry_len = (buf.len() * std::mem::size_of::<u16>()) as u32;
        let ok2 = unsafe {
            WinHttpQueryHeaders(
                req,
                query,
                ptr::null(),
                buf.as_mut_ptr() as *mut c_void,
                &mut retry_len,
                ptr::null_mut(),
            )
        };
        if ok2 == 0 {
            return None;
        }
        byte_len = retry_len;
    }
    let char_len = (byte_len as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..char_len]);
    let trimmed = s.trim_end_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn open_sf_get_response(
    initial_url: &str,
    accept: Option<&str>,
    timeouts: (i32, i32, i32, i32),
) -> Result<(WinHttpGuard, WinHttpGuard, WinHttpGuard, u64), String> {
    let ua = wide(&format!("Relay-Updater/{CURRENT_VERSION}"));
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
        if !is_allowed_sf_host(&host) {
            return Err("Blocked redirect to untrusted host".to_string());
        }
        if is_sf_directory_redirect(&path) {
            return Err("File not found on SourceForge".to_string());
        }

        let host_w = wide(&host);
        let conn_raw = unsafe { WinHttpConnect(sess.0, host_w.as_ptr(), port, 0) };
        if conn_raw.is_null() {
            return Err("Could not connect to SourceForge".to_string());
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
            return Err("Could not open HTTPS request".to_string());
        }
        let req = WinHttpGuard(req_raw);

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

        let sent = unsafe { WinHttpSendRequest(req.0, hdr_ptr, hdr_len, ptr::null(), 0, 0, 0) };
        if sent == 0 {
            return Err("Network request failed (offline?)".to_string());
        }
        if unsafe { WinHttpReceiveResponse(req.0, ptr::null_mut()) } == 0 {
            return Err("No response from SourceForge".to_string());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut status_len,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err("Could not read HTTP status".to_string());
        }

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_header_string(req.0, WINHTTP_QUERY_LOCATION)
                .ok_or_else(|| "Redirect missing Location header".to_string())?;
            current_url = resolve_redirect_url(&current_url, &location)?;
            continue;
        }
        if status != 200 {
            return Err(format!("SourceForge returned HTTP {status}"));
        }

        if let Some(ct) = query_header_string(req.0, WINHTTP_QUERY_CONTENT_TYPE) {
            if is_html_content_type(&ct) {
                return Err("Unexpected HTML response from SourceForge".to_string());
            }
        }

        let content_len = query_header_string(req.0, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        return Ok((sess, conn, req, content_len));
    }
    Err("Too many redirects from SourceForge".to_string())
}

fn sf_https_get(url: &str, accept: Option<&str>, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (_sess, _conn, req, total_bytes) =
        open_sf_get_response(url, accept, (5_000, 6_000, 10_000, 15_000))?;
    const MAX_PREALLOC_BYTES: usize = 512 * 1024;
    let prealloc = (total_bytes as usize).min(max_bytes).min(MAX_PREALLOC_BYTES);
    let mut out = Vec::with_capacity(prealloc);
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
            return Err("Failed while reading response".to_string());
        }
        if avail == 0 {
            break;
        }
        let chunk_len = (avail as usize).min(64 * 1024);
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err("Response exceeded maximum safe size".to_string());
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
            return Err("Failed while reading response body".to_string());
        }
        out.truncate(start + read as usize);
        if read == 0 {
            break;
        }
    }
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

/// Computes lowercase hex SHA-256 of a file using streaming 64 KB chunks.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("Could not open file: {e}"))?;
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
        if BCryptCreateHash(alg, &mut hash, ptr::null_mut(), 0, ptr::null(), 0, 0) != 0 {
            Err("Could not create SHA-256 hash".to_string())
        } else {
            let mut buf = vec![0u8; 64 * 1024];
            let mut err: Option<String> = None;
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if BCryptHashData(hash, buf.as_ptr(), n as u32, 0) != 0 {
                            err = Some("SHA-256 update failed".to_string());
                            break;
                        }
                    }
                    Err(e) => {
                        err = Some(format!("Read error during SHA-256: {e}"));
                        break;
                    }
                }
            }
            let fin = if err.is_none() {
                BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0)
            } else {
                0
            };
            BCryptDestroyHash(hash);
            if let Some(e) = err {
                Err(e)
            } else if fin != 0 {
                Err("SHA-256 calculation failed".to_string())
            } else {
                Ok(())
            }
        }
    };
    unsafe { BCryptCloseAlgorithmProvider(alg, 0) };
    res?;
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn is_allowed_cleanup_target(exe_path: &Path, candidate: &Path) -> bool {
    let exe_s = exe_path.to_string_lossy();
    let cand_s = candidate.to_string_lossy();
    cand_s.eq_ignore_ascii_case(&format!("{exe_s}.old"))
        || cand_s.eq_ignore_ascii_case(&format!("{exe_s}.new"))
}

/// Checks SourceForge for a newer version of Relay. Download URLs route through
/// SourceForge's `/files/.../download` analytics endpoint so every update counts.
pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let raw = sf_https_get(SF_BEST_RELEASE_URL, Some("application/json"), 256 * 1024)?;
    let (tag, best_release_sha256) = parse_sf_best_release(&raw)?;
    if !is_newer(&tag, CURRENT_VERSION) {
        return Ok(None);
    }

    let arch = std::env::consts::ARCH;
    let asset_name = asset_filename_for_arch(arch)?;
    let download_url = format!("{SF_FILES_PREFIX}{tag}/{asset_name}/download");
    if !is_allowed_download_url(&download_url) {
        return Err("Blocked unexpected download URL".to_string());
    }

    let sums_url = format!("{SF_FILES_PREFIX}{tag}/SHA256SUMS.txt/download");
    let sums_text = match sf_https_get(&sums_url, None, 64 * 1024) {
        Ok(b) => String::from_utf8(b).ok(),
        Err(err) => {
            if best_release_sha256.is_none() || arch != "x86_64" {
                return Err(format!("Could not fetch SHA256SUMS.txt: {err}"));
            }
            None
        }
    };
    let sha256 = resolve_sf_sha256(
        arch,
        &tag,
        asset_name,
        sums_text.as_deref(),
        best_release_sha256.as_deref(),
    )?;

    let notes_url = format!("{SF_FILES_PREFIX}{tag}/release-notes.md/download");
    let readme_url = format!("{SF_FILES_PREFIX}{tag}/README.md/download");
    let notes = sf_https_get(&notes_url, None, 256 * 1024)
        .or_else(|_| sf_https_get(&readme_url, None, 256 * 1024))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();

    let changelog = parse_release_changelog(&tag, &notes);
    Ok(Some(ReleaseInfo {
        tag,
        download_url,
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

/// Streams the matching Relay executable directly from SourceForge to `<exe>.new.part`,
/// verifies PE magic bytes, minimum size, and SHA-256, then renames to `<exe>.new`.
pub fn download_and_stage_update<F>(
    info: &ReleaseInfo,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(usize, usize),
{
    use std::io::{Read, Write};

    if !is_allowed_download_url(&info.download_url) {
        return Err("Blocked unexpected download URL".to_string());
    }
    let expected = info
        .sha256
        .as_deref()
        .and_then(normalize_sha256)
        .ok_or_else(|| "Update has no SHA-256 checksum".to_string())?;
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    ensure_dir_writable(exe_dir)?;

    let staged = exe_path.with_extension("exe.new");
    let part = exe_path.with_extension("exe.new.part");
    let _ = fs::remove_file(&part);

    let (_sess, _conn, req, total_bytes) =
        open_sf_get_response(&info.download_url, None, (10_000, 15_000, 30_000, 120_000))?;
    if total_bytes > MAX_DOWNLOAD_BYTES {
        return Err("Download exceeded maximum safe size".to_string());
    }

    let mut file =
        fs::File::create(&part).map_err(|e| format!("Could not create temp update file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];
    let dl_res = (|| -> Result<(), String> {
        loop {
            let mut avail: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
                return Err("Failed while reading response".to_string());
            }
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(buf.len());
            if downloaded.saturating_add(chunk_len as u64) > MAX_DOWNLOAD_BYTES {
                return Err("Download exceeded maximum safe size".to_string());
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
                return Err("Failed while downloading data".to_string());
            }
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read as usize])
                .map_err(|e| format!("Write error: {e}"))?;
            downloaded += read as u64;
            if downloaded.saturating_sub(last_reported) >= 128 * 1024
                || (total_bytes > 0 && downloaded >= total_bytes)
            {
                last_reported = downloaded;
                on_progress(downloaded as usize, total_bytes as usize);
            }
        }
        file.sync_all().map_err(|e| format!("Sync error: {e}"))?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = dl_res {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    let mut magic = [0u8; 2];
    let magic_ok = fs::File::open(&part)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == b"MZ";
    if downloaded < 64 * 1024 || !magic_ok {
        let _ = fs::remove_file(&part);
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }

    let actual = sha256_file(&part).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })?;
    if !actual.eq_ignore_ascii_case(&expected) {
        let _ = fs::remove_file(&part);
        return Err("SHA-256 verification failed — update aborted".to_string());
    }

    if staged.exists() {
        let _ = fs::remove_file(&staged);
    }
    fs::rename(&part, &staged).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("Could not finalize staged update: {e}")
    })?;
    on_progress(downloaded as usize, total_bytes.max(downloaded) as usize);
    Ok(staged)
}

/// Spawns the staged executable directly to wait for this PID, replace `Relay.exe`
/// atomically (with rollback), and relaunch without `cmd.exe` or localized `tasklist`.
pub fn apply_staged_update_and_relaunch(staged: &Path) -> Result<(), String> {
    if !staged.is_file() {
        return Err("Staged update file is missing".to_string());
    }
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let pid = std::process::id();

    std::process::Command::new(staged)
        .args([
            "--apply-update",
            &pid.to_string(),
            &exe_path.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not launch staged updater: {e}"))?;
    Ok(())
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

fn wait_for_process_exit(pid: u32, timeout_ms: u32) {
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if !handle.is_null() {
        let _ = unsafe { WaitForSingleObject(handle, timeout_ms) } == WAIT_OBJECT_0;
        unsafe {
            CloseHandle(handle);
        }
    }
}

/// Handles `--apply-update` and `--cleanup-update` CLI modes before GUI initialization.
/// Returns `true` when the caller should exit immediately without starting the GUI.
pub fn handle_update_cli_args() -> bool {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        return false;
    }
    let flag = args[0].to_string_lossy();
    if flag.eq_ignore_ascii_case("--apply-update") && args.len() >= 3 {
        let Ok(pid) = args[1].to_string_lossy().parse::<u32>() else {
            return true;
        };
        wait_for_process_exit(pid, 30_000);

        let target = PathBuf::from(&args[2]);
        let Ok(staged) = std::env::current_exe() else {
            return true;
        };
        let backup = PathBuf::from(format!("{}.old", target.to_string_lossy()));

        clear_readonly(&target);
        if backup.exists() {
            clear_readonly(&backup);
            let _ = fs::remove_file(&backup);
        }

        let mut moved = false;
        for _ in 0..10 {
            if fs::rename(&target, &backup).is_ok() {
                moved = true;
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        if !moved {
            return true;
        }

        let mut copied = false;
        for _ in 0..10 {
            if fs::copy(&staged, &target).is_ok() {
                copied = true;
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        if !copied {
            let _ = fs::rename(&backup, &target);
            return true;
        }

        let _ = std::process::Command::new(&target)
            .args([
                "--cleanup-update",
                &backup.to_string_lossy(),
                &staged.to_string_lossy(),
            ])
            .spawn();
        return true;
    }

    if flag.eq_ignore_ascii_case("--cleanup-update") && args.len() >= 3 {
        let Ok(exe_path) = std::env::current_exe() else {
            return false;
        };
        for raw in [&args[1], &args[2]] {
            let path = Path::new(raw);
            if !is_allowed_cleanup_target(&exe_path, path) {
                continue;
            }
            for _ in 0..10 {
                if !path.exists() {
                    break;
                }
                clear_readonly(path);
                if fs::remove_file(path).is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
        }
        return false;
    }

    false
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
    fn parses_sf_best_release_json() {
        let hash = "a".repeat(64);
        let json = serde_json::json!({
            "platform_releases": {
                "windows": {
                    "filename": "/v3.0.0/Relay.exe",
                    "sha256sum": hash
                }
            }
        });
        let (tag, sha) = parse_sf_best_release(json.to_string().as_bytes()).expect("valid JSON");
        assert_eq!(tag, "v3.0.0");
        assert_eq!(sha.as_deref(), Some(hash.as_str()));

        let bad_tag = serde_json::json!({
            "platform_releases": {
                "windows": { "filename": "/../Relay.exe" }
            }
        });
        assert!(parse_sf_best_release(bad_tag.to_string().as_bytes()).is_err());
    }

    #[test]
    fn parses_sha256sums_for_exact_asset() {
        let x64 = "1".repeat(64);
        let arm = "2".repeat(64);
        let sums = format!("{x64}  Relay.exe\n{arm} *dist/Relay-arm64.exe\n");
        assert_eq!(
            parse_sha256sums_for_asset(&sums, "Relay.exe").as_deref(),
            Some(x64.as_str())
        );
        assert_eq!(
            parse_sha256sums_for_asset(&sums, "Relay-arm64.exe").as_deref(),
            Some(arm.as_str())
        );
        assert_eq!(parse_sha256sums_for_asset(&sums, "other.exe"), None);
    }

    #[test]
    fn arm64_fails_closed_without_sha256sums_entry() {
        let x64_hash = "3".repeat(64);
        // x64 falls back to best_release.json legacy sha256sum
        let x64 = resolve_sf_sha256("x86_64", "v3.0.0", "Relay.exe", None, Some(&x64_hash))
            .expect("x64 legacy fallback");
        assert_eq!(x64, x64_hash);

        // ARM64 MUST fail closed if SHA256SUMS.txt is missing or lacks Relay-arm64.exe
        assert!(
            resolve_sf_sha256("aarch64", "v3.0.0", "Relay-arm64.exe", None, Some(&x64_hash))
                .is_err()
        );
        let only_x64 = format!("{x64_hash}  Relay.exe\n");
        assert!(resolve_sf_sha256(
            "aarch64",
            "v3.0.0",
            "Relay-arm64.exe",
            Some(&only_x64),
            Some(&x64_hash)
        )
        .is_err());
    }

    #[test]
    fn validates_sf_hosts_and_rejections() {
        assert!(is_allowed_sf_host("sourceforge.net"));
        assert!(is_allowed_sf_host("downloads.sourceforge.net"));
        assert!(is_allowed_sf_host("netix.dl.sourceforge.net"));
        assert!(is_allowed_sf_host("EXCELLMEDIA.DL.SOURCEFORGE.NET"));
        assert!(!is_allowed_sf_host("sourceforge.net.evil.com"));
        assert!(!is_allowed_sf_host(".dl.sourceforge.net"));
        assert!(!is_allowed_sf_host("evil..dl.sourceforge.net"));
        assert!(!is_allowed_sf_host("evil.example"));

        assert!(is_sf_directory_redirect("/directory/"));
        assert!(is_sf_directory_redirect("/directory/games/"));
        assert!(!is_sf_directory_redirect("/projects/relay/files/v3.0.0/Relay.exe/download"));

        assert!(is_html_content_type("text/html; charset=UTF-8"));
        assert!(is_html_content_type("TEXT/HTML"));
        assert!(!is_html_content_type("application/octet-stream"));
        assert!(!is_html_content_type("application/json"));
    }

    #[test]
    fn validates_official_sf_download_urls_only() {
        assert!(is_allowed_download_url(
            "https://sourceforge.net/projects/relay/files/v3.0.0/Relay.exe/download"
        ));
        assert!(is_allowed_download_url(
            "https://sourceforge.net/projects/relay/files/v3.0.0/Relay-arm64.exe/download"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example/projects/relay/files/v3.0.0/Relay.exe/download"
        ));
        assert!(!is_allowed_download_url(
            "https://sourceforge.net/projects/relay/files/v3.0.0/other.exe/download"
        ));
        assert!(!is_allowed_download_url(
            "https://sourceforge.net/projects/relay/files/../Relay.exe/download"
        ));
        assert!(!is_allowed_download_url(
            "https://sourceforge.net/projects/relay/files/v3.0.0/Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v3.0.0/Relay.exe"
        ));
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
                "https://sourceforge.net/projects/relay/files/v9.9.9/Relay.exe/download"
                    .to_string(),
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

    #[test]
    #[ignore = "live SourceForge HTTPS check; run explicitly"]
    fn live_sf_winhttp_end_to_end_verification() {
        use std::io::Write;

        struct TempFileGuard(PathBuf);
        impl Drop for TempFileGuard {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }

        let sf_dl = |tag: &str, asset: &str| format!("{SF_FILES_PREFIX}{tag}/{asset}/download");

        // 1. Fetch best_release.json via real WinHTTP path and parse tag + x64 SHA-256.
        let raw = sf_https_get(SF_BEST_RELEASE_URL, Some("application/json"), 512 * 1024)
            .expect("best_release.json fetch must succeed");
        let (tag, sha_opt) = parse_sf_best_release(&raw).expect("valid best_release.json");
        assert!(!tag.is_empty(), "release tag must not be empty");
        let expected_x64_sha = sha_opt.expect("best_release.json must include x64 sha256sum");

        // 2. Download real x64 binary into temp file, verify size >= 64 KB, MZ magic, and exact SHA-256.
        let x64_url = sf_dl(&tag, "Relay.exe");
        let tmp_path = std::env::temp_dir().join(format!(
            "relay-live-sf-check-{}-{tag}.exe",
            std::process::id()
        ));
        let _guard = TempFileGuard(tmp_path.clone());
        let (_sess, _conn, req, _content_len) =
            open_sf_get_response(&x64_url, None, (10_000, 15_000, 30_000, 120_000))
                .expect("x64 download stream must open");
        let mut out = fs::File::create(&tmp_path).expect("create temp exe");
        let mut downloaded = 0u64;
        let mut first_two = [0u8; 2];
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut avail: u32 = 0;
            assert_ne!(unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) }, 0);
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len());
            let mut read: u32 = 0;
            assert_ne!(
                unsafe {
                    WinHttpReadData(
                        req.0,
                        buf.as_mut_ptr() as *mut c_void,
                        want as u32,
                        &mut read,
                    )
                },
                0
            );
            if read == 0 {
                break;
            }
            if downloaded == 0 && read >= 2 {
                first_two.copy_from_slice(&buf[..2]);
            }
            out.write_all(&buf[..read as usize]).expect("write chunk");
            downloaded += read as u64;
            assert!(downloaded <= MAX_DOWNLOAD_BYTES, "x64 exceeded safety cap");
        }
        out.sync_all().expect("sync temp exe");
        drop(out);
        assert!(downloaded >= 64 * 1024, "x64 binary too small: {downloaded}");
        assert_eq!(&first_two, b"MZ", "x64 binary missing MZ header");
        let actual_sha = sha256_file(&tmp_path).expect("hash downloaded x64");
        assert_eq!(actual_sha, expected_x64_sha, "x64 SHA-256 mismatch");

        // 3. Probe real ARM64 binary stream: verify redirect, Content-Length >= 64 KB, and MZ header.
        let arm_url = sf_dl(&tag, "Relay-arm64.exe");
        let (_s2, _c2, arm_req, arm_len) =
            open_sf_get_response(&arm_url, None, (10_000, 15_000, 30_000, 60_000))
                .expect("ARM64 download stream must open");
        assert!(arm_len >= 64 * 1024, "ARM64 Content-Length too small: {arm_len}");
        let mut arm_avail: u32 = 0;
        assert_ne!(unsafe { WinHttpQueryDataAvailable(arm_req.0, &mut arm_avail) }, 0);
        let arm_want = (arm_avail as usize).clamp(2, 4096);
        let mut arm_buf = vec![0u8; arm_want];
        let mut arm_read: u32 = 0;
        assert_ne!(
            unsafe {
                WinHttpReadData(
                    arm_req.0,
                    arm_buf.as_mut_ptr() as *mut c_void,
                    arm_want as u32,
                    &mut arm_read,
                )
            },
            0
        );
        assert!(arm_read >= 2, "ARM64 probe returned fewer than 2 bytes");
        assert_eq!(&arm_buf[..2], b"MZ", "ARM64 binary missing MZ header");

        // 4. Nonexistent file must return Err (catches SourceForge /directory/ redirect trap).
        let bad_url = sf_dl(&tag, "NONEXISTENT_SHA256SUMS_CHECK.txt");
        assert!(
            sf_https_get(&bad_url, None, 64 * 1024).is_err(),
            "nonexistent SF asset must be rejected"
        );
    }
}
