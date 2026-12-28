pub const RELAY_PLUGIN_ABI_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RelaySlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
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
#[derive(Clone, Copy)]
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

pub fn slice_from_static(s: &'static str) -> RelaySlice {
    RelaySlice {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}
