//! Full-screen pick overlay: dims the desktop and shows a banner plus numbered spot markers,
//! so it is obvious you are picking. It swallows the clicks (they never reach the app below) and
//! queues them for the picker in `app/picker.rs`; Enter and Esc are caught the same way.
use crate::system::input::{is_own_window_foreground, is_vk_down};
use crate::system::wide;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    GdiFlush, GetDC, GetMonitorInfoW, GetTextExtentPoint32W, MonitorFromPoint, ReleaseDC,
    SelectObject, SetBkMode, SetTextColor, TextOutW, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HFONT, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(test)]
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetSystemMetrics,
    LoadCursorW, RegisterClassW, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx,
    UpdateLayeredWindow, HHOOK, IDC_CROSS, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_UP,
    SM_SWAPBUTTON, WH_KEYBOARD_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONUP, MA_NOACTIVATE, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WM_MOUSEACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

/// Darkness in each screen corner.
const VIG_CORNER: f32 = 0.55;
/// Banner and badge fill, sRGB 0xRRGGBB (#171717), and the pure-white accent for the newest spot.
const PANEL: u32 = 0x17_17_17;
const ACCENT: u32 = 0xFF_FF_FF;
/// How long the ring pulse around a newly added macro click runs.
pub const PULSE_TIME: Duration = Duration::from_millis(280);
/// Click point and progress 0..1 of the pulse.
type Pulse = ((i32, i32), f32);
/// Text colors: main, quieter status, and on the white tag of the newest spot.
const INK: u32 = 0xFA_FA_FA;
const INK_SOFT: u32 = 0xC8_C8_C8;
const INK_DARK: u32 = 0x09_09_0B;
/// Splits the banner text into a status and an instruction shown with a right-click icon.
pub const BANNER_SPLIT: char = '\t';

/// What the user did on the overlay, in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickEvent {
    LeftDown(i32, i32),
    LeftUp(i32, i32),
    RightUp(i32, i32),
    /// Enter or Esc was released.
    Finish,
}

thread_local! {
    // Queued so a tap shorter than one UI tick still counts; window and hook run on the UI thread.
    static EVENTS: RefCell<VecDeque<PickEvent>> = const { RefCell::new(VecDeque::new()) };
    static KEYS: Cell<KeyState> = const { Cell::new(KeyState { swallowed: 0, passed: 0 }) };
    static TYPING_WINDOW: Cell<bool> = const { Cell::new(false) };
}

fn push_event(event: PickEvent) {
    EVENTS.with_borrow_mut(|q| q.push_back(event));
}

pub fn take_events() -> VecDeque<PickEvent> {
    EVENTS.take()
}

pub fn clear_events() {
    EVENTS.with_borrow_mut(VecDeque::clear);
}

/// Set while the spot settings window is open, so Enter and Esc reach it when it has focus.
pub fn set_typing_window(open: bool) {
    TYPING_WINDOW.set(open);
}

/// Virtual key of the primary (or secondary) button; polled keys ignore the left-handed swap.
pub fn button_vk(primary: bool) -> i32 {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if primary != swapped { 0x01 } else { 0x02 }
}

/// Signed 16-bit halves: monitors left of or above the primary one have negative positions.
fn point_from_lparam(l: LPARAM) -> (i32, i32) {
    (i32::from(l as u16 as i16), i32::from((l >> 16) as u16 as i16))
}

/// Which of Enter (bit 1) and Esc (bit 2) are held, and whether their press was ours.
#[derive(Clone, Copy, Default)]
struct KeyState {
    swallowed: u8,
    passed: u8,
}

impl KeyState {
    /// Returns (swallow the key, finish the pick). A release always follows its press.
    fn step(&mut self, bit: u8, up: bool, pass: bool) -> (bool, bool) {
        if up {
            let ours = self.swallowed & bit != 0;
            self.swallowed &= !bit;
            self.passed &= !bit;
            (ours, ours)
        } else if self.passed & bit != 0 || (pass && self.swallowed & bit == 0) {
            self.passed |= bit;
            (false, false)
        } else {
            self.swallowed |= bit;
            (true, false)
        }
    }
}

const PICK_KEYS: [(u32, u8); 2] = [(0x0D, 1), (0x1B, 2)];

/// Shift, Ctrl or Win. Shift matters: a swallowed Shift+Esc would hide the emergency stop from polling.
fn modifier_held(down: impl Fn(i32) -> bool) -> bool {
    [0x10, 0x11, 0x5B, 0x5C].into_iter().any(down)
}

unsafe extern "system" fn key_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let key = &*(l as *const KBDLLHOOKSTRUCT);
        if let Some(&(_, bit)) = PICK_KEYS.iter().find(|k| k.0 == key.vkCode) {
            let up = key.flags & LLKHF_UP != 0;
            // Shortcuts such as Ctrl+Shift+Esc or Alt+Enter belong to Windows and other apps.
            let pass = key.flags & LLKHF_ALTDOWN != 0
                || modifier_held(is_vk_down)
                || (TYPING_WINDOW.get() && is_own_window_foreground());
            let mut state = KEYS.get();
            let (swallow, finish) = state.step(bit, up, pass);
            KEYS.set(state);
            if finish {
                push_event(PickEvent::Finish);
            }
            if swallow {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = point_from_lparam(l);
            let mut p = POINT { x, y };
            ClientToScreen(h, &mut p);
            push_event(match m {
                WM_LBUTTONDOWN => PickEvent::LeftDown(p.x, p.y),
                WM_LBUTTONUP => PickEvent::LeftUp(p.x, p.y),
                _ => PickEvent::RightUp(p.x, p.y),
            });
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Left, top and width of the monitor under the cursor.
fn cursor_monitor() -> Option<(i32, i32, i32)> {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let found = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info) != 0;
        let r = info.rcMonitor;
        found.then_some((r.left, r.top, r.right - r.left))
    }
}

struct FrozenBg {
    raw: Arc<[u32]>,
    dimmed: Vec<u32>,
}

