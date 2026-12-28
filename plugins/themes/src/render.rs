//! Procedural scene renderer plus the raster and noise helpers the scenes share.

use relay_plugin_sdk::Backdrop;
use crate::{pixel, scenic, weather};

pub(crate) const PIXEL_W: u32 = 160;
pub(crate) const PIXEL_H: u32 = 135;

/// Darkens an RGBA buffer in place by `dim_pct` (0..=80) using integer math.
fn apply_dim_inplace(rgba: &mut [u8], dim_pct: u32) {
    let dim = dim_pct.min(80);
    if dim == 0 {
        return;
    }
    let keep = 100 - dim;
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = ((i as u32 * keep + 50) / 100) as u8;
    }
    for px in rgba.chunks_exact_mut(4) {
        px[0] = lut[px[0] as usize];
        px[1] = lut[px[1] as usize];
        px[2] = lut[px[2] as usize];
    }
}

/// Procedural backdrop renderer with cached static base layer, IGN dithering,
/// and crisp integer-grid pixel-art support (reused buffers for low CPU/RAM).
pub struct LiveBgRenderer {
    base: Vec<u8>,
    base_effect: u8,
    buf: Vec<u8>,
    px_buf: Vec<u8>,
    w: u32,
    h: u32,
    time: f32,
    flash: f32,
    next_flash: f32,
    bolt_x: f32,
    bolt_segments: Vec<(f32, f32, f32, f32, f32)>,
    scaler: Scaler,
    glass_scaler: Scaler,
    frost: Frost,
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
struct Frost {
    pixels: Vec<u8>,
    line: Vec<[u16; 3]>,
}

impl Frost {
    fn make(&mut self, src: &[u8], (sw, sh): (u32, u32), tint: u32) -> (u32, u32) {
        let step = (sw / 110).max(1);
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

/// Keeps pixel art crisp.
fn scale_pixels(src: &[u8], (sw, sh): (u32, u32), out: &mut [u8], (ow, oh): (u32, u32)) {
    let line_len = ow as usize * 3;
    let mut loaded = u32::MAX;
    for y in 0..oh {
        let row = y * sh / oh;
        let start = y as usize * line_len;
        if row == loaded {
            out.copy_within(start - line_len..start, start);
            continue;
        }
        loaded = row;
        for x in 0..ow {
            let s = ((row * sw + x * sw / ow) * 4) as usize;
            out[start + x as usize * 3..][..3].copy_from_slice(&src[s..s + 3]);
        }
    }
}

impl LiveBgRenderer {
    pub fn with_size(w: u32, h: u32) -> Self {
        let tw = w.max(16);
        let th = h.max(16);
        Self {
            base: Vec::new(),
            base_effect: u8::MAX,
            buf: Vec::new(),
            px_buf: Vec::new(),
            w: tw,
            h: th,
            time: 0.0,
            flash: 0.0,
            next_flash: 2.2,
            bolt_x: (tw / 2) as f32,
            bolt_segments: Vec::new(),
            scaler: Scaler::default(),
            glass_scaler: Scaler::default(),
            frost: Frost::default(),
        }
    }

    fn ensure_base(&mut self, effect: u8) {
        let needed = (self.w as usize) * (self.h as usize) * 4;
        if self.base_effect == effect && self.base.len() == needed {
            return;
        }
        self.base.resize(needed, 0);
        self.base_effect = effect;
        match effect {
            1..=5 => scenic::bake_base(effect, &mut self.base, self.w, self.h),
            6..=12 | 19..=21 => weather::bake_base(effect, &mut self.base, self.w, self.h),
            _ => {
                for px in self.base.chunks_exact_mut(4) {
                    px[0] = 0x17;
                    px[1] = 0x17;
                    px[2] = 0x17;
                    px[3] = 0xFF;
                }
            }
        }
    }

    /// Advances the procedural effect (`0..=21`) and bakes dim darkening into the low-res buffer
    /// so Slint skips a full-window software alpha-blend scrim every frame.
    pub fn step_dimmed(&mut self, effect: u8, dt_sec: f32, dim_pct: u32) -> &[u8] {
        let _ = self.step(effect, dt_sec);
        apply_dim_inplace(&mut self.buf, dim_pct);
        &self.buf
    }

    /// Takes a picture as the current frame, so custom backgrounds are shown the same way as scenes.
    pub fn set_picture(&mut self, rgba: &[u8], w: u32, h: u32, dim_pct: u32) -> bool {
        if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
            return false;
        }
        (self.w, self.h) = (w, h);
        self.buf.clear();
        self.buf.extend_from_slice(rgba);
        let keep = 100 - dim_pct.min(80);
        for px in self.buf.chunks_exact_mut(4) {
            let a = px[3] as u32;
            for (c, back) in px.iter_mut().zip([0x14u32, 0x14, 0x16]) {
                *c = ((*c as u32 * a + back * (255 - a)) / 255 * keep / 100) as u8;
            }
            px[3] = 255;
        }
        true
    }

    /// Writes the current frame to `out`: once sharp, once as frosted glass.
    ///
    /// # Safety
    /// `sharp` and `glass` must each point to `width * height * 3` writable bytes.
    pub unsafe fn show(&mut self, effect: u8, out: &Backdrop) -> bool {
        let (src, size) = ((self.w, self.h), (out.width, out.height));
        if size.0 == 0 || size.1 == 0 || out.sharp.is_null() || out.glass.is_null() {
            return false;
        }
        let len = size.0 as usize * size.1 as usize * 3;
        let sharp = std::slice::from_raw_parts_mut(out.sharp, len);
        if (13..=18).contains(&effect) {
            scale_pixels(&self.buf, src, sharp, size);
        } else {
            self.scaler.smooth(&self.buf, src, sharp, size);
        }
        let small = self.frost.make(&self.buf, src, out.tint);
        let glass = std::slice::from_raw_parts_mut(out.glass, len);
        self.glass_scaler.smooth(&self.frost.pixels, small, glass, size);
        true
    }

    /// Advances the procedural effect (`0..=21`) and returns a borrowed RGBA slice of `w * h * 4`.
    pub fn step(&mut self, effect: u8, dt_sec: f32) -> &[u8] {
        let needed = (self.w as usize) * (self.h as usize) * 4;
        if self.buf.len() != needed {
            self.buf.resize(needed, 0);
        }
        let dt = if dt_sec.is_finite() {
            dt_sec.clamp(0.0, 0.25)
        } else {
            0.055
        };
        self.time = (self.time + dt) % 10_000.0;

        // Pixel-art themes render directly on an integer grid (native or nearest-upscaled).
        if (13..=18).contains(&effect) {
            if self.w <= PIXEL_W && self.h <= PIXEL_H {
                pixel::render_pixel_frame(effect, &mut self.buf, self.w, self.h, self.time);
            } else {
                let px_needed = (PIXEL_W as usize) * (PIXEL_H as usize) * 4;
                if self.px_buf.len() != px_needed {
                    self.px_buf.resize(px_needed, 0);
                }
                pixel::render_pixel_frame(
                    effect,
                    &mut self.px_buf,
                    PIXEL_W,
                    PIXEL_H,
                    self.time,
                );
                pixel::upscale_nearest(
                    &self.px_buf,
                    PIXEL_W,
                    PIXEL_H,
                    &mut self.buf,
                    self.w,
                    self.h,
                );
            }
            return &self.buf;
        }

        self.ensure_base(effect);
        self.buf.copy_from_slice(&self.base);
        match effect {
            1 => {
                scenic::overlay_city_lights(&mut self.buf, self.w, self.h, self.time);
                scenic::overlay_rain(&mut self.buf, self.w, self.h, self.time, 0.0);
            }
            2 => scenic::overlay_snow_scene(&mut self.buf, self.w, self.h, self.time),
            3 => {
                scenic::overlay_storm_light(&mut self.buf, self.w, self.h, self.time);
                self.next_flash -= dt;
                if self.next_flash <= 0.0 {
                    self.flash = 1.0;
                    let h = hash_u32((self.time * 100.0) as u32 ^ 0x9E37_79B9);
                    self.next_flash = 2.0 + ((h & 0xFF) as f32 / 255.0) * 3.8;
                    self.bolt_x = self.w as f32 * 0.18
                        + (((h >> 8) & 0xFF) as f32 / 255.0) * self.w as f32 * 0.64;
                    self.bolt_segments.clear();
                    build_forked_bolt(
                        self.bolt_x,
                        self.h as f32 * 0.12,
                        self.bolt_x
                            + (((h >> 16) & 0xFF) as f32 / 255.0 - 0.5) * self.w as f32 * 0.14,
                        self.h as f32 * 0.72,
                        self.w as f32 * 0.075,
                        1.0,
                        4,
                        h,
                        &mut self.bolt_segments,
                    );
                } else {
                    self.flash = (self.flash - dt * 3.4).max(0.0);
                }
                if self.flash > 0.04 {
                    scenic::overlay_cloud_flash(
                        &mut self.buf,
                        self.w,
                        self.h,
                        self.bolt_x,
                        self.flash,
                    );
                }
                scenic::overlay_rain(
                    &mut self.buf,
                    self.w,
                    self.h,
                    self.time,
                    self.flash * 0.65,
                );
                if self.flash > 0.25 {
                    scenic::overlay_forked_bolt(
                        &mut self.buf,
                        self.w,
                        self.h,
                        &self.bolt_segments,
                        self.flash,
                    );
                }
            }
            4 => scenic::overlay_sunset(&mut self.buf, self.w, self.h, self.time),
            5 => scenic::overlay_aurora_curtains(&mut self.buf, self.w, self.h, self.time),
            6..=12 | 19..=21 => {
                weather::overlay(effect, &mut self.buf, self.w, self.h, self.time)
            }
            _ => {}
        }
        &self.buf
    }
}

// ---------------------------------------------------------------------------
// Shared procedural raster & noise helpers (`pub(crate)` for scene submodules)
// ---------------------------------------------------------------------------

#[inline]
pub(crate) fn put_dithered(base: &mut [u8], w: u32, x: u32, y: u32, r: f32, g: f32, b: f32) {
    let d = (ign(x, y) - 0.5) * 1.1;
    let idx = ((y * w + x) * 4) as usize;
    base[idx] = (r + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 1] = (g + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 2] = (b + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 3] = 255;
}

#[inline]
pub(crate) fn blend_px(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.002 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    buf[idx] = (buf[idx] as f32 * inv + r * a).clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * inv + g * a).clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * inv + b * a).clamp(0.0, 255.0) as u8;
    buf[idx + 3] = 255;
}

