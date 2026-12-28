//! Dynamic Win32 `.dll` host for Relay v3 cloud plugins.

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock, RwLock};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, LASTINPUTINFO, MOUSEEVENTF_MOVE, MOUSEINPUT,
};

use crate::plugin_abi::{
    FloatingBarService, HumanizeService, MultiSpotService, PluginManifest, RelayHostApi,
    RelayPluginEntryFn, RelayPluginVTable, RelaySlice, SchedulerService, ScreenTriggerService,
    ThemesService, RELAY_PLUGIN_ABI_VERSION, RELAY_PLUGIN_ENTRY_SYMBOL,
};
use crate::plugin_cloud::validate_plugin_id;
use crate::plugins;

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_LOG_BYTES: usize = 4 * 1024;

/// The service table of one official plugin, while its DLL is loaded.
pub struct ServiceSlot(RwLock<LoadedService>);

struct LoadedService {
    /// Goes up on every load, so handles made by an earlier load are recognised as stale.
    generation: u64,
    table: *const c_void,
}

// SAFETY: the tables are immutable statics inside the DLL; the lock keeps the DLL loaded while in use.
unsafe impl Send for LoadedService {}
unsafe impl Sync for LoadedService {}

impl ServiceSlot {
    const fn new() -> Self {
        Self(RwLock::new(LoadedService { generation: 0, table: std::ptr::null() }))
    }

    /// Waits until no call into the plugin is running, then swaps the table.
    fn set(&self, table: *const c_void) {
        let mut slot = self.0.write().unwrap_or_else(|e| e.into_inner());
        slot.table = table;
        if !table.is_null() {
            slot.generation += 1;
        }
    }
}

/// Links a service table type to the plugin that provides it.
pub trait Service: Sized + 'static {
    const PLUGIN: &'static str;
    fn slot() -> &'static ServiceSlot;

    /// Runs `f` while the plugin is guaranteed to stay loaded; `None` when it is not installed.
    fn call<R>(f: impl FnOnce(&Self) -> R) -> Option<R> {
        let slot = Self::slot().0.read().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `load_and_enable` only stores the table that belongs to `PLUGIN`.
        unsafe { (slot.table as *const Self).as_ref() }.map(f)
    }
}

macro_rules! services {
    ($($ty:ident => $id:path),* $(,)?) => {
        $(impl Service for $ty {
            const PLUGIN: &'static str = $id;
            fn slot() -> &'static ServiceSlot {
                static SLOT: ServiceSlot = ServiceSlot::new();
                &SLOT
            }
        })*

        fn service_slot(id: &str) -> Option<&'static ServiceSlot> {
            $(if id == <$ty as Service>::PLUGIN {
                return Some(<$ty as Service>::slot());
            })*
            None
        }
    };
}

services! {
    ScreenTriggerService => plugins::PLUGIN_SCREEN_TRIGGER,
    FloatingBarService => plugins::PLUGIN_FLOATING_BAR,
    MultiSpotService => plugins::PLUGIN_MULTI_SPOT,
    HumanizeService => plugins::PLUGIN_HUMANIZE,
    ThemesService => plugins::PLUGIN_THEMES,
    SchedulerService => plugins::PLUGIN_SCHEDULER,
}

/// An object created inside a plugin. Calls do nothing once that plugin has been unloaded.
pub struct Handle<S: Service> {
    ptr: *mut c_void,
    generation: u64,
    free: fn(&S, *mut c_void),
}

// SAFETY: a handle has one owner, and plugins only tie objects to a thread where documented.
unsafe impl<S: Service> Send for Handle<S> {}

impl<S: Service> Handle<S> {
    pub fn new(create: impl FnOnce(&S) -> *mut c_void, free: fn(&S, *mut c_void)) -> Option<Self> {
        let slot = S::slot().0.read().unwrap_or_else(|e| e.into_inner());
        let service = unsafe { (slot.table as *const S).as_ref() }?;
        let ptr = create(service);
        (!ptr.is_null()).then_some(Self { ptr, generation: slot.generation, free })
    }

