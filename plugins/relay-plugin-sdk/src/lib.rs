//! C ABI shared by `Relay.exe` and its downloadable plugin DLLs.
//!
//! Both sides compile this crate, so the layouts below cannot drift apart. Any change to a
//! `#[repr(C)]` type or function signature must bump `RELAY_PLUGIN_ABI_VERSION`.

use std::ffi::c_void;

pub const RELAY_PLUGIN_ABI_VERSION: u32 = 2;
pub const RELAY_PLUGIN_ENTRY_SYMBOL: &[u8] = b"relay_plugin_entry\0";

/// Borrowed bytes; valid only for the duration documented by the function that passes it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RelaySlice {
    pub ptr: *const u8,
    pub len: usize,
}

// SAFETY: only `'static` manifest strings are stored in statics.
unsafe impl Sync for RelaySlice {}

impl RelaySlice {
    pub const fn new(s: &str) -> Self {
        Self { ptr: s.as_ptr(), len: s.len() }
    }

    pub fn is_empty(&self) -> bool {
        self.ptr.is_null() || self.len == 0
    }

    /// # Safety
    /// `ptr` must be valid for `len` bytes for `'a`.
    pub unsafe fn as_bytes<'a>(&self) -> &'a [u8] {
        if self.is_empty() {
            &[]
        } else {
            std::slice::from_raw_parts(self.ptr, self.len)
        }
    }

    /// # Safety
    /// Same as [`RelaySlice::as_bytes`].
    pub unsafe fn to_text(&self) -> String {
        String::from_utf8_lossy(self.as_bytes()).into_owned()
    }
}

#[repr(C)]
pub struct RelayHostApi {
    pub abi_version: u32,
    pub log: Option<unsafe extern "C" fn(level: u32, msg: RelaySlice)>,
    pub send_mouse_move_rel: Option<unsafe extern "C" fn(dx: i32, dy: i32)>,
    pub send_key_tap: Option<unsafe extern "C" fn(vk: u16)>,
    pub get_idle_ms: Option<unsafe extern "C" fn() -> u64>,
    pub get_setting: Option<
        unsafe extern "C" fn(
            plugin_id: RelaySlice,
            key: RelaySlice,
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
    pub on_setting_changed: unsafe extern "C" fn(key: RelaySlice, val: RelaySlice) -> i32,
    pub on_action: unsafe extern "C" fn(key: RelaySlice) -> i32,
    /// Pointer to the service table for this plugin's id (see below), or null.
    pub service: unsafe extern "C" fn() -> *const c_void,
}

pub type RelayPluginEntryFn = unsafe extern "C" fn() -> *const RelayPluginVTable;

// ─── Service tables: one per official plugin id ───

/// `screen_trigger`: screen capture, object cutout, image matching and Windows OCR.
#[repr(C)]
pub struct ScreenTriggerService {
    pub scanner_new: unsafe extern "C" fn() -> *mut c_void,
    pub scanner_free: unsafe extern "C" fn(*mut c_void),
    pub find_template:
        unsafe extern "C" fn(*mut c_void, area: RelayRect, tmpl: RelayImage, tol: u8, out: *mut RelayPoint) -> i32,
    /// 1 = found, 0 = not found, -1 = failed (`err` receives the reason).
    pub find_text: unsafe extern "C" fn(
        *mut c_void,
        area: RelayRect,
        needle: RelaySlice,
        case_sensitive: bool,
        out: *mut RelayPoint,
        err_ctx: *mut c_void,
        err: TextSink,
    ) -> i32,
    pub capture_screen:
        unsafe extern "C" fn(ctx: *mut c_void, sink: unsafe extern "C" fn(*mut c_void, x: i32, y: i32, RelayImage)) -> bool,
    /// Pixel bounds `(left, top, right, bottom)` of the object under `at`, all inclusive.
    pub auto_select: unsafe extern "C" fn(RelayImage, at: RelayPoint, out: *mut [i32; 4]) -> bool,
    /// Crops `area` (image coordinates) and removes the background.
    pub crop: unsafe extern "C" fn(
        RelayImage,
        area: RelayRect,
        auto_trim: bool,
        ctx: *mut c_void,
        sink: unsafe extern "C" fn(*mut c_void, RelayImage, cutout: bool),
    ) -> bool,
}

/// `humanize`: random variation for Mouse. `rng` is caller-owned state.
#[repr(C)]
pub struct HumanizeService {
    pub interval_ns: unsafe extern "C" fn(base_ns: f64, rng: *mut u64) -> u64,
    pub offset: unsafe extern "C" fn(radius: i32, rng: *mut u64) -> RelayPoint,
    pub hold_ns: unsafe extern "C" fn(interval_ns: u64, rng: *mut u64) -> u64,
}

/// `multi_spot`: click order across saved spots.
#[repr(C)]
pub struct MultiSpotService {
    /// Writes spot indices to `out` in click order.
    pub plan: unsafe extern "C" fn(orders: *const u32, len: usize, out: *mut usize),
    /// Returns the plan position to click now and advances `cursor`.
    pub next: unsafe extern "C" fn(len: usize, cursor: *mut usize) -> usize,
}

/// Where a background is drawn: two RGB pictures of exactly `width * height` pixels, the size of
/// the window, so showing them is a plain copy.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Backdrop {
    pub width: u32,
    pub height: u32,
    pub sharp: *mut u8,
    /// Blurred and mixed with `tint`; shown inside the panels like frosted glass.
    pub glass: *mut u8,
    /// `0xAARRGGBB`; the alpha is how strong the color is.
    pub tint: u32,
}