/// Adds light that is a color per column times a strength per row. Covers the whole picture
/// smoothly for less work than a formula per pixel.
pub(crate) fn add_light(buf: &mut [u8], w: u32, columns: &[[f32; 3]], rows: impl Iterator<Item = f32>) {
    let columns: Vec<[u16; 4]> = columns
        .iter()
        .map(|c| [c[0].clamp(0.0, 255.0) as u16, c[1].clamp(0.0, 255.0) as u16, c[2].clamp(0.0, 255.0) as u16, 0])
        .collect();
    for (line, k) in buf.chunks_exact_mut(w as usize * 4).zip(rows) {
        let k = (k.clamp(0.0, 1.0) * 256.0) as u16;
        if k == 0 {
            continue;
        }
        for (px, c) in line.chunks_exact_mut(4).zip(&columns) {
            for i in 0..4 {
                px[i] = px[i].saturating_add((c[i] * k >> 8) as u8);
            }
        }
    }
}

/// Soft-edged dot.
pub(crate) fn blend_disc(buf: &mut [u8], w: u32, h: u32, (cx, cy): (f32, f32), radius: f32, c: (f32, f32, f32), alpha: f32) {
    let r = radius.ceil() as i32 + 1;
    for y in cy as i32 - r..=cy as i32 + r {
        for x in cx as i32 - r..=cx as i32 + r {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            blend_px(buf, w, h, x, y, c.0, c.1, c.2, alpha * (radius + 0.5 - d).clamp(0.0, 1.0));
        }
    }
}