/// Reusable offscreen DIB for the overlay. Created once per overlay (or once per size) so the
/// 25 ms hover/drag redraws do not allocate, zero and release megabytes of bitmap memory.
struct Surface {
    screen: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
    /// Precomputed corner vignette alpha plane for the non-frozen overlay (same size as the DIB).
    vignette: Option<Vec<u32>>,
    /// Mode rendered on the previous frame; `None` forces a full-surface background fill.
    prev_was_frozen: Option<bool>,
    /// Dirty rects painted in the previous frame, restored from bg before drawing the next frame.
    prev_dirty_rects: Vec<(i32, i32, i32, i32)>,
    texts: TextCache,
    /// Monitor that shows the banner (left, top, width); `None` means the primary one.
    banner_monitor: Option<(i32, i32, i32)>,
}

impl Surface {
    fn new(w: i32, h: i32) -> Option<Self> {
        let pixel_count = (w.max(0) as usize).checked_mul(h.max(0) as usize)?;
        if pixel_count == 0 || w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            if mem.is_null() {
                ReleaseDC(null_mut(), screen);
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut std::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                if !bmp.is_null() {
                    DeleteObject(bmp as _);
                }
                DeleteDC(mem);
                ReleaseDC(null_mut(), screen);
                return None;
            }
            let old_bmp = SelectObject(mem, bmp);
            Some(Self {
                screen,
                mem,
                bmp,
                old_bmp,
                bits: bits as *mut u32,
                w,
                h,
                vignette: None,
                prev_was_frozen: None,
                prev_dirty_rects: Vec::new(),
                texts: TextCache::default(),
                banner_monitor: None,
            })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old_bmp);
            DeleteObject(self.bmp as _);
            DeleteDC(self.mem);
            ReleaseDC(null_mut(), self.screen);
        }
    }
}

/// Text is drawn this many times larger and scaled down, because GDI's own smoothing looks jagged.
const TEXT_SCALE: i32 = 4;

/// Cached fonts, `TEXT_SCALE` times larger than they appear.
struct Fonts {
    /// Banner instruction and the icons of the spot bar.
    strong: HFONT,
    /// Banner status, like the number of clicks.
    regular: HFONT,
    /// Marker numbers.
    num: HFONT,
    dpi: i32,
}

impl Fonts {
    fn for_dpi(dpi: u32) -> Self {
        let dpi = dpi.max(96) as i32;
        let face = wide("Segoe UI");
        let font = |px: i32, weight: i32| unsafe {
            CreateFontW(-px * TEXT_SCALE * dpi / 96, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 4, 0, face.as_ptr())
        };
        Self { strong: font(15, 600), regular: font(15, 400), num: font(12, 600), dpi }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.strong, self.regular, self.num] {
            if !font.is_null() {
                unsafe { DeleteObject(font as _) };
            }
        }
    }
}

/// Smooth coverage (0..=255) of one line of text at its real size.
struct TextMask {
    w: i32,
    h: i32,
    alpha: Vec<u8>,
}

impl TextMask {
    fn new(text: &str, font: HFONT) -> Option<Self> {
        let chars: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(null_mut(), screen);
            if dc.is_null() {
                return None;
            }
            let old_font = SelectObject(dc, font);
            let mut size = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32, &mut size);
            let (w, h) = ((size.cx + TEXT_SCALE - 1) / TEXT_SCALE, (size.cy + TEXT_SCALE - 1) / TEXT_SCALE);
            let mut mask = None;
            if let Some(big) = Surface::new(w * TEXT_SCALE, h * TEXT_SCALE) {
                let old = SelectObject(big.mem, font);
                SetBkMode(big.mem, TRANSPARENT as i32);
                SetTextColor(big.mem, 0x00FF_FFFF);
                TextOutW(big.mem, 0, 0, chars.as_ptr(), chars.len() as i32);
                GdiFlush();
                SelectObject(big.mem, old);
                let src = std::slice::from_raw_parts(big.bits, (big.w * big.h) as usize);
                let mut alpha = Vec::with_capacity((w * h) as usize);
                for y in 0..h {
                    for x in 0..w {
                        let mut sum = 0;
                        for row in y * TEXT_SCALE..(y + 1) * TEXT_SCALE {
                            let start = (row * big.w + x * TEXT_SCALE) as usize;
                            sum += src[start..start + TEXT_SCALE as usize].iter().map(|p| (p >> 8) & 0xFF).sum::<u32>();
                        }
                        alpha.push((sum / (TEXT_SCALE * TEXT_SCALE) as u32) as u8);
                    }
                }
                mask = Some(Self { w, h, alpha });
            }
            SelectObject(dc, old_font);
            DeleteDC(dc);
            mask
        }
    }
}

/// Text already drawn once, by font and content.
#[derive(Default)]
struct TextCache(HashMap<(usize, String), Rc<TextMask>>);

impl TextCache {
    fn get(&mut self, text: &str, font: HFONT) -> Option<Rc<TextMask>> {
        // Sizes in the banner change while dragging, so do not keep every one of them.
        if self.0.len() > 200 {
            self.0.clear();
        }
        let key = (font as usize, text.to_string());
        if let Some(mask) = self.0.get(&key) {
            return Some(Rc::clone(mask));
        }
        let mask = Rc::new(TextMask::new(text, font)?);
        self.0.insert(key, Rc::clone(&mask));
        Some(mask)
    }
}

pub struct PickOverlay {
    hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    frozen: Option<FrozenBg>,
    surface: RefCell<Option<Surface>>,
    fonts: Fonts,
    hidden_after_failure: Cell<bool>,
    key_hook: HHOOK,
}

impl PickOverlay {
    pub fn show() -> Option<Self> {
        Self::create(None)
    }

    /// Shows a frozen screenshot overlay so moving UI elements stay still while selecting.
    pub fn show_frozen(snap: &crate::plugins::screen_trigger::ScreenSnapshot) -> Option<Self> {
        let len = (snap.w.max(0) as usize).saturating_mul(snap.h.max(0) as usize);
        if len == 0 || snap.pixels.len() != len {
            return Self::show();
        }
        // Share snap.pixels (already alpha=0xFF) via Arc to avoid duplicating raw pixels.
        let raw = Arc::clone(&snap.pixels);
        let mut dimmed = Vec::with_capacity(len);
        for &p in raw.iter() {
            let r = (((p >> 16) & 0xFF) * 145) >> 8;
            let g = (((p >> 8) & 0xFF) * 145) >> 8;
            let b = ((p & 0xFF) * 145) >> 8;
            dimmed.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
        }
        Self::create(Some((snap.vx, snap.vy, snap.w, snap.h, FrozenBg { raw, dimmed })))
    }

