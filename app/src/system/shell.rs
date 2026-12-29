//! File dialogs, links, folders, and the Start menu and Apps list entries.

use crate::system::wide;
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::updater::CURRENT_VERSION;

pub const APP_USER_MODEL_ID: &str = "SanderNL10.Relay";

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);

/// True when this is the only Relay using these settings. Otherwise shows the running one.
/// Two copies would both answer the hotkeys and overwrite each other's settings.
pub fn claim_single_instance(data_dir: &Path) -> bool {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data_dir.to_string_lossy().to_lowercase().hash(&mut h);
    let name = wide(&format!("Local\\Relay-{:016x}", h.finish()));
    // Never closed: Windows frees it when Relay ends, also after a crash.
    let (mutex, existed) = unsafe {
        let m = CreateMutexW(ptr::null(), 1, name.as_ptr());
        (m, matches!(GetLastError(), ERROR_ALREADY_EXISTS | ERROR_ACCESS_DENIED))
    };
    if !existed {
        return true;
    }
    // The other one may still be starting or closing, so give it a moment.
    for _ in 0..50 {
        if crate::system::tray::open_running() {
            return false;
        }
        if mutex.is_null() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        } else if matches!(unsafe { WaitForSingleObject(mutex, 100) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return true;
        }
    }
    false
}

pub fn set_app_user_model_id() {
    let id = wide(APP_USER_MODEL_ID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

pub fn open_url(url: &str) {
    let op = wide("open");
    let target = wide(url);
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_folder(path: &Path) {
    let _ = fs::create_dir_all(path);
    let op = wide("explore");
    let target = wide(&path.to_string_lossy());
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn relay_file_filter() -> Vec<u16> {
    wide("Relay Files (*.relay)\0*.relay\0Legacy Macros (*.relay.json;*.json)\0*.relay.json;*.json\0All Files (*.*)\0*.*\0")
}

/// Parses Win32 `GetOpenFileNameW` multi-select UTF-16 buffer.
/// Handles both single-file (`dir\file\0\0`) and multi-file (`dir\0f1\0f2\0\0`).
pub fn parse_multiselect_buffer(buf: &[u16]) -> Vec<PathBuf> {
    let mut parts: Vec<String> = Vec::new();
    let mut start = 0usize;
    while start < buf.len() {
        let Some(rel_end) = buf[start..].iter().position(|&c| c == 0) else {
            break;
        };
        if rel_end == 0 {
            break;
        }
        parts.push(String::from_utf16_lossy(&buf[start..start + rel_end]));
        start += rel_end + 1;
    }
    if parts.is_empty() {
        return Vec::new();
    }
    if parts.len() == 1 {
        return vec![PathBuf::from(&parts[0])];
    }
    let dir = PathBuf::from(&parts[0]);
    parts[1..].iter().map(|name| dir.join(name)).collect()
}

pub fn save_relay_dialog(default_name: &str) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let suggested = if default_name.ends_with(".relay") {
        default_name.to_string()
    } else {
        format!("{default_name}.relay")
    };
    let sug_w: Vec<u16> = suggested.encode_utf16().take(file_buf.len() - 1).collect();
    file_buf[..sug_w.len()].copy_from_slice(&sug_w);

    let filter = relay_file_filter();
    let title = wide(crate::i18n::t("dialog_export_relay"));
    let def_ext = wide("relay");

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

pub fn open_relay_files_dialog() -> Vec<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::OFN_ALLOWMULTISELECT;
    let mut file_buf = vec![0u16; 65536];
    let filter = relay_file_filter();
    let title = wide(crate::i18n::t("dialog_import_relay"));

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER
        | OFN_ALLOWMULTISELECT
        | OFN_FILEMUSTEXIST
        | OFN_PATHMUSTEXIST
        | OFN_HIDEREADONLY
        | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return Vec::new();
    }
    parse_multiselect_buffer(&file_buf)
}

pub fn open_media_dialog() -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let filter = wide("Background Media (*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.mp4;*.webm;*.mov;*.avi)\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.mp4;*.webm;*.mov;*.avi\0Images (*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif)\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif\0Videos (*.mp4;*.webm;*.mov;*.avi)\0*.mp4;*.webm;*.mov;*.avi\0All Files (*.*)\0*.*\0");
    let title = wide("Select background image, GIF, or video");

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags =
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

pub fn save_json_dialog(default_name: &str) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let sug_w: Vec<u16> = default_name.encode_utf16().take(file_buf.len() - 1).collect();
    file_buf[..sug_w.len()].copy_from_slice(&sug_w);
    let filter = wide("Theme JSON (*.json)\0*.json\0All Files (*.*)\0*.*\0");
    let title = wide("Export theme");
    let def_ext = wide("json");

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

pub fn open_json_dialog() -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let filter = wide("Theme JSON (*.json)\0*.json\0All Files (*.*)\0*.*\0");
    let title = wide("Import theme");

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags =
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

fn macro_file_filter() -> Vec<u16> {
    wide("Relay Macros (*.relay.json;*.json)\0*.relay.json;*.json\0All Files (*.*)\0*.*\0")
}

pub fn save_macro_dialog(default_name: &str) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let suggested = format!("{default_name}.relay.json");
    let sug_w: Vec<u16> = suggested.encode_utf16().take(file_buf.len() - 1).collect();
    file_buf[..sug_w.len()].copy_from_slice(&sug_w);

    let filter = macro_file_filter();
    let title = wide(crate::i18n::t("dialog_export_macro"));
    let def_ext = wide("json");

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

pub fn open_macro_dialog() -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 4096];
    let filter = macro_file_filter();
    let title = wide(crate::i18n::t("dialog_import_macro"));

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = unsafe { GetActiveWindow() };
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags =
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        PathBuf::from(String::from_utf16_lossy(&file_buf[..len]))
    })
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Relay.lnk"),
    )
}