/// Size of one scene unit; floored so focal objects still read in thumbnails.
pub(crate) fn unit(h: u32) -> f32 {
    (h as f32 / 370.0).max(0.3)
}

/// Round light or haze that fades to nothing at `radius`; `add` picks light over paint.
pub(crate) fn soft_disc(buf: &mut [u8], w: u32, h: u32, (cx, cy): (f32, f32), radius: f32, c: (f32, f32, f32), strength: f32, add: bool) {
    let r = radius.ceil() as i32;
    let inv = 1.0 / (radius * radius).max(0.01);
    for y in cy as i32 - r..=cy as i32 + r {
        for x in cx as i32 - r..=cx as i32 + r {
            let k = 1.0 - ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)) * inv;
            if k <= 0.0 {
                continue;
            }
            if add {
                add_px(buf, w, h, x, y, c.0, c.1, c.2, k * k * strength);
            } else {
                blend_px(buf, w, h, x, y, c.0, c.1, c.2, k * strength);
            }
        }
    }
}

/// Filled polygon with smooth edges.
pub(crate) fn fill_poly(buf: &mut [u8], w: u32, h: u32, pts: &[(f32, f32)], c: (f32, f32, f32), alpha: f32) {
    let top = pts.iter().fold(f32::MAX, |a, p| a.min(p.1)).floor().max(0.0) as i32;
    let bottom = pts.iter().fold(f32::MIN, |a, p| a.max(p.1)).ceil().min(h as f32) as i32;
    let mut xs = Vec::new();
    for y in top..bottom {
        for sample in [0.25, 0.75] {
            let sy = y as f32 + sample;
            xs.clear();
            for (i, a) in pts.iter().enumerate() {
                let b = pts[(i + 1) % pts.len()];
                if (a.1 <= sy) != (b.1 <= sy) {
                    xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f32::total_cmp);
            for span in xs.chunks_exact(2) {
                for x in span[0].floor() as i32..span[1].ceil() as i32 {
                    let cover = (span[1].min(x as f32 + 1.0) - span[0].max(x as f32)).clamp(0.0, 1.0);
                    // Two half-strength passes add up to `alpha` on fully covered pixels.
                    let a = if sample < 0.5 { cover * alpha * 0.5 } else { cover * alpha * 0.5 / (1.0 - cover * alpha * 0.5).max(0.01) };
                    blend_px(buf, w, h, x, y, c.0, c.1, c.2, a);
                }
            }
        }
    }
}

pub(crate) fn ellipse((cx, cy): (f32, f32), rx: f32, ry: f32) -> [(f32, f32); 28] {
    std::array::from_fn(|i| {
        let a = i as f32 / 28.0 * std::f32::consts::TAU;
        (cx + a.cos() * rx, cy + a.sin() * ry)
    })
}

/// A few slow fireflies wandering around `center`, each blinking on its own clock.
pub(crate) fn fireflies(buf: &mut [u8], w: u32, h: u32, time: f32, count: u32, (cx, cy): (f32, f32), (rx, ry): (f32, f32)) {
    let s = unit(h);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ 0xF1F1);
        let (a, b) = ((hh & 0xFF) as f32 / 127.5 - 1.0, ((hh >> 8) & 0xFF) as f32 / 127.5 - 1.0);
        let p = ((hh >> 16) & 0xFF) as f32 * 0.0246;
        let x = (cx + a * rx) * w as f32 + ((time * 0.31 + p).sin() * 14.0 + (time * 0.83 + p * 2.0).sin() * 4.0) * s;
        let y = (cy + b * ry) * h as f32 + ((time * 0.43 + p * 3.0).sin() * 8.0 + (time * 1.1 + p).sin() * 3.0) * s;
        let blink = ((time * (0.7 + (i % 3) as f32 * 0.23) + p * 5.0).sin() * 0.5 + 0.5).powi(3);
        soft_disc(buf, w, h, (x, y), 5.0 * s, (200.0, 255.0, 120.0), 0.45 * blink, true);
        add_px(buf, w, h, x as i32, y as i32, 230.0, 255.0, 160.0, 0.85 * blink);
    }
}

