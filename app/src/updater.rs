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
            entry(ChangeKind::New, "Speed hint", "A small note under Click speed explains that more clicks/s can slow down your system and that a better CPU can click smoothly at higher speeds"),
            entry(ChangeKind::Improved, "Faster, steadier clicking", "Rebuilt click timing with a high-precision timer and drift correction gets closer to your set rate, up to 2000 clicks/s, with less lag"),
            entry(ChangeKind::Improved, "2000 clicks/s speed limit", "The uncapped Max mode is removed so clicking cannot freeze Windows input; old Max setups now run at the 2000 clicks/s cap"),
            entry(ChangeKind::Improved, "Lighter test pad and CPU test", "The click test pad updates from the UI timer instead of every click, and the CPU speed test no longer redraws the whole interface while it runs"),
            entry(ChangeKind::Improved, "Safer stop and release", "Background clicks retry the mouse-up release, emergency stop no longer blocks the interface, and loading or importing a macro stops the old run first"),
            entry(ChangeKind::Improved, "Speed controls", "Speed cap ignores invalid text instead of switching off, and start delay is limited to 60 seconds"),
            entry(ChangeKind::Fixed, "Stability fixes", "Fixed a Hold-hotkey release race, macro clear/load/import races with a running worker, worker start failures that could leave the app stuck, and test-pad timing glitches after long runs"),
        ],
        advanced: vec![
            entry(ChangeKind::New, "Click speed hint row", "Added a wrapped 12px hint row under the Click speed controls in clicker_tab.slint; timing and speed logic are unchanged"),
            entry(ChangeKind::Improved, "Hybrid click scheduler", "New clicker_engine loop combines a high-resolution waitable timer with a 150 µs spin margin, spins waits under 550 µs, recovers wake lateness up to half the click interval, resyncs after stalls, adds a 250 µs overrun cooldown, and stops timed runs at the limit"),
            entry(ChangeKind::Improved, "Lean SendInput path", "One click per SendInput call: combined absolute MOVE+DOWN (or DOWN) then UP, two INPUT events per click; above-normal thread priority and power-throttling opt-out; settings snapshot with no config locks in the hot loop"),
            entry(ChangeKind::Improved, "Background click safety", "post_bg_click now checks PostMessage results, maps X1/X2 messages, retries UP up to 8 times, and sends WM_CANCELMODE if release still fails"),
            entry(ChangeKind::Improved, "Worker lifecycle", "Non-blocking finished-worker cleanup, 20 ms start wait, stop_all_and_wait before macro clear/load/import, Hold hotkey release only stops runs it started, and spawn errors reset state"),
            entry(ChangeKind::Improved, "UI and benchmark overhead", "Test pad updates at the 25 ms timer rate with underflow-safe math and a single flash write; CPU benchmark drops per-phase full UI syncs and cuts final spin from 1.5 ms to 250 µs; removed forced working-set trimming"),
            entry(ChangeKind::Improved, "Click speed clamp and Max removal", "Removed the uncapped Max preset and config path; clicks/s clamps to 0.1-2000 via MIN_CPS/MAX_CPS, legacy cps <= 0 maps to 2000, and invalid speed-cap text is rejected"),
            entry(ChangeKind::Fixed, "Edge-case fixes", "Timed-repeat waits in tap modes stop at the limit (Hold polls every 8 ms), corner-failsafe waits poll every 25 ms, start delay clamps to 60 s, force_button_up backs off with 1 ms sleeps, and partial sends track button-down state"),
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
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn is_allowed_download_url(url: &str) -> bool {
    url.starts_with(ALLOWED_DOWNLOAD_PREFIX) && url.ends_with("/Relay.exe")
}

/// Extracts a 64-character hex SHA-256 digest from GitHub Release notes.
pub fn extract_sha256_from_notes(notes: &str) -> Option<String> {
    for token in notes.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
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

    let mut out = Vec::with_capacity(total_bytes.min(max_bytes));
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
/// when a newer release with a verified `Relay.exe` asset exists, or `Ok(None)` if up to date.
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
    let sha256 = extract_sha256_from_notes(body);

    let download_url = val
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|a| {
                let name = a.get("name")?.as_str()?;
                if name.eq_ignore_ascii_case("Relay.exe") {
                    a.get("browser_download_url")
                        .and_then(|u| u.as_str())
                        .map(|s| s.to_string())
                } else {
                    None
                }
            })
        })
        .ok_or_else(|| format!("Release {tag} has no Relay.exe asset"))?;

    if !is_allowed_download_url(&download_url) {
        return Err("Blocked unexpected download URL".to_string());
    }

    let changelog = parse_release_changelog(&tag, body);
    Ok(Some(ReleaseInfo {
        tag,
        download_url,
        sha256,
        changelog,
    }))
}

/// Downloads `Relay.exe` from the official GitHub Release, reporting progress, verifies PE
/// magic bytes and SHA-256 (when provided), and writes it to `Relay.exe.new` beside the binary.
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
    let bytes =
        https_get_with_progress(&info.download_url, None, MAX_DOWNLOAD_BYTES, |dl, tot| {
            on_progress(dl, tot);
        })?;
    if bytes.len() < 64 * 1024 || &bytes[0..2] != b"MZ" {
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }
    if let Some(expected) = info.sha256.as_deref() {
        let actual = sha256_hex(&bytes)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err("SHA-256 verification failed — update aborted".to_string());
        }
    }
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let staged = exe_path.with_extension("exe.new");
    fs::write(&staged, &bytes).map_err(|e| format!("Could not write staged update: {e}"))?;
    Ok(staged)
}

/// Spawns a hidden one-shot batch helper that waits for this PID to exit, atomically swaps
/// `Relay.exe.new` over `Relay.exe`, relaunches Relay, and deletes itself.
pub fn apply_staged_update_and_relaunch(staged: &Path) -> Result<(), String> {
    let exe_path = std::env::current_exe().map_err(|_| "Could not locate Relay.exe".to_string())?;
    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("relay_update_{pid}.cmd"));
    let staged_str = staged.to_string_lossy();
    let exe_str = exe_path.to_string_lossy();

    let script = format!(
        "@echo off\r\n\
         setlocal\r\n\
         :wait\r\n\
         tasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul\r\n\
         if not errorlevel 1 (\r\n\
           ping -n 1 -w 250 127.0.0.1 >nul\r\n\
           goto wait\r\n\
         )\r\n\
         move /Y \"{staged_str}\" \"{exe_str}\" >nul\r\n\
         if exist \"{exe_str}\" start \"\" \"{exe_str}\"\r\n\
         del \"%~f0\" >nul 2>&1\r\n"
    );
    fs::write(&script_path, script).map_err(|e| format!("Could not write updater script: {e}"))?;

    std::process::Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not launch updater helper: {e}"))?;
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
        assert!(!is_allowed_download_url(
            "https://evil.example/SanderNL10/Relay/releases/download/v2.4.0/Relay.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/SanderNL10/Relay/releases/download/v2.4.0/other.exe"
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
