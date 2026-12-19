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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogEntry {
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

fn entry(label: &str, detail: &str) -> ChangelogEntry {
    ChangelogEntry {
        label: label.to_string(),
        detail: detail.to_string(),
    }
}

pub fn current_version_changelog() -> ChangelogNotes {
    ChangelogNotes {
        version: format!("v{CURRENT_VERSION}"),
        simple: vec![
            entry("Uncapped hardware CPS & Max preset", "Removed the 1,000 CPS cap: enter any CPS, sub-millisecond interval, or pick Max (0 ms) to click as fast as your hardware allows"),
            entry("Redesigned cobalt Relay icon", "Crisp cobalt squircle icon with cursor click-pulse arcs, transparent corners, and no corner border lines"),
            entry("Button hover & click animations", "Buttons and segmented controls now lift, gleam, and spring-kick on hover and click when Effects is enabled"),
            entry("Accurate floating bar preview", "Preview now matches the live Floating Bar 1:1 with the 2x3 drag grip, combined clicks + speed text, red Rec dot, keycap badges, Open button, and close box"),
            entry("Apple-style icon & Task Manager name", "Redesigned obsidian glass cursor icon and clean Relay name in Task Manager"),
            entry("Polished effects & sounds", "Effects switch strictly controls all motion including Floating Bar, tab hover slides icon + text, tab switches play sounds, and inputs react on focus"),
            entry("Hydrogen UX fixes", "Fixed blank window when reopening from Floating Bar, fixed Sounds toggle delay, showed all multi-spots, and aligned Floating Bar safety guards"),
            entry("Easier macros", "Steps read like plain sentences (Press E, Click at, Wait after) and every button says what it does"),
            entry("Name your clicks", "Give a click step a name like Buy and it shows as Click \"Buy\" instead of coordinates"),
            entry("Clear repeat choices", "Repeat a macro a number of times, for some seconds, or until you stop it with the Play key"),
            entry("Saved macros", "Each saved macro has an Open button and shows which key plays it"),
            entry("Tidier Settings", "Grouped into Safety, Window and Feel; the Floating bar switch moved here"),
            entry("Version in the sidebar", "The bottom-left corner shows which Relay you run"),
            entry("Cleaner screens", "No more stop hint in the footers; new macros run once unless you pick repeat"),
            entry("Faster and lighter", "Quicker redraws, fewer wake-ups while Relay sits in the tray, and no hitch on the first sound"),
            entry("Spot select overlay", "Picking spots now dims the screen corners and shows a clear banner, so you always know you are in select mode"),
            entry("Place many spots at once", "Multi-spot, one-spot and macro clicks stay in select mode until you press Enter, Esc or right-click"),
            entry("Simpler macro builder", "Add click spots in a row, fine-tuning hides behind More and Advanced"),
            entry("Effects and sounds", "Soft animations and start, stop and pick sounds; turn either off in Settings"),
            entry("Easier to read", "Bigger, brighter text and fewer helper lines across every tab"),
            entry("Neutral dark theme", "A pure neutral grey instead of the blue-grey, calmer for long sessions"),
        ],
        advanced: vec![
            entry("Button & floating bar polish", "Added Fx.on-gated spring hover/press/kick and top-edge gleam to MacBtn and MacSegmented with vertical-stretch: 0; fixed active chip toggle-dot contrast and 1:1 FloatingBarEditor preview"),
            entry("Hydrogen UX audit fixes", "Synced Fx.on and win_reveal to FloatingBarWindow, updated sfx::set_enabled before Tap on Sounds toggle, gated test_pad_flash on Fx.on, and removed .take(3) multi-spot cap"),
            entry("Faster builds & root binary", "opt-level = 1 app crate with opt-level = 3 dependencies, and Relay.exe output directly in repository root"),
            entry("Speed build", "Release builds use opt-level 3 instead of size-optimized code, so the software renderer and text layout run faster"),
            entry("Idle wake-ups", "The UI timer drops from 40 to 10 ticks a second while the window is hidden and nothing runs"),
            entry("Sound warm-up", "UI sounds are synthesized on a background thread at startup"),
            entry("Local releases", "Releases are built and checked locally and uploaded with their SHA-256; no cloud compile"),
            entry("Pick overlay", "Layered full-screen window with corner vignette, numbered spot markers and an anti-aliased banner; swallows picks so nothing below gets clicked"),
            entry("Continuous picking", "One pick session places any number of spots; Enter, Esc or right-click finishes, editing a single step still closes after one pick"),
            entry("UI sounds", "Synthesized in memory and played async; never played per click of the clicker"),
            entry("Effects switch", "Every animation reads its duration from one setting, so off means instant"),
            entry("Faster builds", "New release-fast profile (thin LTO, parallel codegen) for tests; shipped builds keep full LTO"),
            entry("Status indicator removed", "The sidebar Ready/Clicking label is gone; the floating bar keeps its live status"),
        ],
    }
}

fn clean_bullet(line: &str) -> Option<ChangelogEntry> {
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
    if let Some((left, right)) = clean.split_once(": ") {
        let l = left.trim();
        let r = right.trim();
        if !l.is_empty() && l.len() <= 32 && !r.is_empty() {
            return Some(entry(l, r));
        }
    }
    Some(entry("", &clean))
}

/// Parses GitHub release notes into Simple and Advanced bullet lists.
/// Supports `### Simple` / `### Advanced` headings and `**Label:** detail` lead-ins.
pub fn parse_release_changelog(tag: &str, body: &str) -> ChangelogNotes {
    let mut simple = Vec::new();
    let mut advanced = Vec::new();
    let mut general = Vec::new();
    let mut section = 0u8; // 0=none, 1=simple, 2=advanced

    for line in body.lines() {
        let lower = line.trim().to_ascii_lowercase();
        if lower.starts_with('#') {
            if lower.contains("simple") || lower.contains("highlights") {
                section = 1;
            } else if lower.contains("advanced")
                || lower.contains("details")
                || lower.contains("changes")
            {
                section = 2;
            } else {
                section = 0;
            }
            continue;
        }
        if let Some(item) = clean_bullet(line) {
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
                entry("Speed boost", "Faster and lighter"),
                entry("", "Cleaner settings layout")
            ]
        );
        assert_eq!(
            notes.advanced,
            vec![
                entry("91% less RAM", "Idle RAM cut from 25.1 MB to 2.3 MB"),
                entry("Settings tabs", "Split into 4 zero-scroll tabs")
            ]
        );
    }
}