/// Turns everything below `y_frac` into still water that mirrors the scene above it.
pub(crate) fn bake_water(base: &mut [u8], w: u32, h: u32, y_frac: f32, tint: (f32, f32, f32), strength: f32) {
    let top = ((h as f32 * y_frac) as u32).clamp(1, h - 1);
    let depth = (h - top) as f32;
    let row_len = w as usize * 4;
    let (above, water) = base.split_at_mut(top as usize * row_len);
    for (d, line) in water.chunks_exact_mut(row_len).enumerate() {
        let df = d as f32 / depth;
        // Water is seen at an angle, so the reflection is a little taller than the water.
        let sy = (top as f32 - 1.0 - d as f32 * 1.35).max(0.0) as usize;
        let shift = ((d as f32 * 1.1).sin() + (d as f32 * 0.37).sin()) * (0.4 + df * 2.2);
        let keep = strength * (1.0 - df * 0.55);
        for x in 0..w as usize {
            let sx = (x as f32 + shift).clamp(0.0, w as f32 - 1.0) as usize;
            let s = (sy * w as usize + sx) * 4;
            for (c, t) in [tint.0, tint.1, tint.2].into_iter().enumerate() {
                line[x * 4 + c] = (above[s + c] as f32 * keep + t * (1.0 - keep).max(0.0)) as u8;
            }
        }
    }
    // An uneven soft bank, so the shore never reads as a ruled line.
    let unit = h as f32 / 370.0;
    for x in 0..w {
        let n = fbm1(x as f32 / w as f32 * 11.0, 0x5B0E, 4);
        let edge = top as f32 + (n - 0.4) * 16.0 * unit;
        for y in top.saturating_sub((5.0 * unit) as u32)..h.min(top + (16.0 * unit) as u32 + 1) {
            let d = (y as f32 - edge) / (7.0 * unit).max(1.0);
            let a = if d < 0.0 { 1.0 + d * 2.0 } else { 1.0 - d * 0.6 };
            blend_px(base, w, h, x as i32, y as i32, tint.0 * 0.6, tint.1 * 0.6, tint.2 * 0.6, a.clamp(0.0, 1.0) * (0.12 + n * 0.55));
        }
    }
}

