//! Floating Mini Bar: a small always-on-top control window.
//!
//! Slint draws the bar in software into a plain Win32 window owned by this DLL. The window lives
//! on Relay's UI thread, so Relay's own message loop delivers its events.

mod window;

use relay_plugin_sdk::{relay_plugin, BarEventFn, BarState, FloatingBarService};
use std::ffi::c_void;
use std::rc::Rc;
use window::Bar;

slint::include_modules!();

unsafe fn bar<'a>(handle: *mut c_void) -> &'a Rc<Bar> {
    &*(handle as *const Rc<Bar>)
}

unsafe extern "C" fn open(x: i32, y: i32, ctx: *mut c_void, on_event: BarEventFn) -> *mut c_void {
    match Bar::open(x, y, ctx, on_event) {
        Some(bar) => Box::into_raw(Box::new(bar)) as *mut c_void,
        None => std::ptr::null_mut(),
    }
}

unsafe extern "C" fn update(handle: *mut c_void, state: *const BarState) {
    bar(handle).update(&*state);
}

unsafe extern "C" fn set_visible(handle: *mut c_void, visible: bool) {
    bar(handle).set_visible(visible);
}

unsafe extern "C" fn is_visible(handle: *mut c_void) -> bool {
    bar(handle).is_visible()
}

unsafe extern "C" fn close(handle: *mut c_void) {
    Box::from_raw(handle as *mut Rc<Bar>).close();
}

relay_plugin! {
    id: "floating_bar",
    name: "Floating Mini Bar",
    description: "Compact always-on-top controls overlay.",
    service: FloatingBarService = FloatingBarService { open, update, set_visible, is_visible, close },
}
