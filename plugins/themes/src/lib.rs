use relay_plugin_sdk::{
    slice_from_static, RelayHostApi, RelayPluginVTable, RelaySlice, RELAY_PLUGIN_ABI_VERSION,
};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static MANIFEST: &str = r#"{"id":"themes","name":"Themes & Backgrounds","version":"1.0.0","description":"Presets, live weather/pixel scenes, and custom media.","author":"Relay","settings":[]}"#;

unsafe extern "C" fn manifest_json() -> RelaySlice {
    slice_from_static(MANIFEST)
}

unsafe extern "C" fn init(host: *const RelayHostApi) -> i32 {
    if host.is_null() {
        return -1;
    }
    if (*host).abi_version != RELAY_PLUGIN_ABI_VERSION {
        return -2;
    }
    ACTIVE.store(true, Ordering::SeqCst);
    0
}

unsafe extern "C" fn shutdown() {
    ACTIVE.store(false, Ordering::SeqCst);
}

unsafe extern "C" fn on_setting_changed(
    _key_ptr: *const u8,
    _key_len: usize,
    _val_ptr: *const u8,
    _val_len: usize,
) -> i32 {
    0
}

unsafe extern "C" fn on_action(_key_ptr: *const u8, _key_len: usize) -> i32 {
    0
}

static VTABLE: RelayPluginVTable = RelayPluginVTable {
    abi_version: RELAY_PLUGIN_ABI_VERSION,
    manifest_json,
    init,
    shutdown,
    on_setting_changed,
    on_action,
};

#[no_mangle]
pub extern "C" fn relay_plugin_entry() -> *const RelayPluginVTable {
    &VTABLE
}