pub fn is_dev_or_test_binary(exe: &Path) -> bool {
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    lower.contains("\\target\\") || lower.contains("\\target-arm64\\")
}

// Minimal COM vtables for IShellLinkW and IPersistFile (zero external crates).
#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: *const c_void,
    get_id_list: *const c_void,
    set_id_list: *const c_void,
    get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_working_directory: *const c_void,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_arguments: *const c_void,
    set_arguments: *const c_void,
    get_hotkey: *const c_void,
    set_hotkey: *const c_void,
    get_show_cmd: *const c_void,
    set_show_cmd: *const c_void,
    get_icon_location: *const c_void,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    set_relative_path: *const c_void,
    resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: *const c_void,
    is_dirty: *const c_void,
    load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    save_completed: *const c_void,
    get_cur_file: *const c_void,
}

fn create_shortcut_lnk(lnk_path: &Path, target_exe: &Path, work_dir: &Path) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    unsafe {
        let hr_init = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let did_init = hr_init == 0 || hr_init == 1;

        let mut link_ptr: *mut c_void = ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_SHELL_LINK,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut link_ptr,
        );
        if hr < 0 || link_ptr.is_null() {
            if did_init {
                CoUninitialize();
            }
            return Err(format!("CoCreateInstance(ShellLink) failed: 0x{hr:08x}"));
        }

        let vtbl = &*(*(link_ptr as *const *const IShellLinkWVtbl));
        let target_w = wide(&target_exe.to_string_lossy());
        let dir_w = wide(&work_dir.to_string_lossy());
        let desc_w = wide("Relay — Auto Clicker & Macro Studio");

        let hr_path = (vtbl.set_path)(link_ptr, target_w.as_ptr());
        if hr_path < 0 {
            (vtbl.base.release)(link_ptr);
            if did_init {
                CoUninitialize();
            }
            return Err(format!("IShellLinkW::SetPath failed: 0x{hr_path:08x}"));
        }
        (vtbl.set_working_directory)(link_ptr, dir_w.as_ptr());
        (vtbl.set_description)(link_ptr, desc_w.as_ptr());
        (vtbl.set_icon_location)(link_ptr, target_w.as_ptr(), 0);

        let mut pf_ptr: *mut c_void = ptr::null_mut();
        let hr_qi = (vtbl.base.query_interface)(link_ptr, &IID_IPERSIST_FILE, &mut pf_ptr);
        let save_res = if hr_qi >= 0 && !pf_ptr.is_null() {
            let pf_vtbl = &*(*(pf_ptr as *const *const IPersistFileVtbl));
            let lnk_w = wide(&lnk_path.to_string_lossy());
            let hr_save = (pf_vtbl.save)(pf_ptr, lnk_w.as_ptr(), 1);
            (pf_vtbl.base.release)(pf_ptr);
            if hr_save >= 0 {
                Ok(())
            } else {
                Err(format!("IPersistFile::Save failed: 0x{hr_save:08x}"))
            }
        } else {
            Err(format!(
                "QueryInterface(IPersistFile) failed: 0x{hr_qi:08x}"
            ))
        };

        (vtbl.base.release)(link_ptr);
        if did_init {
            CoUninitialize();
        }
        save_res
    }
}

fn format_display_icon(exe_str: &str) -> String {
    format!("\"{exe_str}\",0")
}

