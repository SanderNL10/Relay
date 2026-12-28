//! C ABI contract shared between Relay v3 host and cloud `.dll` plugins.
//! Must match `plugins/relay-plugin-sdk/src/lib.rs` field-for-field.

use serde::{Deserialize, Serialize};

pub const RELAY_PLUGIN_ABI_VERSION: u32 = 1;
pub const RELAY_PLUGIN_ENTRY_SYMBOL: &[u8] = b"relay_plugin_entry\0";

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RelaySlice {
    pub ptr: *const u8,
    pub len: usize,
}

impl RelaySlice {
    pub fn is_empty(&self) -> bool {
        self.ptr.is_null() || self.len == 0
    }

    /// Reads the slice as UTF-8 bytes.
    ///
    /// # Safety
    /// Caller must ensure `ptr` is valid for `len` bytes for the duration of `'a`.
    pub unsafe fn as_bytes<'a>(&self) -> &'a [u8] {
        if self.is_empty() {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
    }

    /// Reads the slice as a UTF-8 string.
    ///
    /// # Safety
    /// Caller must ensure `ptr` is valid for `len` bytes for the duration of `'a`.
    #[allow(dead_code)]
    pub unsafe fn as_str<'a>(&self) -> Result<&'a str, std::str::Utf8Error> {
        std::str::from_utf8(unsafe { self.as_bytes() })
    }
}

#[repr(C)]
pub struct RelayHostApi {
    pub abi_version: u32,
    pub log: Option<unsafe extern "C" fn(level: u32, msg_ptr: *const u8, msg_len: usize)>,
    pub send_mouse_move_rel: Option<unsafe extern "C" fn(dx: i32, dy: i32)>,
    pub send_key_tap: Option<unsafe extern "C" fn(vk: u16)>,
    pub get_idle_ms: Option<unsafe extern "C" fn() -> u64>,
    pub get_setting: Option<
        unsafe extern "C" fn(
            key_ptr: *const u8,
            key_len: usize,
            out_ptr: *mut u8,
            out_cap: usize,
        ) -> usize,
    >,
}

#[repr(C)]
pub struct RelayPluginVTable {
    pub abi_version: u32,
    pub manifest_json: unsafe extern "C" fn() -> RelaySlice,
    pub init: unsafe extern "C" fn(host: *const RelayHostApi) -> i32,
    pub shutdown: unsafe extern "C" fn(),
    pub on_setting_changed: unsafe extern "C" fn(
        key_ptr: *const u8,
        key_len: usize,
        val_ptr: *const u8,
        val_len: usize,
    ) -> i32,
    pub on_action: unsafe extern "C" fn(key_ptr: *const u8, key_len: usize) -> i32,
}

pub type RelayPluginEntryFn = unsafe extern "C" fn() -> *const RelayPluginVTable;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifestSetting {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub kind: i32,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub action_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub settings: Vec<PluginManifestSetting>,
}