    fn create(frozen_in: Option<(i32, i32, i32, i32, FrozenBg)>) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let class = wide("RelayPickOverlay");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst,
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc); // fails harmlessly when already registered
            let (x, y, w, h, frozen) = match frozen_in {
                Some((fx, fy, fw, fh, bg)) => (fx, fy, fw, fh, Some(bg)),
                None => (
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                    None,
                ),
            };
            if w <= 0 || h <= 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let Some(mut surface) = Surface::new(w, h) else {
                DestroyWindow(hwnd);
                return None;
            };
            surface.banner_monitor = cursor_monitor();
            let dpi = GetDpiForWindow(hwnd);
            let mut o = Self {
                hwnd,
                x,
                y,
                w,
                h,
                frozen,
                surface: RefCell::new(Some(surface)),
                fonts: Fonts::for_dpi(dpi),
                hidden_after_failure: Cell::new(false),
                key_hook: null_mut(),
            };
            // First presentation must succeed before the window is shown; a layered window
            // without presented content is invisible yet still captures clicks.
            if !o.render_frame("", &[], None, None, None) {
                return None;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            clear_events();
            // A key already held (Enter may have started the pick) stays with the app that got it.
            let held = PICK_KEYS.iter().filter(|k| is_vk_down(k.0 as i32)).fold(0, |bits, k| bits | k.1);
            KEYS.set(KeyState { swallowed: 0, passed: held });
            TYPING_WINDOW.set(false);
            o.key_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), hinst, 0);
            Some(o)
        }
    }

    /// False once the window is hidden after a drawing failure and so gets no clicks.
    pub fn takes_clicks(&self) -> bool {
        !self.hidden_after_failure.get()
    }

    pub fn takes_keys(&self) -> bool {
        !self.key_hook.is_null()
    }

    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.w, self.h)
    }

    pub fn dpi(&self) -> u32 {
        self.fonts.dpi as u32
    }

    /// Redraws the overlay into its persistent surface and presents it at `(x, y)`.
    /// Returns false when the frame could not be presented to the layered window.
    fn render_frame(
        &self,
        title: &str,
        spots: &[(i32, i32)],
        drag_rect: Option<(i32, i32, i32, i32)>,
        selected_spot: Option<usize>,
        pulse: Option<Pulse>,
    ) -> bool {
        let mut guard = self.surface.borrow_mut();
        let Some(surface) = guard.as_mut() else {
            return false;
        };
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let self_hwnd = self.hwnd;
        let mut presented = false;
        let mut present = |screen: HDC, mem: HDC| unsafe {
            let dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            presented = UpdateLayeredWindow(
                self_hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA,
            ) != 0;
        };
        let spot_bar = selected_spot
            .and_then(|i| spots.get(i).copied())
            .map(|(sx, sy)| compute_spot_bar_rect_for_dpi(sx, sy, x, y, w, h, self.fonts.dpi as u32));
        render_core(
            surface,
            &self.fonts,
            x,
            y,
            title,
            spots,
            drag_rect,
            spot_bar,
            pulse,
            self.frozen.as_ref(),
            &mut present,
        );
        presented
    }

    /// Redraws the overlay, optionally showing the 5-icon Multi-Spot action bar above `selected_spot`.
    pub fn update_with_spot_bar(
        &self,
        title: &str,
        spots: &[(i32, i32)],
        drag_rect: Option<(i32, i32, i32, i32)>,
        selected_spot: Option<usize>,
        pulse: Option<Pulse>,
    ) {
        if self.render_frame(title, spots, drag_rect, selected_spot, pulse) {
            if self.hidden_after_failure.replace(false) {
                unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            }
        } else {
            // Never leave a stale layered frame displayed if presenting fails; a hidden
            // window does not swallow the user's clicks.
            if !self.hidden_after_failure.replace(true) {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            }
        }
    }
}

