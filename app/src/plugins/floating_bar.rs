//! Relay's side of the Floating Mini Bar. The window itself lives in the `floating_bar` plugin.

use crate::plugins::abi::{BarState, FloatingBarService, RelaySlice};
use crate::plugins::host::Handle;
use crate::data::types::HudConfig;
use std::cell::RefCell;
use std::ffi::c_void;

/// Everything the bar shows.
#[derive(Clone, Default, PartialEq)]
pub struct HudState {
    pub layout: HudConfig,
    pub effects: bool,
    pub palette: crate::plugins::themes::Palette,
    /// 0 = idle, 1 = running, 2 = recording, 3 = countdown
    pub status_kind: i32,
    pub is_running: bool,
    pub is_playing: bool,
    pub is_recording: bool,
    pub metrics: String,
    pub hk_clicker: String,
    pub hk_play: String,
    pub hk_record: String,
    pub text: HudText,
}

/// Translated labels and the font they need.
#[derive(Clone, Default, PartialEq)]
pub struct HudText {
    pub font_family: String,
    pub font_scale: f32,
    pub font_weight: i32,
    pub stop: String,
    pub click: String,
    pub play: String,
    pub rec: String,
    pub open: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudEvent {
    pub kind: u32,
    pub x: i32,
    pub y: i32,
}

type OnEvent = Box<dyn Fn(HudEvent)>;

pub struct FloatingBar {
    // Dropped first: that closes the window, which still uses `_on_event`.
    window: Handle<FloatingBarService>,
    _on_event: Box<OnEvent>,
    state: RefCell<HudState>,
}

impl FloatingBar {
    pub fn open(x: i32, y: i32, on_event: impl Fn(HudEvent) + 'static) -> Option<Self> {
        unsafe extern "C" fn event(ctx: *mut c_void, kind: u32, x: i32, y: i32) {
            (*(ctx as *const OnEvent))(HudEvent { kind, x, y });
        }
        // Boxed twice so the plugin gets a thin pointer that stays put.
        let on_event: Box<OnEvent> = Box::new(Box::new(on_event));
        let ctx = &*on_event as *const OnEvent as *mut c_void;
        let window = Handle::new(
            |s: &FloatingBarService| unsafe { (s.open)(x, y, ctx, event) },
            |s, p| unsafe { (s.close)(p) },
        )?;
        Some(Self { window, _on_event: on_event, state: RefCell::default() })
    }

    /// Changes what the bar shows; redraws only when something is different.
    pub fn edit(&self, change: impl FnOnce(&mut HudState)) {
        let mut state = self.state.borrow().clone();
        change(&mut state);
        if state == *self.state.borrow() {
            return;
        }
        let text = |s: &str| RelaySlice { ptr: s.as_ptr(), len: s.len() };
        let raw = BarState {
            width: state.layout.bar_width(),
            status_kind: state.status_kind,
            show_status: state.layout.show_status,
            show_metrics: state.layout.show_clicks || state.layout.show_cps,
            show_clicker: state.layout.show_clicker_btn,
            show_play: state.layout.show_play_btn,
            show_record: state.layout.show_rec_btn,
            show_open: state.layout.show_open_btn,
            is_running: state.is_running,
            is_playing: state.is_playing,
            is_recording: state.is_recording,
            effects: state.effects,
            window_rgb: state.palette.window,
            btn_rgb: state.palette.btn,
            btn_hover_rgb: state.palette.btn_hover,
            btn_press_rgb: state.palette.btn_press,
            accent_rgb: state.palette.accent,
            accent_hover_rgb: state.palette.accent_hover,
            on_accent_rgb: state.palette.on_accent,
            font_scale: state.text.font_scale,
            font_weight: state.text.font_weight,
            font_family: text(&state.text.font_family),
            metrics: text(&state.metrics),
            hk_clicker: text(&state.hk_clicker),
            hk_play: text(&state.hk_play),
            hk_record: text(&state.hk_record),
            tr_stop: text(&state.text.stop),
            tr_click: text(&state.text.click),
            tr_play: text(&state.text.play),
            tr_rec: text(&state.text.rec),
            tr_open: text(&state.text.open),
            tr_title: text(&state.text.title),
        };
        self.window.call(|s, p| unsafe { (s.update)(p, &raw) });
        *self.state.borrow_mut() = state;
    }

    pub fn show(&self) {
        self.window.call(|s, p| unsafe { (s.set_visible)(p, true) });
    }

    pub fn hide(&self) {
        self.window.call(|s, p| unsafe { (s.set_visible)(p, false) });
    }

    pub fn is_visible(&self) -> bool {
        self.window.call(|s, p| unsafe { (s.is_visible)(p) }).unwrap_or(false)
    }
}