#[inline]
pub(crate) fn add_px(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    strength: f32,
) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || strength <= 0.002 {
        return;
    }
    let s = strength.clamp(0.0, 1.5);
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    buf[idx] = (buf[idx] as f32 + r * s).clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 + g * s).clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 + b * s).clamp(0.0, 255.0) as u8;
}

pub(crate) fn bake_stars_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    seed: u32,
    max_y_frac: f32,
    density_div: u32,
    brightness: f32,
) {
    let count = ((w * h) / density_div).clamp(32, 260);
    let max_y = (h as f32 * max_y_frac) as i32;
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x85EB_CA6B) ^ seed);
        let x = (hh & 0xFFFF) as f32 / 65535.0 * (w as f32 - 2.0) + 1.0;
        let y = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * (max_y.max(4) as f32);
        let fade = (1.0 - y / (max_y.max(1) as f32)).clamp(0.0, 1.0);
        let tw = (((hh >> 24) & 0xFF) as f32 / 255.0) * 0.65 + 0.35;
        let a = tw * fade * brightness;
        let warm = (hh & 3) == 0;
        let (sr, sg, sb) = if warm {
            (255.0, 232.0, 200.0)
        } else {
            (215.0, 232.0, 255.0)
        };
        let xi = x as i32;
        let yi = y as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let px = xi + dx;
                let py = yi + dy;
                if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                    let dist2 = (px as f32 - x).powi(2) + (py as f32 - y).powi(2);
                    let fall = (-dist2 * 2.2).exp() * a;
                    if fall > 0.01 {
                        let idx = ((py as u32 * w + px as u32) * 4) as usize;
                        base[idx] = (base[idx] as f32 + sr * fall).clamp(0.0, 255.0) as u8;
                        base[idx + 1] =
                            (base[idx + 1] as f32 + sg * fall).clamp(0.0, 255.0) as u8;
                        base[idx + 2] =
                            (base[idx + 2] as f32 + sb * fall).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_ridge_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    y_frac: f32,
    amp: f32,
    seed: u32,
    freq: f32,
    col: (f32, f32, f32),
    mist: f32,
) {
    let w_f = w.max(1) as f32;
    let h_f = h.max(1) as f32;
    for x in 0..w {
        let xf = x as f32 / w_f;
        let n = fbm1(xf * freq, seed, 4) * 0.65 + (xf * freq * 0.45 + seed as f32).sin().abs() * 0.35;
        let ridge_y = (y_frac - n * amp) * h_f;
        let start_y = ridge_y.floor().max(0.0) as u32;
        for y in start_y..h {
            let fy = y as f32;
            let edge_cov = (fy - ridge_y + 0.5).clamp(0.0, 1.0);
            let depth_t = ((fy - ridge_y) / (h_f * 0.22)).clamp(0.0, 1.0);
            let a = edge_cov * (1.0 - mist * (1.0 - depth_t));
            let idx = ((y * w + x) * 4) as usize;
            let inv = 1.0 - a;
            base[idx] = (base[idx] as f32 * inv + col.0 * a).clamp(0.0, 255.0) as u8;
            base[idx + 1] = (base[idx + 1] as f32 * inv + col.1 * a).clamp(0.0, 255.0) as u8;
            base[idx + 2] = (base[idx + 2] as f32 * inv + col.2 * a).clamp(0.0, 255.0) as u8;
        }
    }
}