fn reg_set_sz(hkey: HKEY, name: Option<&str>, value: &str) -> Result<(), String> {
    let val_w = wide(value);
    let name_w = name.map(wide);
    let name_ptr = name_w.as_ref().map(|v| v.as_ptr()).unwrap_or(ptr::null());
    let res = unsafe {
        RegSetValueExW(
            hkey,
            name_ptr,
            0,
            REG_SZ,
            val_w.as_ptr() as *const u8,
            (val_w.len() * 2) as u32,
        )
    };
    if res != 0 {
        return Err(format!(
            "Registry write failed ({}): {res}",
            name.unwrap_or("(Default)")
        ));
    }
    Ok(())
}

fn reg_set_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
    let name_w = wide(name);
    let res = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_DWORD,
            &value as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if res != 0 {
        return Err(format!("Registry write failed ({name}): {res}"));
    }
    Ok(())
}

fn reg_open_or_create(subkey: &str) -> Result<HKEY, String> {
    let sub_w = wide(subkey);
    let mut hkey: HKEY = ptr::null_mut();
    let res = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub_w.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        )
    };
    if res != 0 || hkey.is_null() {
        return Err(format!("Registry create failed ({subkey}): {res}"));
    }
    Ok(hkey)
}

/// Registers Relay as a recognized per-user Windows application:
/// - Start Menu shortcut (immediately indexed by Windows Search)
/// - `App Paths\Relay.exe` (Win+R / shell launch)
/// - `Uninstall\Relay` (Windows Settings -> Apps -> Installed apps with `--uninstall`)
pub fn register_windows_app(exe_path: &Path) -> Result<(), String> {
    let work_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    let lnk = start_menu_shortcut_path().ok_or_else(|| "APPDATA not set".to_string())?;
    create_shortcut_lnk(&lnk, exe_path, work_dir)?;

    let exe_str = exe_path.to_string_lossy().to_string();
    let dir_str = work_dir.to_string_lossy().to_string();
    let size_kb = fs::metadata(exe_path)
        .map(|m| (m.len() / 1024).max(1) as u32)
        .unwrap_or(9400);

    // 1. App Paths
    let hk = reg_open_or_create(r"Software\Microsoft\Windows\CurrentVersion\App Paths\Relay.exe")?;
    let r1 = (|| -> Result<(), String> {
        reg_set_sz(hk, None, &exe_str)?;
        reg_set_sz(hk, Some("Path"), &dir_str)?;
        Ok(())
    })();
    unsafe { RegCloseKey(hk) };
    r1?;

    // 2. Installed Apps (HKCU Uninstall)
    let hk = reg_open_or_create(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Relay")?;
    let r2 = (|| -> Result<(), String> {
        reg_set_sz(hk, Some("DisplayName"), "Relay")?;
        reg_set_sz(hk, Some("DisplayVersion"), CURRENT_VERSION)?;
        reg_set_sz(hk, Some("Publisher"), "SanderNL10")?;
        reg_set_sz(hk, Some("DisplayIcon"), &format_display_icon(&exe_str))?;
        reg_set_sz(hk, Some("InstallLocation"), &dir_str)?;
        reg_set_sz(
            hk,
            Some("UninstallString"),
            &format!("\"{exe_str}\" --uninstall"),
        )?;
        reg_set_sz(
            hk,
            Some("URLInfoAbout"),
            "https://github.com/SanderNL10/Relay",
        )?;
        reg_set_dword(hk, "EstimatedSize", size_kb)?;
        reg_set_dword(hk, "NoModify", 1)?;
        reg_set_dword(hk, "NoRepair", 1)?;
        Ok(())
    })();
    unsafe { RegCloseKey(hk) };
    r2?;

    Ok(())
}

/// Removes Start Menu shortcut and per-user Windows App / Installed Apps registry entries.
pub fn unregister_windows_app() -> Result<(), String> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    if let Some(lnk) = start_menu_shortcut_path() {
        if let Err(e) = fs::remove_file(lnk) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("Could not remove Start Menu shortcut: {e}"));
            }
        }
    }
    for sub in [
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Relay",
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\Relay.exe",
    ] {
        let sub_w = wide(sub);
        let res = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, sub_w.as_ptr()) };
        if res != 0 && res != ERROR_FILE_NOT_FOUND {
            return Err(format!("Registry delete failed ({sub}): {res}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_display_icon_path() {
        assert_eq!(
            format_display_icon(r"C:\Users\First Last\Relay\Relay.exe"),
            r#""C:\Users\First Last\Relay\Relay.exe",0"#
        );
    }

    #[test]
    fn detects_dev_and_test_binaries() {
        assert!(is_dev_or_test_binary(Path::new(
            r"C:\repo\app\target\debug\deps\Relay-abc.exe"
        )));
        assert!(is_dev_or_test_binary(Path::new(
            r"C:\repo\app\target\debug\Relay.exe"
        )));
        assert!(!is_dev_or_test_binary(Path::new(
            r"C:\Users\Sander\Downloads\Relay\Relay.exe"
        )));
    }
}
