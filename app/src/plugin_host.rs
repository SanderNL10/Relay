//! Dynamic Win32 `.dll` host for Relay v3 cloud plugins.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, LASTINPUTINFO, MOUSEEVENTF_MOVE, MOUSEINPUT,
};

use crate::plugin_abi::{
    PluginManifest, RelayHostApi, RelayPluginEntryFn, RelayPluginVTable, RELAY_PLUGIN_ABI_VERSION,
    RELAY_PLUGIN_ENTRY_SYMBOL,
};
use crate::plugin_cloud::validate_plugin_id;

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_LOG_BYTES: usize = 4 * 1024;

// shortcut: RelayHostApi v1 get_setting lacks plugin_id; store per-(id, key) and match key on callback.
// Upgrade to a per-plugin context pointer or plugin_id parameter in ABI v2.
fn settings_store() -> &'static Mutex<HashMap<(String, String), String>> {
    static STORE: OnceLock<Mutex<HashMap<(String, String), String>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "C" fn host_log(level: u32, msg_ptr: *const u8, msg_len: usize) {
    if msg_ptr.is_null() || msg_len == 0 {
        return;
    }
    let len = msg_len.min(MAX_LOG_BYTES);
    let bytes = unsafe { std::slice::from_raw_parts(msg_ptr, len) };
    let msg = String::from_utf8_lossy(bytes);
    eprintln!("[plugin:{level}] {msg}");
}

unsafe extern "C" fn host_send_mouse_move_rel(dx: i32, dy: i32) {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32);
    }
}

unsafe extern "C" fn host_send_key_tap(vk: u16) {
    if vk == 0 {
        return;
    }
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: 0,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

unsafe extern "C" fn host_get_idle_ms() -> u64 {
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return 0;
    }
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(lii.dwTime) as u64
}

unsafe extern "C" fn host_get_setting(
    key_ptr: *const u8,
    key_len: usize,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    if key_ptr.is_null() || key_len == 0 {
        return 0;
    }
    let key_bytes = unsafe { std::slice::from_raw_parts(key_ptr, key_len.min(256)) };
    let Ok(key) = std::str::from_utf8(key_bytes) else {
        return 0;
    };
    let Ok(guard) = settings_store().lock() else {
        return 0;
    };
    let Some(val) = guard
        .iter()
        .find(|((_, k), _)| k == key)
        .map(|(_, v)| v.as_bytes())
    else {
        return 0;
    };
    if out_ptr.is_null() || out_cap == 0 {
        return val.len();
    }
    let n = val.len().min(out_cap);
    unsafe {
        std::ptr::copy_nonoverlapping(val.as_ptr(), out_ptr, n);
    }
    n
}

static HOST_API: RelayHostApi = RelayHostApi {
    abi_version: RELAY_PLUGIN_ABI_VERSION,
    log: Some(host_log),
    send_mouse_move_rel: Some(host_send_mouse_move_rel),
    send_key_tap: Some(host_send_key_tap),
    get_idle_ms: Some(host_get_idle_ms),
    get_setting: Some(host_get_setting),
};

struct LoadedPlugin {
    module: HMODULE,
    vtable: *const RelayPluginVTable,
    manifest: PluginManifest,
}

// HMODULE and static plugin vtable pointers are only accessed through `&mut PluginHost`.
unsafe impl Send for LoadedPlugin {}

#[derive(Default)]
pub struct PluginHost {
    loaded: HashMap<String, LoadedPlugin>,
}

impl PluginHost {
    pub fn new() -> Self {
        Self {
            loaded: HashMap::new(),
        }
    }