pub(crate) fn draw_pine_line_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    y_frac: f32,
    seed: u32,
    col: (f32, f32, f32),
) {
    let base_y = (h as f32 * y_frac) as i32;
    let mut tx = 0i32;
    let mut i = 0u32;
    while tx < w as i32 + 12 {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ seed);
        let th = ((h as f32) * (0.045 + (hh & 0xFF) as f32 / 255.0 * 0.085)) as i32;
        let hw_max = (th / 2).max(2);
        for row in 0..th {
            let hw = (row * hw_max) / th.max(1);
            let y = base_y - th + row;
            for dx in -hw..=hw {
                blend_px(base, w, h, tx + dx, y, col.0, col.1, col.2, 0.90);
            }
        }
        tx += (hw_max * 3 / 4).max(4) + ((hh >> 12) % 4) as i32;
        i += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_aa_streak_buf(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
) {
    let dy = y1 - y0;
    let dx = x1 - x0;
    let steps = dy.abs().max(dx.abs()).ceil().max(1.0) as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let px = x0 + dx * t;
        let py = y0 + dy * t;
        let ix = px.floor() as i32;
        let fx = px - ix as f32;
        let a = alpha * t;
        blend_px(buf, w, h, ix, py as i32, r, g, b, a * (1.0 - fx));
        blend_px(buf, w, h, ix + 1, py as i32, r, g, b, a * fx);
    }
}

#[inline]
pub(crate) fn ign(x: u32, y: u32) -> f32 {
    let v = 52.982_918 * ((0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract());
    v.fract()
}

#[inline]
pub(crate) fn lerp3(
    t: f32,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    c: (f32, f32, f32),
) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        let k = t * 2.0;
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
    } else {
        let k = (t - 0.5) * 2.0;
        (b.0 + (c.0 - b.0) * k, b.1 + (c.1 - b.1) * k, b.2 + (c.2 - b.2) * k)
    }
}

