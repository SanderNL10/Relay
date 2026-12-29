//! Draws a frame: a painted scene, or a custom picture stretched to the window.

use crate::scenes::{scene_of, Canvases, Painted};
use relay_plugin_sdk::Backdrop;

/// Scene time wraps here, long before `f32` loses the precision the motion needs.
const TIME_WRAP_SEC: f32 = 3600.0;

#[derive(Default)]
pub struct LiveBgRenderer {
    /// Size of the pictures [`LiveBgRenderer::step`] returns.
    w: u32,
    h: u32,
    time: f32,
    painted: Option<Painted>,
    canvases: Canvases,
    frost: Frost,
    /// The RGBA picture handed out by `step`, and its RGB working copy.
    rgba: Vec<u8>,
    rgb: Vec<u8>,
    rgb_dirty: Vec<crate::scenes::Rect>,
    /// What `rgb` was made from.
    rgb_key: Option<(usize, u32)>,
    stepped: Option<Painted>,
    picture: Vec<u8>,
    picture_size: (u32, u32),
    scaler: Scaler,
    glass_scaler: Scaler,
}

/// Stretches a scene to the window. Doing it here in plain integer math lets Relay copy the
/// result to the screen, instead of filtering every pixel again on each repaint.
#[derive(Default)]
struct Scaler {
    /// Left source pixel and blend weight for every output column.
    columns: Vec<(u32, u32)>,
    key: (u32, u32),
    top: Vec<u8>,
    bottom: Vec<u8>,
}

impl Scaler {
    fn smooth(&mut self, src: &[u8], (sw, sh): (u32, u32), out: &mut [u8], (ow, oh): (u32, u32)) {
        if self.key != (sw, ow) {
            self.key = (sw, ow);
            self.columns = (0..ow).map(|x| source_pos(x, sw, ow)).collect();
            self.top = vec![0; ow as usize * 3];
            self.bottom = vec![0; ow as usize * 3];
        }
        let mut loaded = u32::MAX;
        for (y, line) in out.chunks_exact_mut(ow as usize * 3).enumerate() {
            let (row, f) = source_pos(y as u32, sh, oh);
            if row != loaded {
                if loaded != u32::MAX && row == loaded + 1 {
                    std::mem::swap(&mut self.top, &mut self.bottom);
                } else {
                    stretch_row(src, sw, row, &self.columns, &mut self.top);
                }
                stretch_row(src, sw, (row + 1).min(sh - 1), &self.columns, &mut self.bottom);
                loaded = row;
            }
            let (f, inv) = (f as u16, 256 - f as u16);
            for ((o, &a), &b) in line.iter_mut().zip(&self.top).zip(&self.bottom) {
                *o = ((a as u16 * inv + b as u16 * f) >> 8) as u8;
            }
        }
    }
}

/// Makes the frosted glass picture. A blur has no fine detail, so it is worked out on a small copy.
#[derive(Default)]
pub(crate) struct Frost {
    pixels: Vec<u8>,
    line: Vec<[u16; 3]>,
}

impl Frost {
    /// The glass picture at `size`, from an RGBA picture of `src` pixels.
    pub(crate) fn glass(&mut self, rgba: &[u8], src: (u32, u32), size: (u32, u32), tint: u32) -> Vec<u8> {
        let small = self.make(rgba, src, tint);
        let mut out = vec![0; size.0 as usize * size.1 as usize * 3];
        Scaler::default().smooth(&self.pixels, small, &mut out, size);
        out
    }

    fn make(&mut self, src: &[u8], (sw, sh): (u32, u32), tint: u32) -> (u32, u32) {
        let step = (sw / 110).min(sh).max(1);
        let (w, h) = ((sw / step).max(1), (sh / step).max(1));
        self.pixels.clear();
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 3];
                for row in 0..step {
                    let start = (((y * step + row) * sw + x * step) * 4) as usize;
                    for px in src[start..start + step as usize * 4].chunks_exact(4) {
                        for (s, c) in sum.iter_mut().zip(px) {
                            *s += *c as u32;
                        }
                    }
                }
                let n = step * step;
                self.pixels.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
            }
        }
        // Twice a box blur in each direction looks like a soft lens blur.
        let radius = (w as i32 / 26).max(1);
        for _ in 0..2 {
            for y in 0..h {
                self.blur_line((y * w) as usize, 1, w as i32, radius);
            }
            for x in 0..w {
                self.blur_line(x as usize, w as usize, h as i32, radius);
            }
        }
        let alpha = tint >> 24;
        let color = [tint >> 16 & 255, tint >> 8 & 255, tint & 255];
        for px in self.pixels.chunks_exact_mut(4) {
            for (c, t) in px.iter_mut().zip(color) {
                *c = ((*c as u32 * (255 - alpha) + t * alpha) / 255) as u8;
            }
        }
        (w, h)
    }

    fn blur_line(&mut self, start: usize, stride: usize, len: i32, radius: i32) {
        self.line.clear();
        self.line.extend((0..len as usize).map(|i| {
            let p = &self.pixels[(start + i * stride) * 4..];
            [p[0] as u16, p[1] as u16, p[2] as u16]
        }));
        let at = |i: i32| self.line[i.clamp(0, len - 1) as usize];
        let mut sum = [0i32; 3];
        for i in -radius..=radius {
            for (s, c) in sum.iter_mut().zip(at(i)) {
                *s += c as i32;
            }
        }
        for i in 0..len {
            let p = &mut self.pixels[(start + i as usize * stride) * 4..];
            for c in 0..3 {
                p[c] = (sum[c] / (radius * 2 + 1)) as u8;
                sum[c] += at(i + radius + 1)[c] as i32 - at(i - radius)[c] as i32;
            }
        }
    }
}

