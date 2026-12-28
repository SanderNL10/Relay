//! Win32 window that shows the Slint-rendered bar.

use crate::{FloatingBarWindow, Fx, Mac, Tr};
use relay_plugin_sdk::{
    BarEventFn, BarState, BAR_CLOSE, BAR_MOVED, BAR_OPEN_MAIN, BAR_TOGGLE_CLICKER, BAR_TOGGLE_PLAY,
    BAR_TOGGLE_RECORD,
};
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel,
};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const HEIGHT: f32 = 44.0;
const FRAME_TIMER: usize = 1;
const FRAME_MS: u32 = 10;
/// Posted to ourselves, so a DPI change is never handled in the middle of a Slint callback.
const WM_APPLY_DPI: u32 = WM_APP + 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Bgrx {
    b: u8,
    g: u8,
    r: u8,
    x: u8,
}

impl TargetPixel for Bgrx {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let keep = 255 - color.alpha as u16;
        let mix = |old: u8, new: u8| (old as u16 * keep / 255) as u8 + new;
        self.b = mix(self.b, color.blue);
        self.g = mix(self.g, color.green);
        self.r = mix(self.r, color.red);
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { b, g, r, x: 255 }
    }
}

thread_local! {
    static NEW_ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct BarPlatform(Instant);

impl Platform for BarPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        NEW_ADAPTER.set(Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        self.0.elapsed()
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// This DLL's module handle, so Windows ties the window class to the plugin, not to Relay.exe.
fn module() -> HINSTANCE {
    let mut module = null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            wndproc as *const u16,
            &mut module,
        );
    }
    module
}

pub struct Bar {
    hwnd: Cell<HWND>,
    ui: FloatingBarWindow,
    adapter: Rc<MinimalSoftwareWindow>,
    pixels: RefCell<Vec<Bgrx>>,
    size: Cell<(u32, u32)>,
    width: Cell<f32>,
    tracking_leave: Cell<bool>,
    ctx: *mut c_void,
    on_event: BarEventFn,
}