    pub fn call<R>(&self, f: impl FnOnce(&S, *mut c_void) -> R) -> Option<R> {
        let slot = S::slot().0.read().unwrap_or_else(|e| e.into_inner());
        if slot.generation != self.generation {
            return None;
        }
        unsafe { (slot.table as *const S).as_ref() }.map(|service| f(service, self.ptr))
    }
}

impl<S: Service> Drop for Handle<S> {
    fn drop(&mut self) {
        self.call(self.free);
    }
}

fn settings_store() -> &'static Mutex<HashMap<(String, String), String>> {
    static STORE: OnceLock<Mutex<HashMap<(String, String), String>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "C" fn host_log(level: u32, msg: RelaySlice) {
    if msg.is_empty() {
        return;
    }
    let bytes = unsafe { msg.as_bytes() };
    let msg = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_LOG_BYTES)]);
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
    plugin_id: RelaySlice,
    key: RelaySlice,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    let name = unsafe { (plugin_id.to_text(), key.to_text()) };
    let Ok(guard) = settings_store().lock() else {
        return 0;
    };
    let Some(val) = guard.get(&name).map(|v| v.as_bytes()) else {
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
            if let Some(slot) = service_slot(id) {
                let table = unsafe { (vt.service)() };
                if table.is_null() {
                    unsafe { (vt.shutdown)() };
                    return Err(format!("Plugin '{}' has no service table", id));
                }
                slot.set(table);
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
        if let Some(slot) = service_slot(id) {
            slot.set(std::ptr::null());
        }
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
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        self.unload_all();
    }
}

/// Every plugin built from `plugins/`, loaded for one test. Tests that use plugins run one at a
/// time, because a process can only have one copy of a plugin active.
#[cfg(test)]
pub(crate) struct DevPlugins {
    pub host: PluginHost,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl DevPlugins {
    /// Takes the lock without loading anything.
    pub fn none() -> Self {
        static LOCK: Mutex<()> = Mutex::new(());
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        Self { host: PluginHost::new(), _lock }
    }

    pub fn all() -> Self {
        let mut dev = Self::none();
        for meta in plugins::REGISTRY {
            dev.host.load_and_enable(meta.id, &Self::dll(meta.id)).unwrap();
        }
        dev
    }

    pub fn dll(id: &str) -> std::path::PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../plugins/target/release/relay_{id}.dll"));
        assert!(path.is_file(), "build the plugins first: cargo build --release in plugins/");
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_starts_empty_and_rejects_missing_dll() {
        let mut host = PluginHost::new();
        let missing = Path::new("nonexistent_plugin_12345.dll");
        assert!(host.load_and_enable("test_plugin", missing).is_err());
        assert!(!host.unload("test_plugin"));
    }

    #[test]
    fn services_exist_only_while_loaded_and_old_handles_go_stale() {
        let new_renderer = || {
            Handle::<ThemesService>::new(
                |s| unsafe { (s.renderer_new)(32, 32) },
                |s, p| unsafe { (s.renderer_free)(p) },
            )
        };
        let step = |h: &Handle<ThemesService>| {
            h.call(|s, p| unsafe { (s.renderer_step)(p, 1, 0.05, 0).len })
        };
        let mut dev = DevPlugins::none();
        assert!(new_renderer().is_none());

        let dll = DevPlugins::dll("themes");
        dev.host.load_and_enable("themes", &dll).unwrap();
        let old = new_renderer().unwrap();
        assert_eq!(step(&old), Some(32 * 32 * 4));

        dev.host.unload("themes");
        assert_eq!(step(&old), None);
        dev.host.load_and_enable("themes", &dll).unwrap();
        assert_eq!(step(&old), None, "a handle from an earlier load must never be used");
        assert_eq!(step(&new_renderer().unwrap()), Some(32 * 32 * 4));
    }

    #[test]
    fn every_plugin_reloads_and_its_thread_can_exit() {
        let _ = std::thread::spawn(|| {
            for _ in 0..3 {
                let dev = DevPlugins::all();
                let bar = crate::hud::FloatingBar::open(-4000, -4000, |_| {}).unwrap();
                bar.edit(|s| s.metrics = "1 click".into());
                bar.show();
                assert!(bar.is_visible());
                drop(bar);
                drop(dev);
            }
        })
        .join()
        .unwrap();
    }
}