/// `themes`: animated scenes and custom image, GIF and video backgrounds.
#[repr(C)]
pub struct ThemesService {
    pub renderer_new: unsafe extern "C" fn(w: u32, h: u32) -> *mut c_void,
    pub renderer_free: unsafe extern "C" fn(*mut c_void),
    /// Returned RGBA pixels stay valid until the next call with the same renderer.
    pub renderer_step: unsafe extern "C" fn(*mut c_void, effect: u8, dt_sec: f32, dim_pct: u32) -> RelaySlice,
    /// Draws the next frame into a [`Backdrop`].
    pub renderer_draw: unsafe extern "C" fn(*mut c_void, effect: u8, dt_sec: f32, dim_pct: u32, out: *const Backdrop) -> bool,
    /// Same as `renderer_draw`, for one RGBA picture of `w * h` pixels.
    pub renderer_draw_picture:
        unsafe extern "C" fn(*mut c_void, rgba: RelaySlice, w: u32, h: u32, dim_pct: u32, out: *const Backdrop) -> bool,
    pub load_media: unsafe extern "C" fn(
        path: RelaySlice,
        opts: MediaOptions,
        ctx: *mut c_void,
        frame: unsafe extern "C" fn(*mut c_void, rgba: RelaySlice, w: u32, h: u32, delay_ms: u32),
        err: TextSink,
    ) -> bool,
}

/// `scheduler`: countdown and clock-time timers.
#[repr(C)]
pub struct SchedulerService {
    pub start: unsafe extern "C" fn(*const ScheduleEntry, len: usize, ctx: *mut c_void, ScheduleFn) -> *mut c_void,
    pub update: unsafe extern "C" fn(*mut c_void, *const ScheduleEntry, len: usize),
    /// Joins the timer thread, so `ctx` is unused once this returns.
    pub stop: unsafe extern "C" fn(*mut c_void),
}

/// `floating_bar`: the always-on-top bar window. Call only from Relay's UI thread.
#[repr(C)]
pub struct FloatingBarService {
    pub open: unsafe extern "C" fn(x: i32, y: i32, ctx: *mut c_void, BarEventFn) -> *mut c_void,
    pub update: unsafe extern "C" fn(*mut c_void, *const BarState),
    pub set_visible: unsafe extern "C" fn(*mut c_void, bool),
    pub is_visible: unsafe extern "C" fn(*mut c_void) -> bool,
    pub close: unsafe extern "C" fn(*mut c_void),
}

pub type TextSink = unsafe extern "C" fn(*mut c_void, RelaySlice);
/// `id` is the schedule id; `finished` is set when a one-shot schedule will not fire again.
pub type ScheduleFn = unsafe extern "C" fn(*mut c_void, id: u64, finished: bool);
pub type BarEventFn = unsafe extern "C" fn(*mut c_void, event: u32, x: i32, y: i32);

pub const BAR_TOGGLE_CLICKER: u32 = 0;
pub const BAR_TOGGLE_PLAY: u32 = 1;
pub const BAR_TOGGLE_RECORD: u32 = 2;
pub const BAR_OPEN_MAIN: u32 = 3;
pub const BAR_CLOSE: u32 = 4;
/// `x`, `y` carry the new window position.
pub const BAR_MOVED: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RelayPoint {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RelayRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// `0xAARRGGBB` pixels, `w * h` of them.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RelayImage {
    pub pixels: *const u32,
    pub w: u32,
    pub h: u32,
}