/// The source pixel under output pixel `i`, and the 0..=255 weight of the pixel after it.
fn source_pos(i: u32, src: u32, out: u32) -> (u32, u32) {
    let pos = ((2 * i as u64 + 1) * src as u64 * 128 / out as u64).saturating_sub(128) as u32;
    let first = (pos >> 8).min(src - 1);
    (first, if first + 1 < src { pos & 255 } else { 0 })
}

fn stretch_row(src: &[u8], sw: u32, row: u32, columns: &[(u32, u32)], out: &mut [u8]) {
    let line = &src[(row * sw * 4) as usize..][..sw as usize * 4];
    for (o, &(x, f)) in out.chunks_exact_mut(3).zip(columns) {
        let a = &line[x as usize * 4..];
        let b = if f == 0 { a } else { &a[4..] };
        for c in 0..3 {
            o[c] = ((a[c] as u32 * (256 - f) + b[c] as u32 * f) >> 8) as u8;
        }
    }
}

impl LiveBgRenderer {
    pub fn with_size(w: u32, h: u32) -> Self {
        Self { w: w.max(16), h: h.max(16), ..Default::default() }
    }

    fn advance(&mut self, dt_sec: f32) {
        let dt = if dt_sec.is_finite() { dt_sec.clamp(0.0, 0.25) } else { 0.042 };
        self.time = (self.time + dt) % TIME_WRAP_SEC;
    }

    /// Advances the scene and returns it as RGBA, `w * h * 4` bytes. Empty for an unknown effect.
    pub fn step(&mut self, effect: u8, dt_sec: f32, dim_pct: u32) -> &[u8] {
        self.advance(dt_sec);
        let (w, h, dim) = (self.w, self.h, dim_pct.min(80));
        let len = w as usize * h as usize * 4;
        let Some(scene) = scene_of(effect) else {
            self.rgba.clear();
            self.rgba.resize(len, 255);
            return &self.rgba;
        };
        if self.stepped.as_ref().is_none_or(|p| !p.matches(scene, w, h, dim, 0)) {
            self.stepped = Painted::new(scene, w, h, dim, 0, &mut self.frost);
        }
        let Some(painted) = &self.stepped else { return &[] };
        if self.rgb_key != Some((scene, dim)) || self.rgb.len() != painted.still.len() {
            self.rgb.clone_from(&painted.still);
            self.rgb_dirty.clear();
            self.rgb_key = Some((scene, dim));
        }
        painted.draw(&mut self.rgb, self.time, &mut self.rgb_dirty);
        self.rgba.resize(len, 255);
        for (to, from) in self.rgba.chunks_exact_mut(4).zip(self.rgb.chunks_exact(3)) {
            to[..3].copy_from_slice(from);
        }
        &self.rgba
    }

    /// Advances the scene and draws it into the caller's buffers.
    ///
    /// # Safety
    /// `sharp` and `glass` must each point to `width * height * 3` writable bytes.
    pub unsafe fn draw(&mut self, effect: u8, dt_sec: f32, dim_pct: u32, out: &Backdrop) -> bool {
        self.advance(dt_sec);
        let (w, h, dim) = (out.width, out.height, dim_pct.min(80));
        let Some(scene) = scene_of(effect) else { return false };
        if w == 0 || h == 0 || out.sharp.is_null() || out.glass.is_null() {
            return false;
        }
        if self.painted.as_ref().is_none_or(|p| !p.matches(scene, w, h, dim, out.tint)) {
            // The old picture goes first, so two are never held at once.
            self.painted = None;
            self.canvases.forget();
            self.painted = Painted::new(scene, w, h, dim, out.tint, &mut self.frost);
        }
        let Some(painted) = &self.painted else { return false };
        self.canvases.draw(painted, self.time, out);
        true
    }

    /// Takes a custom picture and writes it to `out`, once sharp and once as frosted glass.
    ///
    /// # Safety
    /// Same as [`LiveBgRenderer::draw`].
    pub unsafe fn draw_picture(&mut self, rgba: &[u8], w: u32, h: u32, dim_pct: u32, out: &Backdrop) -> bool {
        if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
            return false;
        }
        let size = (out.width, out.height);
        if size.0 == 0 || size.1 == 0 || out.sharp.is_null() || out.glass.is_null() {
            return false;
        }
        self.painted = None;
        self.canvases.forget();
        self.picture_size = (w, h);
        self.picture.clear();
        self.picture.extend_from_slice(rgba);
        let keep = 100 - dim_pct.min(80);
        for px in self.picture.chunks_exact_mut(4) {
            let a = px[3] as u32;
            for (c, back) in px.iter_mut().zip([0x14u32, 0x14, 0x16]) {
                *c = ((*c as u32 * a + back * (255 - a)) / 255 * keep / 100) as u8;
            }
            px[3] = 255;
        }
        let len = size.0 as usize * size.1 as usize * 3;
        let sharp = std::slice::from_raw_parts_mut(out.sharp, len);
        self.scaler.smooth(&self.picture, self.picture_size, sharp, size);
        let small = self.frost.make(&self.picture, self.picture_size, out.tint);
        let glass = std::slice::from_raw_parts_mut(out.glass, len);
        self.glass_scaler.smooth(&self.frost.pixels, small, glass, size);
        true
    }
}