/// Draws the overlay for the virtual-screen box (`ox`, `oy`) into `surface`'s premultiplied DIB,
/// then hands the screen DC and the memory DC to `present`.
#[allow(clippy::too_many_arguments)]
fn render_core(
    surface: &mut Surface,
    fonts: &Fonts,
    ox: i32,
    oy: i32,
    title: &str,
    spots: &[(i32, i32)],
    drag_rect: Option<(i32, i32, i32, i32)>,
    spot_bar: Option<(i32, i32, i32, i32)>,
    pulse: Option<Pulse>,
    frozen: Option<&FrozenBg>,
    present: &mut dyn FnMut(HDC, HDC),
) {
    unsafe {
        let (w, h) = (surface.w, surface.h);
        let Some(pixel_count) = (w.max(0) as usize).checked_mul(h.max(0) as usize) else {
            return;
        };
        if pixel_count == 0 || surface.bits.is_null() {
            return;
        }
        let px = std::slice::from_raw_parts_mut(surface.bits, pixel_count);
        let (screen, mem) = (surface.screen, surface.mem);

        let s = fonts.dpi;
        let sc = |v: i32| v * s / 96;
        let scf = |v: f32| v * s as f32 / 96.0;
        let wu = w as usize;

        let restore_rects = |dst: &mut [u32], src: &[u32], rects: &[(i32, i32, i32, i32)]| {
            for &(dl, dt, dr, db) in rects {
                let l = dl.clamp(0, w) as usize;
                let t = dt.clamp(0, h) as usize;
                let r = dr.clamp(0, w) as usize;
                let b = db.clamp(0, h) as usize;
                if r > l && b > t {
                    for yy in t..b {
                        let row = yy * wu;
                        dst[row + l..row + r].copy_from_slice(&src[row + l..row + r]);
                    }
                }
            }
        };

        let active_frozen = frozen.filter(|b| b.dimmed.len() == px.len());
        let is_frozen = active_frozen.is_some();
        let full_reset = surface.prev_was_frozen != Some(is_frozen);

        if let Some(bg) = active_frozen {
            if full_reset {
                px.copy_from_slice(&bg.dimmed);
            } else {
                restore_rects(px, &bg.dimmed, &surface.prev_dirty_rects);
            }
            // Frozen screenshot: full brightness inside selection cutout.
            if let Some((dl, dt, dr, db)) = drag_rect {
                let l = (dl - ox).clamp(0, w) as usize;
                let t = (dt - oy).clamp(0, h) as usize;
                let r = (dr - ox).clamp(0, w) as usize;
                let b = (db - oy).clamp(0, h) as usize;
                if r > l && b > t {
                    for yy in t..b {
                        let row = yy * wu;
                        px[row + l..row + r].copy_from_slice(&bg.raw[row + l..row + r]);
                    }
                }
            }
        } else {
            // Corner vignette: each corner darkens radially; the rest stays clear (alpha 1 keeps it clickable).
            // The alpha plane only depends on the overlay size, so compute it once and reuse it.
            let mut rebuilt_vig = false;
            if surface.vignette.as_ref().map_or(true, |v| v.len() != px.len()) {
                let reach = (w.min(h) as f32 * 0.45).max(1.0);
                let mut vig = vec![0u32; px.len()];
                for y in 0..h {
                    let dy = y.min(h - 1 - y) as f32;
                    let row = &mut vig[(y * w) as usize..((y + 1) * w) as usize];
                    for (x, p) in row.iter_mut().enumerate() {
                        let dx = (x as i32).min(w - 1 - x as i32) as f32;
                        let t = ((dx * dx + dy * dy).sqrt() / reach).min(1.0);
                        let a = (VIG_CORNER * (1.0 - smooth(t))).max(1.0 / 255.0);
                        *p = ((a * 255.0) as u32) << 24;
                    }
                }
                surface.vignette = Some(vig);
                rebuilt_vig = true;
            }
            if let Some(vig) = surface.vignette.as_ref() {
                if full_reset || rebuilt_vig {
                    px.copy_from_slice(vig);
                } else {
                    restore_rects(px, vig, &surface.prev_dirty_rects);
                }
            }
        }
        surface.prev_was_frozen = Some(is_frozen);
        surface.prev_dirty_rects.clear();

        // Banner, centered on the monitor the pick started on.
        let (status, action) = match title.split_once(BANNER_SPLIT) {
            Some((status, action)) => (surface.texts.get(status, fonts.regular), surface.texts.get(action, fonts.strong)),
            None => (None, surface.texts.get(title, fonts.strong)),
        };
        let (pad, gap) = (sc(20), sc(16));
        let (icon_w, icon_gap) = if status.is_some() { (sc(12), sc(8)) } else { (0, 0) };
        let status_w = status.as_ref().map_or(0, |m| m.w + gap * 2);
        let bw = pad * 2 + status_w + icon_w + icon_gap + action.as_ref().map_or(0, |m| m.w);
        let bh = sc(44);
        let (mon_x, mon_y, mon_w) =
            surface.banner_monitor.unwrap_or_else(|| (0, 0, GetSystemMetrics(SM_CXSCREEN)));
        let (bl, bt) = (mon_x - ox + (mon_w - bw) / 2, mon_y - oy + sc(32));
        let rect = (bl as f32, bt as f32, (bl + bw) as f32, (bt + bh) as f32);
        let (blur, drop) = (scf(20.0), scf(6.0));
        let reach = (blur + drop) as i32 + 2;
        let area = (bl - reach, bt - reach, bl + bw + reach, bt + bh + reach);
        surface.prev_dirty_rects.push(area);
        shade(px, w, h, area.0, area.1, area.2, area.3, |x, y| {
            let shadow = sd_round_rect(x, y - drop, rect, scf(12.0)).max(0.0) / blur;
            [(0x000000, 0.2 * (1.0 - smooth(shadow.min(1.0)))), (0, 0.0)]
        });
        shade(px, w, h, bl - 1, bt - 1, bl + bw + 1, bt + bh + 1, |x, y| {
            let d = sd_round_rect(x, y, rect, scf(12.0));
            [(PANEL, cover(d)), (0xFFFFFF, cover((d + 0.5).abs() - 0.5) * 0.12)]
        });
        let mid = bt + bh / 2;
        let mut x = bl + pad;
        if let Some(mask) = &status {
            draw_text(px, w, h, mask, x, mid - mask.h / 2, INK_SOFT);
            x += mask.w + gap;
            shade(px, w, h, x, mid - sc(8), x + 1, mid + sc(8), |_, _| [(0xFFFFFF, 0.16), (0, 0.0)]);
            x += gap;
            draw_right_click(px, w, h, (x + icon_w / 2) as f32, mid as f32, scf(1.0));
            x += icon_w + icon_gap;
        }
        if let Some(mask) = &action {
            draw_text(px, w, h, mask, x, mid - mask.h / 2, INK);
        }

        // Live selection box (auto-select hover or drag box)
        if let Some((dl, dt, dr, db)) = drag_rect {
            let (l, t, r, b) = (dl - ox, dt - oy, dr - ox, db - oy);
            if r > l + 1 && b > t + 1 {
                surface.prev_dirty_rects.push((l - 3, t - 3, r + 3, b + 3));
                let drect = (l as f32, t as f32, r as f32, b as f32);
                let bw_px = scf(2.0);
                let (border_rgb, fill_a) = if is_frozen {
                    (0xFF_FF_FF, 0.0)
                } else {
                    (ACCENT, 0.12)
                };
                shade(
                    px,
                    w,
                    h,
                    l - 3,
                    t - 3,
                    r + 3,
                    b + 3,
                    |x, y| {
                        let d = sd_round_rect(x, y, drect, scf(3.0));
                        let fill = cover(d) * fill_a;
                        let border = cover(d.abs() - bw_px / 2.0);
                        let shadow_line = if is_frozen {
                            cover((d - bw_px).abs() - 0.75) * 0.55
                        } else {
                            0.0
                        };
                        [(0x000000, shadow_line), (border_rgb, fill.max(border))]
                    },
                );
            }
        }

        let dot_r = scf(11.0);
        // Ring that leaves a newly added click and fades.
        if let Some(((cx, cy), t)) = pulse {
            let (mx, my) = ((cx - ox) as f32 + 0.5, (cy - oy) as f32 + 0.5);
            let grow = 1.0 - (1.0 - t).powi(3);
            let radius = dot_r + (scf(26.0) - dot_r) * grow;
            let fade = (1.0 - t).powi(2);
            let r = scf(28.0) as i32 + 4;
            let area = (mx as i32 - r, my as i32 - r, mx as i32 + r, my as i32 + r);
            surface.prev_dirty_rects.push(area);
            shade(px, w, h, area.0, area.1, area.2, area.3, |x, y| {
                let line = (((x - mx).powi(2) + (y - my).powi(2)).sqrt() - radius).abs() - scf(1.0);
                [(0x000000, cover(line - scf(1.0)) * fade * 0.4), (ACCENT, cover(line) * fade)]
            });
        }

        // Spot markers: one numbered dot, centered on the exact point. The newest one is white.
        for (i, &(sx, sy)) in spots.iter().enumerate() {
            let Some(mask) = surface.texts.get(&(i + 1).to_string(), fonts.num) else { continue };
            let (mx, my) = ((sx - ox) as f32 + 0.5, (sy - oy) as f32 + 0.5);
            let half_w = dot_r.max(mask.w as f32 / 2.0 + scf(6.0)); // three digits need a wider dot
            let dot = (mx - half_w, my - dot_r, mx + half_w, my + dot_r);
            let area = (dot.0 as i32 - 2, dot.1 as i32 - 2, dot.2 as i32 + 3, dot.3 as i32 + 3);
            surface.prev_dirty_rects.push(area);
            let newest = i + 1 == spots.len();
            let (fill, edge, ink) = if newest { (ACCENT, 0x000000, INK_DARK) } else { (PANEL, 0xFFFFFF, INK) };
            shade(px, w, h, area.0, area.1, area.2, area.3, |x, y| {
                let d = sd_round_rect(x, y, dot, dot_r);
                // The edge keeps a dark dot visible on dark apps and a white one on white pages.
                [(edge, cover(d - scf(1.0)) * 0.35), (fill, cover(d))]
            });
            let (left, top) = (mx - mask.w as f32 / 2.0, my - mask.h as f32 / 2.0);
            draw_text(px, w, h, &mask, left.round() as i32, top.round() as i32, ink);
        }

        // 5-icon floating action bar above the selected Multi-Spot
        if let Some((bl, bt, br, bb)) = spot_bar {
            let (l, t, r, b) = (bl - ox, bt - oy, br - ox, bb - oy);
            let rect = (l as f32, t as f32, r as f32, b as f32);
            surface
                .prev_dirty_rects
                .push((l - 8, t - 8, r + 8, b + 8));
            shade(px, w, h, l - 4, t - 4, r + 4, b + 4, |x, y| {
                let d = sd_round_rect(x, y, rect, 10.0);
                [(PANEL, cover(d) * 0.96), (0xFFFFFF, cover(d.abs() - 0.6) * 0.16)]
            });
            let bar_w = r - l;
            let bar_h = b - t;
            let pad = (bar_h * 8 / SPOT_BAR_H).max(4);
            let slot_w = (bar_w - pad * 2) / 5;
            let labels = ["⚙", "⧉", "", "", "✕"];
            for (i, sym) in labels.iter().enumerate() {
                let cx = l + pad + (i as i32) * slot_w + slot_w / 2;
                let cy = t + bar_h / 2;
                if i == 2 {
                    // Draw a crisp DPI-scaled clipboard icon for Paste (avoids missing ⎀ glyph).
                    let u = ((bar_h as f32) / 36.0).max(1.0);
                    let stroke = (1.3 * u).max(1.0);
                    let hw = 4.5 * u;
                    let hh = 5.5 * u;
                    shade(
                        px,
                        w,
                        h,
                        (cx as f32 - hw - 2.0) as i32,
                        (cy as f32 - hh - 3.0) as i32,
                        (cx as f32 + hw + 2.0) as i32,
                        (cy as f32 + hh + 2.0) as i32,
                        |x, y| {
                            let d_body = sd_round_rect(
                                x,
                                y,
                                (
                                    cx as f32 - hw,
                                    cy as f32 - hh + 1.0 * u,
                                    cx as f32 + hw,
                                    cy as f32 + hh,
                                ),
                                1.6 * u,
                            );
                            let d_clip = sd_round_rect(
                                x,
                                y,
                                (
                                    cx as f32 - 2.4 * u,
                                    cy as f32 - hh - 1.2 * u,
                                    cx as f32 + 2.4 * u,
                                    cy as f32 - hh + 2.0 * u,
                                ),
                                1.0 * u,
                            );
                            [
                                (0xFFFFFF, cover(d_body.abs() - stroke * 0.5) * 0.92),
                                (0xFFFFFF, cover(d_clip) * 0.92),
                            ]
                        },
                    );
                    continue;
                }
                if i == 3 {
                    // Draw a crisp DPI-scaled 4-way move cross (avoids missing ✥ glyph).
                    let u = ((bar_h as f32) / 36.0).max(1.0);
                    let arm = 5.2 * u;
                    let th = 0.85 * u;
                    let tip = 2.6 * u;
                    let cxf = cx as f32;
                    let cyf = cy as f32;
                    shade(
                        px,
                        w,
                        h,
                        (cxf - arm - 3.0) as i32,
                        (cyf - arm - 3.0) as i32,
                        (cxf + arm + 3.0) as i32,
                        (cyf + arm + 3.0) as i32,
                        |x, y| {
                            let dx = (x - cxf).abs();
                            let dy = (y - cyf).abs();
                            let on_h = dx <= arm && dy <= th;
                            let on_v = dy <= arm && dx <= th;
                            let on_tip_h = dx >= arm - tip && dx <= arm && dy <= (arm - dx);
                            let on_tip_v = dy >= arm - tip && dy <= arm && dx <= (arm - dy);
                            let a = if on_h || on_v || on_tip_h || on_tip_v {
                                0.92
                            } else {
                                0.0
                            };
                            [(0xFFFFFF, a), (0xFFFFFF, 0.0)]
                        },
                    );
                    continue;
                }
                if let Some(mask) = surface.texts.get(sym, fonts.strong) {
                    let ink = if i == 4 { 0xFF_5C_5C } else { INK };
                    draw_text(px, w, h, &mask, cx - mask.w / 2, t + (bar_h - mask.h) / 2, ink);
                }
            }
        }

        present(screen, mem);
    }
}