impl RelayImage {
    pub fn new(pixels: &[u32], w: u32, h: u32) -> Option<Self> {
        (pixels.len() == w as usize * h as usize).then_some(Self { pixels: pixels.as_ptr(), w, h })
    }

    /// # Safety
    /// `pixels` must be valid for `w * h` values for `'a`.
    pub unsafe fn as_slice<'a>(&self) -> &'a [u32] {
        let len = self.w as usize * self.h as usize;
        if self.pixels.is_null() || len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(self.pixels, len)
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MediaOptions {
    pub is_video: bool,
    pub max_w: u32,
    pub max_h: u32,
    pub fit_mode: u8,
    pub zoom: u32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub dim_pct: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleEntry {
    pub id: u64,
    /// 0 = countdown, 1 = clock time
    pub kind: u8,
    pub countdown_sec: u32,
    pub clock_hour: u8,
    pub clock_min: u8,
    pub repeat: bool,
    pub repeat_interval_sec: u32,
}

/// Everything the bar shows. Slices are only read during `update`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BarState {
    pub width: f32,
    pub status_kind: i32,
    pub show_status: bool,
    pub show_metrics: bool,
    pub show_clicker: bool,
    pub show_play: bool,
    pub show_record: bool,
    pub show_open: bool,
    pub is_running: bool,
    pub is_playing: bool,
    pub is_recording: bool,
    pub effects: bool,
    /// Theme colors, opaque `0xRRGGBB`.
    pub window_rgb: u32,
    pub btn_rgb: u32,
    pub btn_hover_rgb: u32,
    pub btn_press_rgb: u32,
    pub accent_rgb: u32,
    pub accent_hover_rgb: u32,
    pub on_accent_rgb: u32,
    pub font_scale: f32,
    pub font_weight: i32,
    pub font_family: RelaySlice,
    pub metrics: RelaySlice,
    pub hk_clicker: RelaySlice,
    pub hk_play: RelaySlice,
    pub hk_record: RelaySlice,
    pub tr_stop: RelaySlice,
    pub tr_click: RelaySlice,
    pub tr_play: RelaySlice,
    pub tr_rec: RelaySlice,
    pub tr_open: RelaySlice,
    pub tr_title: RelaySlice,
}

/// Exports `relay_plugin_entry` for a plugin with no custom settings or actions.
#[macro_export]
macro_rules! relay_plugin {
    (id: $id:literal, name: $name:literal, description: $desc:literal, service: $ty:ty = $service:expr $(,)?) => {
        static SERVICE: $ty = $service;

        const MANIFEST: &str = concat!(
            r#"{"id":""#, $id, r#"","name":""#, $name, r#"","version":""#, env!("CARGO_PKG_VERSION"),
            r#"","description":""#, $desc, r#"","author":"Relay","settings":[]}"#
        );

        unsafe extern "C" fn __manifest() -> $crate::RelaySlice {
            $crate::RelaySlice::new(MANIFEST)
        }
        unsafe extern "C" fn __init(host: *const $crate::RelayHostApi) -> i32 {
            if host.is_null() {
                -1
            } else if (*host).abi_version != $crate::RELAY_PLUGIN_ABI_VERSION {
                -2
            } else {
                0
            }
        }
        unsafe extern "C" fn __shutdown() {}
        unsafe extern "C" fn __on_setting(_: $crate::RelaySlice, _: $crate::RelaySlice) -> i32 {
            0
        }
        unsafe extern "C" fn __on_action(_: $crate::RelaySlice) -> i32 {
            0
        }
        unsafe extern "C" fn __service() -> *const ::std::ffi::c_void {
            &SERVICE as *const $ty as *const ::std::ffi::c_void
        }

        static VTABLE: $crate::RelayPluginVTable = $crate::RelayPluginVTable {
            abi_version: $crate::RELAY_PLUGIN_ABI_VERSION,
            manifest_json: __manifest,
            init: __init,
            shutdown: __shutdown,
            on_setting_changed: __on_setting,
            on_action: __on_action,
            service: __service,
        };

        #[no_mangle]
        pub extern "C" fn relay_plugin_entry() -> *const $crate::RelayPluginVTable {
            &VTABLE
        }
    };
}