impl Bar {
    pub fn open(x: i32, y: i32, ctx: *mut c_void, on_event: BarEventFn) -> Option<Rc<Self>> {
        // Fails when an earlier bar already set it, which is fine.
        let _ = slint::platform::set_platform(Box::new(BarPlatform(Instant::now())));
        let ui = FloatingBarWindow::new().ok()?;
        ui.show().ok()?;
        let bar = Rc::new(Self {
            hwnd: Cell::new(null_mut()),
            ui,
            adapter: NEW_ADAPTER.take()?,
            pixels: RefCell::default(),
            size: Cell::default(),
            width: Cell::new(432.0),
            tracking_leave: Cell::default(),
            ctx,
            on_event,
        });
        bar.connect();

        let class = wide("RelayFloatingBar");
        unsafe {
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module(),
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            // NOACTIVATE: clicking the bar must not take focus from the app being clicked.
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP,
                x,
                y,
                1,
                1,
                null_mut(),
                null_mut(),
                module(),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            bar.hwnd.set(hwnd);
            // Released in `close`.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(bar.clone()) as isize);
            let round = DWMWCP_ROUND;
            let no_border: u32 = 0xFFFF_FFFE;
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &no_border as *const _ as _, 4);
        }
        bar.apply_dpi();
        Some(bar)
    }

    fn connect(self: &Rc<Self>) {
        macro_rules! forward {
            ($($on:ident => $event:expr),*) => {$(
                let (ctx, on_event) = (self.ctx, self.on_event);
                self.ui.$on(move || unsafe { on_event(ctx, $event, 0, 0) });
            )*};
        }
        forward! {
            on_toggle_clicker => BAR_TOGGLE_CLICKER,
            on_toggle_play => BAR_TOGGLE_PLAY,
            on_toggle_record => BAR_TOGGLE_RECORD,
            on_open_main => BAR_OPEN_MAIN,
            on_close_hud => BAR_CLOSE
        }
        let weak = Rc::downgrade(self);
        self.ui.on_drag_delta(move |dx, dy| {
            if let Some(bar) = weak.upgrade() {
                let (rect, scale) = (bar.rect(), bar.scale());
                let (x, y) = (rect.left + (dx * scale) as i32, rect.top + (dy * scale) as i32);
                unsafe {
                    SetWindowPos(bar.hwnd.get(), null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.ui.on_drag_end(move || {
            if let Some(bar) = weak.upgrade() {
                let rect = bar.rect();
                unsafe { (bar.on_event)(bar.ctx, BAR_MOVED, rect.left, rect.top) };
            }
        });
    }

    fn rect(&self) -> RECT {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetWindowRect(self.hwnd.get(), &mut rect) };
        rect
    }

    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd.get()) }.max(96) as f32 / 96.0
    }

    fn apply_dpi(&self) {
        self.adapter.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: self.scale() });
        self.resize();
        self.refresh();
    }

    fn resize(&self) {
        let scale = self.scale();
        let (w, h) = ((self.width.get() * scale).ceil() as u32, (HEIGHT * scale).ceil() as u32);
        if self.size.replace((w, h)) == (w, h) {
            return;
        }
        *self.pixels.borrow_mut() = vec![Bgrx::default(); (w * h) as usize];
        self.adapter.set_size(PhysicalSize::new(w, h));
        self.adapter.window().request_redraw();
        unsafe {
            SetWindowPos(
                self.hwnd.get(),
                null_mut(),
                0,
                0,
                w as i32,
                h as i32,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn update(&self, s: &BarState) {
        let ui = &self.ui;
        let tr = ui.global::<Tr>();
        unsafe {
            tr.set_font_family(s.font_family.to_text().into());
            tr.set_stop(s.tr_stop.to_text().into());
            tr.set_click(s.tr_click.to_text().into());
            tr.set_play(s.tr_play.to_text().into());
            tr.set_rec(s.tr_rec.to_text().into());
            tr.set_open(s.tr_open.to_text().into());
            tr.set_hud_bar_title(s.tr_title.to_text().into());
            ui.set_metrics_text(s.metrics.to_text().into());
            ui.set_hk_clicker(s.hk_clicker.to_text().into());
            ui.set_hk_play(s.hk_play.to_text().into());
            ui.set_hk_record(s.hk_record.to_text().into());
        }
        tr.set_font_scale(s.font_scale);
        tr.set_weight_ui(s.font_weight);
        ui.global::<Fx>().set_on(s.effects);
        let mac = ui.global::<Mac>();
        let color = |v: u32| slint::Color::from_argb_encoded(0xFF00_0000 | v);
        mac.set_window(color(s.window_rgb));
        mac.set_btn_top(color(s.btn_rgb));
        mac.set_btn_hover_top(color(s.btn_hover_rgb));
        mac.set_btn_press(color(s.btn_press_rgb));
        mac.set_accent(color(s.accent_rgb));
        mac.set_accent_hover(color(s.accent_hover_rgb));
        mac.set_on_accent(color(s.on_accent_rgb));
        ui.set_status_kind(s.status_kind);
        ui.set_show_status(s.show_status);
        ui.set_show_metrics(s.show_metrics);
        ui.set_show_clicker_btn(s.show_clicker);
        ui.set_show_play_btn(s.show_play);
        ui.set_show_rec_btn(s.show_record);
        ui.set_show_open_btn(s.show_open);
        ui.set_is_running(s.is_running);
        ui.set_is_playing(s.is_playing);
        ui.set_is_recording(s.is_recording);
        ui.set_bar_width(s.width);
        self.width.set(s.width);
        self.resize();
        self.refresh();
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe { ShowWindow(self.hwnd.get(), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        self.refresh();
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd.get()) != 0 }
    }

    pub fn close(&self) {
        let hwnd = self.hwnd.get();
        unsafe {
            let raw = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const Bar;
            DestroyWindow(hwnd);
            if !raw.is_null() {
                drop(Rc::from_raw(raw));
            }
            // The class points at code in this DLL, which may be unloaded next.
            UnregisterClassW(wide("RelayFloatingBar").as_ptr(), module());
        }
        let _ = self.ui.hide();
    }

    /// Advances animations and redraws; keeps a frame timer only while something moves.
    fn refresh(&self) {
        slint::platform::update_timers_and_animations();
        let (w, _) = self.size.get();
        let drawn = self.adapter.draw_if_needed(|renderer| {
            renderer.render(&mut self.pixels.borrow_mut(), w as usize);
        });
        let moving = self.is_visible()
            && (self.adapter.window().has_active_animations()
                || slint::platform::duration_until_next_timer_update().is_some());
        unsafe {
            if drawn {
                InvalidateRect(self.hwnd.get(), null(), 0);
            }
            if moving {
                SetTimer(self.hwnd.get(), FRAME_TIMER, FRAME_MS, None);
            } else {
                KillTimer(self.hwnd.get(), FRAME_TIMER);
            }
        }
    }

    fn paint(&self) {
        let (w, h) = self.size.get();
        let pixels = self.pixels.borrow();
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(self.hwnd.get(), &mut ps);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, pixels.as_ptr() as _, &info, DIB_RGB_COLORS);
            EndPaint(self.hwnd.get(), &ps);
        }
    }

    fn pointer(&self, msg: u32, lparam: LPARAM) {
        let scale = self.scale();
        let position = LogicalPosition::new(
            (lparam & 0xFFFF) as i16 as f32 / scale,
            ((lparam >> 16) & 0xFFFF) as i16 as f32 / scale,
        );
        let button = PointerEventButton::Left;
        let event = match msg {
            WM_LBUTTONDOWN => {
                unsafe { SetCapture(self.hwnd.get()) };
                WindowEvent::PointerPressed { position, button }
            }
            WM_LBUTTONUP => {
                unsafe { ReleaseCapture() };
                WindowEvent::PointerReleased { position, button }
            }
            WM_MOUSELEAVE => {
                self.tracking_leave.set(false);
                WindowEvent::PointerExited
            }
            _ => {
                if !self.tracking_leave.replace(true) {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd.get(),
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut track) };
                }
                WindowEvent::PointerMoved { position }
            }
        };
        self.adapter.dispatch_event(event);
        self.refresh();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Bar;
    if raw.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    // Hold a reference, so closing the bar during a message cannot free it under us.
    Rc::increment_strong_count(raw);
    let bar = Rc::from_raw(raw);
    match msg {
        WM_PAINT => bar.paint(),
        WM_ERASEBKGND => return 1,
        WM_TIMER => bar.refresh(),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => bar.pointer(msg, lparam),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_DPICHANGED => {
            PostMessageW(hwnd, WM_APPLY_DPI, 0, 0);
        }
        WM_APPLY_DPI => bar.apply_dpi(),
        // Alt+F4 or the taskbar: let Relay close the bar, so its on/off setting stays right.
        WM_CLOSE => (bar.on_event)(bar.ctx, BAR_CLOSE, 0, 0),
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use relay_plugin_sdk::RelaySlice;

    #[test]
    fn opens_draws_reacts_to_clicks_and_closes() {
        unsafe extern "C" fn on_event(ctx: *mut c_void, event: u32, _: i32, _: i32) {
            (*(ctx as *const RefCell<Vec<u32>>)).borrow_mut().push(event);
        }
        let events = RefCell::new(Vec::<u32>::new());
        let text = RelaySlice::new;
        let mut state = BarState {
            width: 432.0,
            status_kind: 1,
            show_status: true,
            show_metrics: true,
            show_clicker: true,
            show_play: false,
            show_record: true,
            show_open: true,
            is_running: false,
            is_playing: false,
            is_recording: false,
            effects: false,
            window_rgb: 0x171717,
            btn_rgb: 0x282828,
            btn_hover_rgb: 0x323232,
            btn_press_rgb: 0x202020,
            accent_rgb: 0xFFFFFF,
            accent_hover_rgb: 0xF0F0F0,
            on_accent_rgb: 0x09090B,
            font_scale: 1.0,
            font_weight: 500,
            font_family: text("Segoe UI"),
            metrics: text("12 clicks"),
            hk_clicker: text("F6"),
            hk_play: text("F8"),
            hk_record: text("F7"),
            tr_stop: text("Stop"),
            tr_click: text("Click"),
            tr_play: text("Play"),
            tr_rec: text("Rec"),
            tr_open: text("Open"),
            tr_title: text("Relay"),
        };
        for _ in 0..2 {
            let bar = Bar::open(-4000, -4000, &events as *const _ as *mut c_void, on_event).unwrap();
            bar.update(&state);
            let colors: std::collections::HashSet<_> =
                bar.pixels.borrow().iter().map(|p| (p.r, p.g, p.b)).collect();
            assert!(colors.len() > 20, "bar should draw text and buttons, got {} colors", colors.len());
            if let Ok(path) = std::env::var("RELAY_BAR_DUMP") {
                let (w, h) = bar.size.get();
                let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                out.extend(bar.pixels.borrow().iter().flat_map(|p| [p.r, p.g, p.b]));
                std::fs::write(path, out).unwrap();
            }

            // A new theme repaints at once, and stock comes back exactly.
            let has = |r, g, b| bar.pixels.borrow().iter().any(|p| (p.r, p.g, p.b) == (r, g, b));
            state.window_rgb = 0x2A1020;
            bar.update(&state);
            assert!(has(0x2A, 0x10, 0x20) && !has(0x17, 0x17, 0x17));
            state.window_rgb = 0x171717;
            bar.update(&state);
            assert!(has(0x17, 0x17, 0x17) && !has(0x2A, 0x10, 0x20));

            // The close button is the right-most control.
            let scale = bar.scale();
            let at = (((432.0 - 20.0) * scale) as isize) | (((22.0 * scale) as isize) << 16);
            for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                unsafe { SendMessageW(bar.hwnd.get(), msg, 0, at) };
            }
            assert_eq!(events.take().last(), Some(&BAR_CLOSE));

            state.width = 300.0;
            bar.update(&state);
            assert_eq!(bar.size.get().0, (300.0 * scale).ceil() as u32);
            state.width = 432.0;
            let hwnd = bar.hwnd.get();
            bar.close();
            assert_eq!(Rc::strong_count(&bar), 1);
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        }
    }
}