/// Standalone renderer used by tests and previews: creates a one-shot surface and presents it.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render(
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
    title: &str,
    spots: &[(i32, i32)],
    drag_rect: Option<(i32, i32, i32, i32)>,
    pulse: Option<Pulse>,
    frozen: Option<&FrozenBg>,
    present: impl FnOnce(HDC, HDC),
) {
    let Some(mut surface) = Surface::new(w, h) else {
        return;
    };
    let fonts = Fonts::for_dpi(unsafe { GetDpiForSystem() });
    let mut once = Some(present);
    let mut call_once = |s: HDC, m: HDC| {
        if let Some(f) = once.take() {
            f(s, m);
        }
    };
    render_core(
        &mut surface,
        &fonts,
        ox,
        oy,
        title,
        spots,
        drag_rect,
        None,
        pulse,
        frozen,
        &mut call_once,
    );
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Anti-aliased coverage for a signed distance in pixels (inside < 0).
fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn sd_round_rect(x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), rad: f32) -> f32 {
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    let (hx, hy) = ((r - l) / 2.0 - rad, (b - t) / 2.0 - rad);
    let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}

/// Composites `f(x, y)` (two layers of sRGB 0xRRGGBB + coverage, lower first) over the
/// premultiplied BGRA buffer inside the clipped box.
#[allow(clippy::too_many_arguments)]
fn shade(
    px: &mut [u32],
    w: i32,
    h: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    f: impl Fn(f32, f32) -> [(u32, f32); 2],
) {
    for y in t.max(0)..b.min(h) {
        for x in l.max(0)..r.min(w) {
            let p = &mut px[(y * w + x) as usize];
            for (rgb, a) in f(x as f32 + 0.5, y as f32 + 0.5) {
                if a <= 0.0 {
                    continue;
                }
                let ch = |sh: u32| ((rgb >> sh) & 0xFF) as f32;
                let (sr, sg, sb) = (ch(16), ch(8), ch(0));
                let dch = |sh: u32| ((*p >> sh) & 0xFF) as f32;
                let k = 1.0 - a;
                let out = |src: f32, dst: f32| (src * a + dst * k).round().min(255.0) as u32;
                *p = (out(255.0, dch(24)) << 24)
                    | (out(sr, dch(16)) << 16)
                    | (out(sg, dch(8)) << 8)
                    | out(sb, dch(0));
            }
        }
    }
}