    pub fn load_and_enable(&mut self, id: &str, dll_path: &Path) -> Result<PluginManifest, String> {
        validate_plugin_id(id)?;
        if !dll_path.is_file() {
            return Err(format!("Plugin DLL not found: {}", dll_path.display()));
        }
        if self.loaded.contains_key(id) {
            self.unload(id);
        }

        let path_w = wide(&dll_path.to_string_lossy());
        let module = unsafe { LoadLibraryW(path_w.as_ptr()) };
        if module.is_null() {
            return Err(format!("LoadLibraryW failed for '{}'", id));
        }

        let init_res = (|| -> Result<(*const RelayPluginVTable, PluginManifest), String> {
            let sym = unsafe { GetProcAddress(module, RELAY_PLUGIN_ENTRY_SYMBOL.as_ptr()) };
            let Some(sym_fn) = sym else {
                return Err(format!("Plugin '{}' missing relay_plugin_entry export", id));
            };
            let entry: RelayPluginEntryFn = unsafe { std::mem::transmute(sym_fn) };
            let vtable = unsafe { entry() };
            if vtable.is_null() {
                return Err(format!("Plugin '{}' returned null vtable", id));
            }
            let vt = unsafe { &*vtable };
            if vt.abi_version != RELAY_PLUGIN_ABI_VERSION {
                return Err(format!(
                    "Plugin '{}' ABI mismatch (got {}, expected {})",
                    id, vt.abi_version, RELAY_PLUGIN_ABI_VERSION
                ));
            }

            let slice = unsafe { (vt.manifest_json)() };
            if slice.is_empty() || slice.len > MAX_MANIFEST_BYTES {
                return Err(format!("Plugin '{}' returned invalid manifest slice", id));
            }
            let json = unsafe { slice.as_bytes() };
            let manifest: PluginManifest = serde_json::from_slice(json)
                .map_err(|e| format!("Plugin '{}' invalid manifest JSON: {e}", id))?;
            if manifest.id != id {
                return Err(format!(
                    "Plugin manifest id '{}' does not match expected '{id}'",
                    manifest.id
                ));
            }

            if let Ok(mut store) = settings_store().lock() {
                for s in &manifest.settings {
                    if !s.default.is_empty() {
                        store
                            .entry((id.to_string(), s.key.clone()))
                            .or_insert_with(|| s.default.clone());
                    }
                }
            }

            let rc = unsafe { (vt.init)(&HOST_API) };
            if rc != 0 {
                return Err(format!("Plugin '{}' init failed with code {rc}", id));
            }
            Ok((vtable, manifest))
        })();

        match init_res {
            Ok((vtable, manifest)) => {
                self.loaded.insert(
                    id.to_string(),
                    LoadedPlugin {
                        module,
                        vtable,
                        manifest: manifest.clone(),
                    },
                );
                Ok(manifest)
            }
            Err(e) => {
                unsafe {
                    FreeLibrary(module);
                }
                Err(e)
            }
        }
    }

    pub fn unload(&mut self, id: &str) -> bool {
        let Some(plugin) = self.loaded.remove(id) else {
            return false;
        };
        unsafe {
            let vt = &*plugin.vtable;
            (vt.shutdown)();
            FreeLibrary(plugin.module);
        }
        true
    }

    pub fn unload_all(&mut self) {
        let ids: Vec<String> = self.loaded.keys().cloned().collect();
        for id in ids {
            self.unload(&id);
        }
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.loaded.contains_key(id)
    }

    pub fn seed_settings(&mut self, id: &str, settings: &BTreeMap<String, String>) {
        if let Ok(mut store) = settings_store().lock() {
            for (k, v) in settings {
                store.insert((id.to_string(), k.clone()), v.clone());
            }
        }
    }

    pub fn set_setting(&mut self, id: &str, key: &str, val: &str) -> Result<(), String> {
        if let Ok(mut store) = settings_store().lock() {
            store.insert((id.to_string(), key.to_string()), val.to_string());
        }
        let Some(plugin) = self.loaded.get(id) else {
            return Ok(());
        };
        let rc = unsafe {
            let vt = &*plugin.vtable;
            (vt.on_setting_changed)(key.as_ptr(), key.len(), val.as_ptr(), val.len())
        };
        if rc != 0 {
            return Err(format!("Plugin '{}' rejected setting '{key}' (code {rc})", id));
        }
        Ok(())
    }

    pub fn trigger_action(&mut self, id: &str, key: &str) -> Result<(), String> {
        let Some(plugin) = self.loaded.get(id) else {
            return Err(format!("Plugin '{}' is not loaded", id));
        };
        let rc = unsafe {
            let vt = &*plugin.vtable;
            (vt.on_action)(key.as_ptr(), key.len())
        };
        if rc != 0 {
            return Err(format!("Plugin '{}' action '{key}' failed (code {rc})", id));
        }
        Ok(())
    }

    pub fn list_manifests(&self) -> Vec<PluginManifest> {
        let mut out: Vec<PluginManifest> =
            self.loaded.values().map(|p| p.manifest.clone()).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        self.unload_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_starts_empty_and_rejects_missing_dll() {
        let mut host = PluginHost::new();
        assert!(host.list_manifests().is_empty());
        let missing = Path::new("nonexistent_plugin_12345.dll");
        assert!(host.load_and_enable("test_plugin", missing).is_err());
        assert!(!host.unload("test_plugin"));
    }
}