#[inline]
pub(crate) fn lerp4(
    t: f32,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    c: (f32, f32, f32),
    d: (f32, f32, f32),
) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t < 0.34 {
        let k = t / 0.34;
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
    } else if t < 0.68 {
        let k = (t - 0.34) / 0.34;
        (b.0 + (c.0 - b.0) * k, b.1 + (c.1 - b.1) * k, b.2 + (c.2 - b.2) * k)
    } else {
        let k = (t - 0.68) / 0.32;
        (c.0 + (d.0 - c.0) * k, c.1 + (d.1 - c.1) * k, c.2 + (d.2 - c.2) * k)
    }
}

#[inline]
fn value_noise1(x: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let xf = x - xi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let a = (hash_u32((xi as u32) ^ seed) & 0xFFFF) as f32 / 65535.0;
    let b = (hash_u32((xi.wrapping_add(1) as u32) ^ seed) & 0xFFFF) as f32 / 65535.0;
    a + (b - a) * u
}

pub(crate) fn fbm1(x: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves {
        sum += value_noise1(x * freq, seed.wrapping_add(o * 97)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

#[inline]
fn value_noise2(x: f32, y: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let h = |ix: i32, iy: i32| -> f32 {
        let k = (ix as u32).wrapping_mul(374_761_393)
            ^ (iy as u32).wrapping_mul(668_265_263)
            ^ seed;
        (hash_u32(k) & 0xFFFF) as f32 / 65535.0
    };
    let n00 = h(xi, yi);
    let n10 = h(xi + 1, yi);
    let n01 = h(xi, yi + 1);
    let n11 = h(xi + 1, yi + 1);
    let nx0 = n00 + (n10 - n00) * u;
    let nx1 = n01 + (n11 - n01) * u;
    nx0 + (nx1 - nx0) * v
}

pub(crate) fn fbm2(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves {
        sum += value_noise2(x * freq, y * freq, seed.wrapping_add(o * 131)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.02;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

#[allow(clippy::too_many_arguments)]
fn build_forked_bolt(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    disp: f32,
    width: f32,
    depth: u32,
    seed: u32,
    out: &mut Vec<(f32, f32, f32, f32, f32)>,
) {
    if depth == 0 {
        out.push((x0, y0, x1, y1, width));
        return;
    }
    let h = hash_u32(seed);
    let off = ((h & 0xFFFF) as f32 / 65535.0 - 0.5) * disp;
    let mx = (x0 + x1) * 0.5 + off;
    let my = (y0 + y1) * 0.5;
    build_forked_bolt(
        x0,
        y0,
        mx,
        my,
        disp * 0.52,
        width,
        depth - 1,
        seed.wrapping_mul(31) ^ 0x17,
        out,
    );
    build_forked_bolt(
        mx,
        my,
        x1,
        y1,
        disp * 0.52,
        width,
        depth - 1,
        seed.wrapping_mul(37) ^ 0x53,
        out,
    );
    if depth >= 2 && ((h >> 20) & 3) == 0 {
        let dir = if (h & 1) == 0 { 1.0 } else { -1.0 };
        let bx = mx + dir * (disp * 0.9 + 18.0);
        let by = my + (y1 - y0) * 0.48;
        build_forked_bolt(
            mx,
            my,
            bx,
            by,
            disp * 0.45,
            width * 0.55,
            depth - 2,
            seed.wrapping_mul(17) ^ 0x99,
            out,
        );
    }
}

#[inline]
pub(crate) fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_renders_opaque_frames_into_a_reused_buffer() {
        let mut r = LiveBgRenderer::with_size(200, 168);
        let first = r.step(1, 0.055).as_ptr();
        for effect in 1u8..=21 {
            let frame = r.step(effect, 0.055);
            assert_eq!(frame.len(), 200 * 168 * 4, "effect {effect}");
            assert_eq!(frame[3], 255, "effect {effect}");
            assert_eq!(frame.as_ptr(), first, "effect {effect} must reuse the buffer");
        }
        assert_eq!(LiveBgRenderer::with_size(80, 48).step(13, 1.45).len(), 80 * 48 * 4);
    }

    /// Writes every scene to `RELAY_SCENE_OUT` as a raw RGBA file, to look at.
    #[test]
    #[ignore = "writes pictures"]
    fn dump_scenes() {
        let dir = std::path::PathBuf::from(std::env::var("RELAY_SCENE_OUT").unwrap());
        for effect in 1u8..=21 {
            let pixel = (13..=18).contains(&effect);
            let (w, h) = if pixel { (PIXEL_W, PIXEL_H) } else { (440, 370) };
            let mut r = LiveBgRenderer::with_size(w, h);
            for _ in 0..60 {
                r.step(effect, 0.055);
            }
            std::fs::write(dir.join(format!("{effect:02}_{w}x{h}.rgba")), r.step(effect, 0.055)).unwrap();
        }
    }

    /// Run with `cargo test --release -- --ignored --nocapture frame_times`.
    #[test]
    #[ignore = "measures speed"]
    fn frame_times() {
        for effect in 1u8..=21 {
            let pixel = (13..=18).contains(&effect);
            let (w, h) = if pixel { (PIXEL_W, PIXEL_H) } else { (440, 370) };
            let mut r = LiveBgRenderer::with_size(w, h);
            r.step_dimmed(effect, 0.055, 10);
            let start = std::time::Instant::now();
            for _ in 0..100 {
                r.step_dimmed(effect, 0.055, 10);
            }
            let scene = start.elapsed().as_secs_f64() * 10.0;
            let size = (1760u32, 1480u32);
            let mut px = vec![0u8; (size.0 * size.1 * 6) as usize];
            let (sharp, glass) = px.split_at_mut((size.0 * size.1 * 3) as usize);
            let out = Backdrop { width: size.0, height: size.1, sharp: sharp.as_mut_ptr(), glass: glass.as_mut_ptr(), tint: 0x9010_1418 };
            let start = std::time::Instant::now();
            for _ in 0..20 {
                r.step_dimmed(effect, 0.055, 10);
                unsafe { r.show(effect, &out) };
            }
            let total = start.elapsed().as_secs_f64() * 50.0;
            println!("effect {effect:2}: scene {scene:.2} ms, scaled to a 200% window {total:.2} ms");
        }
    }

    #[test]
    fn scaling_fills_the_window_and_keeps_flat_colors() {
        let flat: Vec<u8> = [10u8, 120, 250, 255].repeat(20 * 17);
        for size in [(880u32, 740u32), (1760, 1480), (33, 21), (20, 17), (7, 5)] {
            let mut out = vec![0u8; (size.0 * size.1 * 3) as usize];
            Scaler::default().smooth(&flat, (20, 17), &mut out, size);
            assert!(out.chunks(3).all(|p| p == [10, 120, 250]), "smooth {size:?}");
            out.fill(0);
            scale_pixels(&flat, (20, 17), &mut out, size);
            assert!(out.chunks(3).all(|p| p == [10, 120, 250]), "pixels {size:?}");
        }
        let (mut sharp, mut glass) = (vec![0u8; 80 * 60 * 3], vec![0u8; 80 * 60 * 3]);
        let out = Backdrop { width: 80, height: 60, sharp: sharp.as_mut_ptr(), glass: glass.as_mut_ptr(), tint: 0x8000_0000 };
        let mut r = LiveBgRenderer::with_size(40, 30);
        assert!(r.set_picture(&[200u8, 100, 50, 255].repeat(300 * 200), 300, 200, 0));
        assert!(unsafe { r.show(0, &out) });
        assert!(sharp.chunks(3).all(|p| p == [200, 100, 50]));
        assert!(glass.chunks(3).all(|p| p == [99, 49, 24]), "half mixed with black: {:?}", &glass[..3]);
        assert!(!r.set_picture(&[0; 12], 2, 2, 0), "a wrong size must be refused");
    }

    #[test]
    fn dimming_darkens_color_but_not_alpha() {
        let mut px = [200u8, 100, 50, 255];
        apply_dim_inplace(&mut px, 50);
        assert_eq!(px, [100, 50, 25, 255]);
    }
}