/// Blends a line of text with its top left corner at (`left`, `top`).
fn draw_text(px: &mut [u32], w: i32, h: i32, mask: &TextMask, left: i32, top: i32, rgb: u32) {
    shade(px, w, h, left, top, left + mask.w, top + mask.h, |x, y| {
        let at = (y as i32 - top) * mask.w + (x as i32 - left);
        [(rgb, f32::from(mask.alpha[at as usize]) / 255.0), (0, 0.0)]
    });
}

/// A small mouse with its right button lit, centered on (`cx`, `cy`). `u` is one unscaled pixel.
fn draw_right_click(px: &mut [u32], w: i32, h: i32, cx: f32, cy: f32, u: f32) {
    let body = (cx - 6.0 * u, cy - 8.5 * u, cx + 6.0 * u, cy + 8.5 * u);
    let split = cy - 1.0 * u;
    shade(px, w, h, body.0 as i32 - 1, body.1 as i32 - 1, body.2 as i32 + 2, body.3 as i32 + 2, |x, y| {
        let d = sd_round_rect(x, y, body, 6.0 * u);
        let outline = cover((d + 0.6 * u).abs() - 0.6 * u);
        let button = cover(d.max(cx - x).max(y - split));
        [(INK, outline), (INK, button)]
    });
}

impl Drop for PickOverlay {
    fn drop(&mut self) {
        if !self.key_hook.is_null() {
            unsafe { UnhookWindowsHookEx(self.key_hook) };
        }
        unsafe { DestroyWindow(self.hwnd) };
        clear_events();
        // Release GDI objects before the process tears down (surface DIB/DCs and cached fonts
        // also release themselves through their own Drop impls).
        self.surface.borrow_mut().take();
    }
}

/// Pure geometry helper for the 5-icon Multi-Spot floating bar placed directly above a spot.
/// Returns `(left, top, right, bottom)` in virtual-screen pixels.
pub const SPOT_BAR_W: i32 = 196;
pub const SPOT_BAR_H: i32 = 36;
pub const SPOT_BAR_GAP: i32 = 22;

