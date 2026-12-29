//! Finds, downloads, checks and installs new versions from SourceForge.

mod changelog;

pub use changelog::*;

use crate::system::hash::{normalize_sha256, sha256_file};
use crate::system::http;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub download_url: String,
    pub sha256: Option<String>,
    pub changelog: ChangelogNotes,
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

fn sf_request(accept: Option<&'static str>, timeouts: (i32, i32, i32, i32)) -> http::Request<'static> {
    http::Request {
        user_agent: concat!("Relay-Updater/", env!("CARGO_PKG_VERSION")),
        accept,
        timeouts,
        max_redirects: MAX_REDIRECTS,
        check: |host, path| {
            if !is_allowed_sf_host(host) {
                return Err("Blocked redirect to untrusted host".to_string());
            }
            if is_sf_directory_redirect(path) {
                return Err("File not found on SourceForge".to_string());
            }
            Ok(())
        },
    }
}

fn sf_https_get(url: &str, accept: Option<&'static str>, max_bytes: usize) -> Result<Vec<u8>, String> {
    http::get(url, &sf_request(accept, http::QUICK))?.into_bytes(max_bytes)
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
    use std::io::Read;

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

    let response = http::get(&info.download_url, &sf_request(None, http::DOWNLOAD))?;
    let total_bytes = response.content_len;
    let mut last_reported: u64 = 0;
    let downloaded = response.save_to(&part, MAX_DOWNLOAD_BYTES, |done| {
        if done.saturating_sub(last_reported) >= 128 * 1024 || (total_bytes > 0 && done >= total_bytes) {
            last_reported = done;
            on_progress(done as usize, total_bytes as usize);
        }
    })?;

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

fn retry(mut op: impl FnMut() -> bool) -> bool {
    for _ in 0..10 {
        if op() {
            return true;
        }
        thread::sleep(Duration::from_millis(250));
    }
    false
}

/// Swaps `staged` in for `target` and starts it; any failure puts the old exe back and starts that.
fn apply_update(
    staged: &Path,
    target: &Path,
    mut launch: impl FnMut(&Path, &[std::ffi::OsString]) -> std::io::Result<()>,
) {
    let backup = PathBuf::from(format!("{}.old", target.to_string_lossy()));
    clear_readonly(target);
    if backup.exists() {
        clear_readonly(&backup);
        let _ = fs::remove_file(&backup);
    }

    if retry(|| fs::rename(target, &backup).is_ok()) {
        if retry(|| fs::copy(staged, target).is_ok()) {
            let cleanup = ["--cleanup-update".into(), backup.clone().into(), staged.into()];
            if launch(target, &cleanup).is_ok() {
                return;
            }
        }
        // Rename replaces a partly written or unstartable new exe.
        if !retry(|| fs::rename(&backup, target).is_ok()) {
            let _ = launch(&backup, &[]);
            return;
        }
    }
    let _ = launch(target, &[]);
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
        let launch = |exe: &Path, args: &[std::ffi::OsString]| {
            std::process::Command::new(exe).args(args).spawn().map(drop)
        };
        match std::env::current_exe() {
            Ok(staged) => apply_update(&staged, &target, launch),
            Err(_) => {
                let _ = launch(&target, &[]);
            }
        }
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
    fn apply_update_swaps_or_rolls_back() {
        let dir = std::env::temp_dir().join(format!("relay_apply_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (target, staged) = (dir.join("Relay.exe"), dir.join("Relay.exe.new"));
        let run = |staged: &Path, fail_new: bool| {
            fs::write(&target, "old").unwrap();
            let mut launched = Vec::new();
            apply_update(staged, &target, |exe, args| {
                launched.push((fs::read_to_string(exe).unwrap(), args.len()));
                if fail_new && !args.is_empty() {
                    return Err(std::io::ErrorKind::Other.into());
                }
                Ok(())
            });
            (fs::read_to_string(&target).unwrap(), launched)
        };
        fs::write(&staged, "new").unwrap();
        assert_eq!(run(&staged, false), ("new".into(), vec![("new".into(), 3)]));
        assert_eq!(run(&staged, true), ("old".into(), vec![("new".into(), 3), ("old".into(), 0)]));
        assert_eq!(run(&dir.join("gone"), false), ("old".into(), vec![("old".into(), 0)]));
        let _ = fs::remove_dir_all(&dir);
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
    #[ignore = "live SourceForge HTTPS check; run explicitly"]
    fn live_sf_winhttp_end_to_end_verification() {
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
        let downloaded = http::get(&x64_url, &sf_request(None, http::DOWNLOAD))
            .and_then(|r| r.save_to(&tmp_path, MAX_DOWNLOAD_BYTES, |_| {}))
            .expect("x64 download must succeed");
        assert!(downloaded >= 64 * 1024, "x64 binary too small: {downloaded}");
        let x64 = fs::read(&tmp_path).expect("read temp exe");
        assert_eq!(&x64[..2], b"MZ", "x64 binary missing MZ header");
        let actual_sha = sha256_file(&tmp_path).expect("hash downloaded x64");
        assert_eq!(actual_sha, expected_x64_sha, "x64 SHA-256 mismatch");

        // 3. Download the real ARM64 binary: verify redirect, size >= 64 KB, and MZ header.
        let arm_url = sf_dl(&tag, "Relay-arm64.exe");
        let arm = http::get(&arm_url, &sf_request(None, http::DOWNLOAD))
            .and_then(|r| r.into_bytes(MAX_DOWNLOAD_BYTES as usize))
            .expect("ARM64 download must succeed");
        assert!(arm.len() >= 64 * 1024, "ARM64 binary too small: {}", arm.len());
        assert_eq!(&arm[..2], b"MZ", "ARM64 binary missing MZ header");

        // 4. Nonexistent file must return Err (catches SourceForge /directory/ redirect trap).
        let bad_url = sf_dl(&tag, "NONEXISTENT_SHA256SUMS_CHECK.txt");
        assert!(
            sf_https_get(&bad_url, None, 64 * 1024).is_err(),
            "nonexistent SF asset must be rejected"
        );
    }
}
