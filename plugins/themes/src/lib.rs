//! Themes & Backgrounds: animated scenes and custom image, GIF and video backgrounds.

mod media;
mod pixel;
mod render;
mod scenic;
mod weather;

use media::MediaBgLoader;
use relay_plugin_sdk::{relay_plugin, Backdrop, MediaOptions, RelaySlice, TextSink, ThemesService};
use render::LiveBgRenderer;
use std::ffi::c_void;
use std::path::PathBuf;

unsafe extern "C" fn renderer_new(w: u32, h: u32) -> *mut c_void {
    Box::into_raw(Box::new(LiveBgRenderer::with_size(w, h))) as *mut c_void
}

unsafe extern "C" fn renderer_free(renderer: *mut c_void) {
    if !renderer.is_null() {
        drop(Box::from_raw(renderer as *mut LiveBgRenderer));
    }
}

unsafe extern "C" fn renderer_step(renderer: *mut c_void, effect: u8, dt_sec: f32, dim_pct: u32) -> RelaySlice {
    let frame = (*(renderer as *mut LiveBgRenderer)).step_dimmed(effect, dt_sec, dim_pct);
    RelaySlice { ptr: frame.as_ptr(), len: frame.len() }
}

unsafe extern "C" fn renderer_draw(renderer: *mut c_void, effect: u8, dt_sec: f32, dim_pct: u32, out: *const Backdrop) -> bool {
    let renderer = &mut *(renderer as *mut LiveBgRenderer);
    renderer.step_dimmed(effect, dt_sec, dim_pct);
    renderer.show(effect, &*out)
}

unsafe extern "C" fn renderer_draw_picture(
    renderer: *mut c_void,
    rgba: RelaySlice,
    w: u32,
    h: u32,
    dim_pct: u32,
    out: *const Backdrop,
) -> bool {
    let renderer = &mut *(renderer as *mut LiveBgRenderer);
    renderer.set_picture(rgba.as_bytes(), w, h, dim_pct) && renderer.show(0, &*out)
}

unsafe extern "C" fn load_media(
    path: RelaySlice,
    o: MediaOptions,
    ctx: *mut c_void,
    frame: unsafe extern "C" fn(*mut c_void, RelaySlice, u32, u32, u32),
    err: TextSink,
) -> bool {
    let path = PathBuf::from(path.to_text());
    let load = if o.is_video { MediaBgLoader::load_video_frames } else { MediaBgLoader::load_image_or_gif };
    match load(&path, o.max_w, o.max_h, o.fit_mode, o.zoom, o.pan_x, o.pan_y, o.dim_pct) {
        Ok(frames) => {
            for (rgba, w, h, delay_ms) in &frames {
                frame(ctx, RelaySlice { ptr: rgba.as_ptr(), len: rgba.len() }, *w, *h, *delay_ms);
            }
            true
        }
        Err(message) => {
            err(ctx, RelaySlice::new(&message));
            false
        }
    }
}

relay_plugin! {
    id: "themes",
    name: "Themes & Backgrounds",
    description: "Presets, live weather/pixel scenes, and custom media.",
    service: ThemesService = ThemesService { renderer_new, renderer_free, renderer_step, renderer_draw, renderer_draw_picture, load_media },
}