/// Scales `(width, height, gap)` of the Multi-Spot bar for `dpi` (clamped at 96 DPI).
pub fn spot_bar_dims_for_dpi(dpi: u32) -> (i32, i32, i32) {
    let d = dpi.max(96) as i32;
    (
        (SPOT_BAR_W * d + 48) / 96,
        (SPOT_BAR_H * d + 48) / 96,
        (SPOT_BAR_GAP * d + 48) / 96,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotBarAction {
    Gear,
    Copy,
    Paste,
    Move,
    Trash,
}

pub fn compute_spot_bar_rect_for_dpi(
    spot_x: i32,
    spot_y: i32,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    dpi: u32,
) -> (i32, i32, i32, i32) {
    let (bw, bh, gap) = spot_bar_dims_for_dpi(dpi);
    let pad = (bh * 8 / SPOT_BAR_H).max(4);
    let min_x = vx + pad;
    let max_x = (vx + vw - bw - pad).max(min_x);
    let left = (spot_x - bw / 2).clamp(min_x, max_x);
    let mut top = spot_y - gap - bh;
    if top < vy + pad {
        top = (spot_y + gap).min((vy + vh - bh - pad).max(vy + pad));
    }
    (left, top, left + bw, top + bh)
}

#[cfg(test)]
pub fn compute_spot_bar_rect(
    spot_x: i32,
    spot_y: i32,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
) -> (i32, i32, i32, i32) {
    compute_spot_bar_rect_for_dpi(spot_x, spot_y, vx, vy, vw, vh, 96)
}

/// Returns which of the 5 bar icons contains `(px, py)` (0=Gear, 1=Copy, 2=Paste, 3=Move, 4=Trash).
pub fn hit_test_spot_bar(
    bar_rect: (i32, i32, i32, i32),
    px: i32,
    py: i32,
) -> Option<SpotBarAction> {
    let (l, t, r, b) = bar_rect;
    if px < l || px >= r || py < t || py >= b {
        return None;
    }
    let bar_h = (b - t).max(1);
    let pad = (bar_h * 8 / SPOT_BAR_H).max(4);
    let rel_x = px - l - pad;
    if rel_x < 0 {
        return None;
    }
    let slot_w = (((r - l) - pad * 2) / 5).max(1);
    let idx = (rel_x / slot_w).min(4);
    Some(match idx {
        0 => SpotBarAction::Gear,
        1 => SpotBarAction::Copy,
        2 => SpotBarAction::Paste,
        3 => SpotBarAction::Move,
        _ => SpotBarAction::Trash,
    })
}

/// Reorders `spots` so the spot at `idx` moves to 1-based position `desired_order`,
/// renumbering all spots consecutively `1..=N`.
pub fn apply_spot_order(spots: &mut Vec<crate::data::types::MultiSpot>, idx: usize, desired_order: u32) {
    if idx >= spots.len() || spots.is_empty() {
        return;
    }
    let item = spots.remove(idx);
    let target = (desired_order.saturating_sub(1) as usize).min(spots.len());
    spots.insert(target, item);
    for (i, s) in spots.iter_mut().enumerate() {
        s.order = (i + 1) as u32;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spot_bar_geometry_and_hit_test() {
        let rect = super::compute_spot_bar_rect(500, 400, 0, 0, 1920, 1080);
        assert_eq!(rect.2 - rect.0, super::SPOT_BAR_W);
        assert_eq!(rect.3 - rect.1, super::SPOT_BAR_H);
        assert!(rect.3 < 400, "bar sits above the spot");
        assert_eq!(
            super::hit_test_spot_bar(rect, rect.0 + 20, rect.1 + 18),
            Some(super::SpotBarAction::Gear)
        );
        assert_eq!(
            super::hit_test_spot_bar(rect, rect.0 + 56, rect.1 + 18),
            Some(super::SpotBarAction::Copy)
        );
        assert_eq!(
            super::hit_test_spot_bar(rect, rect.0 + 92, rect.1 + 18),
            Some(super::SpotBarAction::Paste)
        );
        assert_eq!(
            super::hit_test_spot_bar(rect, rect.0 + 128, rect.1 + 18),
            Some(super::SpotBarAction::Move)
        );
        assert_eq!(
            super::hit_test_spot_bar(rect, rect.0 + 168, rect.1 + 18),
            Some(super::SpotBarAction::Trash)
        );
        assert_eq!(super::hit_test_spot_bar(rect, 0, 0), None);
    }

    #[test]
    fn apply_spot_order_renumbers_cleanly() {
        let mut spots = vec![
            crate::data::types::MultiSpot { x: 10, order: 1, ..Default::default() },
            crate::data::types::MultiSpot { x: 20, order: 2, ..Default::default() },
            crate::data::types::MultiSpot { x: 30, order: 3, ..Default::default() },
        ];
        super::apply_spot_order(&mut spots, 2, 1);
        assert_eq!(spots.iter().map(|s| (s.x, s.order)).collect::<Vec<_>>(), vec![(30, 1), (10, 2), (20, 3)]);
    }

    /// Renders the overlay offscreen (no window) to `RELAY_HEADLESS_OUT/overlay_preview.bmp` when set.
    #[test]
    fn overlay_renders_headless() {
        let (w, h) = (1920, 1080);
        let mut alpha_mid = 0;
        super::render(
            0,
            0,
            w,
            h,
            "4 clicks added\tRight-click to finish",
            &[(520, 420), (900, 600), (1300, 480), (1300, 480)],
            None,
            Some(((1300, 480), 0.4)),
            None,
            |_, mem| unsafe {
                use windows_sys::Win32::Graphics::Gdi::*;
                let bmp = GetCurrentObject(mem, OBJ_BITMAP as u32);
                let mut ds: DIBSECTION = std::mem::zeroed();
                GetObjectW(
                    bmp,
                    std::mem::size_of::<DIBSECTION>() as i32,
                    &mut ds as *mut _ as _,
                );
                let px = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, (w * h) as usize);
                alpha_mid = px[(540 * w + 960) as usize] >> 24;
                assert!(
                    px[0] >> 24 > alpha_mid && px[(540 * w + 40) as usize] >> 24 == alpha_mid,
                    "only the corners darken"
                );
                if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
                    // Composite over dark, grey and white bands, so the preview shows the markers on each.
                    let mut out = Vec::with_capacity((w * h * 3) as usize);
                    for y in (0..h).rev() {
                        for x in 0..w {
                            let p = px[(y * w + x) as usize];
                            let a = (p >> 24) as f32 / 255.0;
                            let backdrop = [24.0, 110.0, 250.0][(x * 3 / w) as usize];
                            for sh in [0, 8, 16] {
                                out.push((((p >> sh) & 0xFF) as f32 + backdrop * (1.0 - a)) as u8);
                            }
                        }
                    }
                    let mut f = Vec::new();
                    let size = 54 + out.len() as u32;
                    f.extend_from_slice(b"BM");
                    for v in [size, 0, 54, 40, w as u32, h as u32] {
                        f.extend_from_slice(&v.to_le_bytes());
                    }
                    f.extend_from_slice(&1u16.to_le_bytes());
                    f.extend_from_slice(&24u16.to_le_bytes());
                    for _ in 0..6 {
                        f.extend_from_slice(&0u32.to_le_bytes());
                    }
                    f.extend_from_slice(&out);
                    std::fs::write(std::path::Path::new(&dir).join("overlay_preview.bmp"), f)
                        .unwrap();
                }
            },
        );
        assert!(
            alpha_mid > 0,
            "middle keeps non-zero alpha so clicks hit the overlay"
        );
    }

    #[test]
    fn queued_events_keep_order_and_negative_positions() {
        let lparam = ((-20i16 as u16 as u32) << 16 | (-1900i16 as u16 as u32)) as i32 as isize;
        assert_eq!(super::point_from_lparam(lparam), (-1900, -20));
        super::clear_events();
        super::push_event(super::PickEvent::LeftDown(1, 2));
        super::push_event(super::PickEvent::LeftUp(1, 2));
        assert_eq!(
            super::take_events(),
            [super::PickEvent::LeftDown(1, 2), super::PickEvent::LeftUp(1, 2)]
        );
        assert!(super::take_events().is_empty());
    }

    #[test]
    fn emergency_stop_chord_is_not_swallowed() {
        assert!(super::modifier_held(|vk| vk == 0x10), "Shift+Esc");
        assert!(!super::modifier_held(|_| false));
    }

    #[test]
    fn pick_keys_are_swallowed_in_pairs() {
        let mut keys = super::KeyState::default();
        assert_eq!(keys.step(1, false, false), (true, false));
        assert_eq!(keys.step(1, false, true), (true, false), "repeat stays ours");
        assert_eq!(keys.step(1, true, false), (true, true));
        assert_eq!(keys.step(2, false, true), (false, false));
        assert_eq!(keys.step(2, false, false), (false, false), "repeat of a passed press");
        assert_eq!(keys.step(2, true, false), (false, false));
        assert_eq!(keys.step(2, true, false), (false, false), "release without a press");
    }

    #[test]
    fn distance_helpers() {
        assert_eq!(super::cover(-2.0), 1.0);
        assert_eq!(super::cover(2.0), 0.0);
        assert!(super::sd_round_rect(50.0, 50.0, (0.0, 0.0, 100.0, 100.0), 10.0) < 0.0);
        assert!(super::sd_round_rect(1.0, 1.0, (0.0, 0.0, 100.0, 100.0), 10.0) > 0.0);
        // rounded corner is outside
    }

    #[test]
    fn frozen_overlay_renders_opaque_with_bright_cutout() {
        let (w, h) = (320, 200);
        let raw: std::sync::Arc<[u32]> = vec![0xFF_C8_C8_C8u32; (w * h) as usize].into();
        let dimmed = vec![0xFF_70_70_70u32; (w * h) as usize];
        let bg = super::FrozenBg { raw, dimmed };
        let mut inside_px = 0u32;
        let mut outside_px = 0u32;
        super::render(
            0,
            0,
            w,
            h,
            "Click to capture",
            &[],
            Some((100, 80, 200, 160)),
            None,
            Some(&bg),
            |_, mem| unsafe {
                use windows_sys::Win32::Graphics::Gdi::*;
                let bmp = GetCurrentObject(mem, OBJ_BITMAP as u32);
                let mut ds: DIBSECTION = std::mem::zeroed();
                GetObjectW(
                    bmp,
                    std::mem::size_of::<DIBSECTION>() as i32,
                    &mut ds as *mut _ as _,
                );
                let px = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, (w * h) as usize);
                inside_px = px[(120 * w + 150) as usize];
                outside_px = px[(190 * w + 20) as usize];
            },
        );
        assert_eq!(inside_px >> 24, 0xFF);
        assert_eq!(outside_px >> 24, 0xFF);
        assert!((inside_px & 0xFF) > (outside_px & 0xFF), "cutout should be brighter than dimmed bg");
    }

    #[test]
    fn dirty_rect_restore_clears_previous_drag_rect() {
        let (w, h) = (320, 200);
        let raw: std::sync::Arc<[u32]> = vec![0xFF_C8_C8_C8u32; (w * h) as usize].into();
        let dimmed = vec![0xFF_70_70_70u32; (w * h) as usize];
        let bg = super::FrozenBg { raw, dimmed };
        let mut surface = super::Surface::new(w, h).expect("surface");
        let fonts = super::Fonts::for_dpi(96);

        let mut old_px = 0u32;
        let mut new_px = 0u32;
        let mut noop = |_, _| {};
        // Frame 1: cutout on left
        super::render_core(
            &mut surface,
            &fonts,
            0,
            0,
            "Capture",
            &[],
            Some((20, 90, 90, 150)),
            None,
            None,
            Some(&bg),
            &mut noop,
        );
        // Frame 2: cutout moved to right; old rect must restore to dimmed bg
        let mut read_px = |_, mem| unsafe {
            use windows_sys::Win32::Graphics::Gdi::*;
            let bmp = GetCurrentObject(mem, OBJ_BITMAP as u32);
            let mut ds: DIBSECTION = std::mem::zeroed();
            GetObjectW(
                bmp,
                std::mem::size_of::<DIBSECTION>() as i32,
                &mut ds as *mut _ as _,
            );
            let px = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, (w * h) as usize);
            old_px = px[(120 * w + 55) as usize];
            new_px = px[(120 * w + 240) as usize];
        };
        super::render_core(
            &mut surface,
            &fonts,
            0,
            0,
            "Capture",
            &[],
            Some((200, 90, 280, 150)),
            None,
            None,
            Some(&bg),
            &mut read_px,
        );
        assert_eq!(old_px, 0xFF_70_70_70, "old drag rect must restore to dimmed bg");
        assert_eq!(new_px, 0xFF_C8_C8_C8, "new drag rect must show raw bg");
    }

    #[test]
    fn pulse_draws_a_ring_and_the_next_frame_clears_it() {
        let (w, h) = (320, 200);
        let mut surface = super::Surface::new(w, h).expect("surface");
        let fonts = super::Fonts::for_dpi(96);
        let mut ring_alpha = |pulse| {
            super::render_core(
                &mut surface, &fonts, 0, 0, "", &[], None, None, pulse, None, &mut |_, _| {},
            );
            let px = unsafe { std::slice::from_raw_parts(surface.bits, (w * h) as usize) };
            // At progress 0 the ring sits 11 px from the click.
            px[(140 * w + 171) as usize] >> 24
        };
        let before = ring_alpha(None);
        assert!(ring_alpha(Some(((160, 140), 0.0))) > before + 100);
        assert_eq!(ring_alpha(None), before);
    }
}
