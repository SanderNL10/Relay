//! The eight painted scenes: a cached still picture plus a few quiet moving things on top.
//!
//! A frame only puts back the small areas the last frame changed in that buffer and draws the new
//! ones, so the cost does not grow with the window size.

use crate::render::Frost;
use relay_plugin_sdk::Backdrop;

/// Effect id of the first scene. Ids 1..=21 belong to the scenes Relay had before 3.0.3.
pub const FIRST_EFFECT: u8 = 32;
pub const SCENES: usize = 8;

const RAINY: usize = 0;
const SNOW_CABIN: usize = 1;
const FIRESIDE: usize = 2;
const CAMPFIRE: usize = 3;
const NIGHT_TRAIN: usize = 4;
const GREENHOUSE: usize = 5;
const CAFE: usize = 6;
const BOATHOUSE: usize = 7;

/// The scene that replaces each old effect id, so an older Relay still gets a fitting picture.
const LEGACY: [usize; 21] = [
    RAINY, SNOW_CABIN, RAINY, BOATHOUSE, SNOW_CABIN, RAINY, BOATHOUSE, GREENHOUSE, BOATHOUSE, SNOW_CABIN, CAMPFIRE,
    CAMPFIRE, CAFE, CAMPFIRE, RAINY, BOATHOUSE, NIGHT_TRAIN, CAFE, CAFE, FIRESIDE, NIGHT_TRAIN,
];

pub fn scene_of(effect: u8) -> Option<usize> {
    match effect {
        1..=21 => Some(LEGACY[effect as usize - 1]),
        _ => (effect as usize).checked_sub(FIRST_EFFECT as usize).filter(|i| *i < SCENES),
    }
}

macro_rules! asset {
    ($name:literal) => {
        include_bytes!(concat!("../assets/", $name))
    };
}

fn art(scene: usize) -> (&'static [u8], Option<&'static [u8]>) {
    match scene {
        RAINY => (asset!("rainy_window.jpg"), Some(asset!("rainy_window_mask.jpg"))),
        SNOW_CABIN => (asset!("snow_cabin.jpg"), None),
        FIRESIDE => (asset!("fireside.jpg"), Some(asset!("fireside_mask.jpg"))),
        CAMPFIRE => (asset!("campfire.jpg"), None),
        NIGHT_TRAIN => (asset!("night_train.jpg"), Some(asset!("night_train_mask.jpg"))),
        GREENHOUSE => (asset!("greenhouse.jpg"), None),
        CAFE => (asset!("corner_cafe.jpg"), None),
        _ => (asset!("boathouse.jpg"), Some(asset!("boathouse_mask.jpg"))),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// Where the picture sits in the window: cover, centered. Positions are fractions of the picture.
#[derive(Clone, Copy)]
struct Place {
    w: u32,
    h: u32,
    pic_w: f32,
    pic_h: f32,
    off_x: f32,
    off_y: f32,
}

impl Place {
    fn at(&self, fx: f32, fy: f32) -> (f32, f32) {
        (fx * self.pic_w - self.off_x, fy * self.pic_h - self.off_y)
    }

    /// Window pixels per pixel of the 704 wide picture the motion was designed on.
    fn unit(&self) -> f32 {
        self.pic_w / 704.0
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        let clamp = |v: f32, max: u32| v.max(0.0).min(max as f32) as u32;
        Rect { x0: clamp(x0, self.w), y0: clamp(y0, self.h), x1: clamp(x1.ceil(), self.w), y1: clamp(y1.ceil(), self.h) }
    }
}

/// Where weather and water may draw.
struct Mask {
    pixels: Vec<u8>,
    w: u32,
    h: u32,
    /// Area with anything in it, in picture fractions.
    bounds: (f32, f32, f32, f32),
}

impl Mask {
    fn load(jpg: &[u8]) -> Option<Self> {
        let img = image::load_from_memory_with_format(jpg, image::ImageFormat::Jpeg).ok()?.into_luma8();
        let (w, h) = img.dimensions();
        let pixels = img.into_raw();
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (i, v) in pixels.iter().enumerate() {
            if *v > 40 {
                let (x, y) = (i as u32 % w, i as u32 / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
        let bounds = (x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32);
        Some(Self { pixels, w, h, bounds })
    }

    /// 0..=255 at window pixel `(x, y)`.
    fn at(&self, place: &Place, x: u32, y: u32) -> u32 {
        let pos = |v: f32, len: u32| {
            let p = (v * len as f32 - 0.5).clamp(0.0, len as f32 - 1.001);
            (p as u32, (p.fract() * 256.0) as u32)
        };
        let (mx, fx) = pos((x as f32 + place.off_x + 0.5) / place.pic_w, self.w);
        let (my, fy) = pos((y as f32 + place.off_y + 0.5) / place.pic_h, self.h);
        let at = |x: u32, y: u32| self.pixels[(y * self.w + x) as usize] as u32;
        let top = at(mx, my) * (256 - fx) + at(mx + 1, my) * fx;
        let bottom = at(mx, my + 1) * (256 - fx) + at(mx + 1, my + 1) * fx;
        (top * (256 - fy) + bottom * fy) >> 16
    }
}

/// Soft warm light around a flame or lantern that breathes with it.
struct Glow {
    area: Rect,
    /// One strength per byte of the area, so applying it is one flat loop.
    weight: Vec<u8>,
}

impl Glow {
    /// `(rx, ry)` is where the light has faded out; `floor` cuts it off, for water below it.
    fn new(place: &Place, (fx, fy): (f32, f32), (rx, ry): (f32, f32), floor: f32) -> Self {
        let (cx, cy) = place.at(fx, fy);
        let (rx, ry) = (rx * place.unit(), ry * place.unit());
        let bottom = (cy + ry).min(place.at(0.0, floor).1);
        let area = place.rect(cx - rx, cy - ry, cx + rx, bottom);
        let mut weight = Vec::with_capacity(((area.x1 - area.x0) * (area.y1 - area.y0) * 3) as usize);
        let edge = (-2.9f32).exp();
        for y in area.y0..area.y1 {
            for x in area.x0..area.x1 {
                let d = ((x as f32 - cx) / rx).powi(2) + ((y as f32 - cy) / ry).powi(2);
                let w = (((-2.9 * d).exp() - edge) / (1.0 - edge)).max(0.0);
                weight.extend([(w * 255.0) as u8; 3]);
            }
        }
        Self { area, weight }
    }

    /// Writes the lit area from the still picture, so it also undoes the previous frame.
    fn draw(&self, still: &[u8], out: &mut [u8], stride: usize, gain: f32) {
        let k = (gain * 256.0) as i16;
        let len = (self.area.x1 - self.area.x0) as usize * 3;
        if len == 0 {
            return;
        }
        for (row, weight) in self.weight.chunks_exact(len).enumerate() {
            let start = (self.area.y0 as usize + row) * stride + self.area.x0 as usize * 3;
            for ((o, &v), &w) in out[start..start + len].iter_mut().zip(&still[start..start + len]).zip(weight) {
                let lit = ((v as u16 * w as u16) >> 8) as i16;
                *o = (v as i16 + ((lit * k) >> 8)).clamp(0, 255) as u8;
            }
        }
    }
}

/// The part of the picture a flame may wobble in.
struct Flame {
    area: Rect,
    /// How much each pixel moves: only the bright flame does.
    weight: Vec<u8>,
}

impl Flame {
    fn new(place: &Place, (fx, fy): (f32, f32), art: &[u8]) -> Self {
        let (cx, cy) = place.at(fx, fy);
        let s = place.unit();
        let area = place.rect(cx - 36.0 * s, cy - 56.0 * s, cx + 36.0 * s, cy + 6.0 * s);
        let (w, h) = ((area.x1 - area.x0) as usize, (area.y1 - area.y0) as usize);
        let mut weight: Vec<u8> = (0..w * h)
            .map(|i| {
                let at = ((area.y0 as usize + i / w) * place.w as usize + area.x0 as usize + i % w) * 3;
                if art[at] > 225 { 255 } else { 0 }
            })
            .collect();
        // A soft edge, so the wobble has no visible border.
        let radius = (5.0 * s) as usize + 1;
        let mut line = Vec::new();
        for (count, step, len, stride) in [(h, w, w, 1), (w, 1, h, w)] {
            for i in 0..count {
                line.clear();
                line.extend((0..len).map(|j| weight[i * step + j * stride] as u32));
                for j in 0..len {
                    let (a, b) = (j.saturating_sub(radius), (j + radius + 1).min(len));
                    weight[i * step + j * stride] = (line[a..b].iter().sum::<u32>() / (radius as u32 * 2 + 1)) as u8;
                }
            }
        }
        for v in &mut weight {
            *v = (*v as u32 * 9 / 4).min(255) as u8;
        }
        Self { area, weight }
    }

    fn draw(&self, place: &Place, still: &[u8], out: &mut [u8], t: f32) {
        let (a, s) = (self.area, place.unit());
        let (w, h) = ((a.x1 - a.x0) as i32, (a.y1 - a.y0) as i32);
        if w < 2 || h < 2 {
            return;
        }
        let stride = place.w as usize * 3;
        let phase = t / 6.0 * std::f32::consts::TAU;
        let rise: Vec<i32> = (0..w)
            .map(|x| ((x as f32 / s * 0.2 + phase * 17.0).sin() * 2.6 * s * 256.0) as i32)
            .collect();
        for y in 0..h {
            let up = (h - y) as f32 / h as f32;
            let ys = y as f32 / s;
            let sway = ((ys * 0.16 + phase * 13.0).sin() * 3.0 + (ys * 0.33 + phase * 21.0).sin() * 1.4) * up * s;
            let sway = (sway * 256.0) as i32;
            for x in 0..w {
                let weight = self.weight[(y * w + x) as usize] as u32;
                if weight < 8 {
                    continue;
                }
                let sx = ((x << 8) + sway).clamp(0, (w - 1) * 256 - 1);
                let sy = ((y << 8) + ((rise[x as usize] as f32 * up) as i32)).clamp(0, (h - 1) * 256 - 1);
                let (px, fx, py, fy) = ((sx >> 8) as usize, sx as u32 & 255, (sy >> 8) as usize, sy as u32 & 255);
                let src = (a.y0 as usize + py) * stride + (a.x0 as usize + px) * 3;
                let dst = (a.y0 + y as u32) as usize * stride + (a.x0 + x as u32) as usize * 3;
                for c in 0..3 {
                    let at = |o: usize| still[src + o + c] as u32;
                    let top = at(0) * (256 - fx) + at(3) * fx;
                    let bottom = at(stride) * (256 - fx) + at(stride + 3) * fx;
                    let warped = (top * (256 - fy) + bottom * fy) >> 16;
                    // Added on top of the glow already in `out`.
                    let delta = (warped as i32 - still[dst + c] as i32) * weight as i32 / 255;
                    out[dst + c] = (out[dst + c] as i32 + delta).clamp(0, 255) as u8;
                }
            }
        }
    }
}

/// A row of water: pixels `x0..x1` of row `y`.
#[derive(Clone, Copy)]
struct Span {
    y: u32,
    x0: u32,
    x1: u32,
}

/// The still picture of one scene at one window size, and what moves on it.
pub struct Painted {
    key: (usize, u32, u32, u32, u32),
    scene: usize,
    place: Place,
    pub still: Vec<u8>,
    pub glass: Vec<u8>,
    mask: Option<Mask>,
    glow: Option<Glow>,
    flame: Option<Flame>,
    water: Vec<Span>,
    stars: Vec<(f32, f32, u32)>,
    /// Particle colors are dimmed like the picture.
    keep: u32,
}

/// Cover-scales `art` to `w * h`; returns the pixels and where the picture sits.
fn cover(art: &image::RgbImage, w: u32, h: u32) -> (Vec<u8>, Place) {
    let scale = (w as f32 / art.width() as f32).max(h as f32 / art.height() as f32);
    let (pw, ph) = (
        ((art.width() as f32 * scale).round() as u32).max(w),
        ((art.height() as f32 * scale).round() as u32).max(h),
    );
    let scaled = image::imageops::resize(art, pw, ph, image::imageops::FilterType::Triangle);
    let (ox, oy) = ((pw - w) / 2, (ph - h) / 2);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for row in scaled.as_raw().chunks_exact(pw as usize * 3).skip(oy as usize).take(h as usize) {
        out.extend_from_slice(&row[ox as usize * 3..][..w as usize * 3]);
    }
    (out, Place { w, h, pic_w: pw as f32, pic_h: ph as f32, off_x: ox as f32, off_y: oy as f32 })
}

impl Painted {
    pub fn matches(&self, scene: usize, w: u32, h: u32, dim: u32, tint: u32) -> bool {
        self.key == (scene, w, h, dim, tint)
    }

    pub fn new(scene: usize, w: u32, h: u32, dim: u32, tint: u32, frost: &mut Frost) -> Option<Self> {
        let (jpg, mask) = art(scene);
        // Dropped at the end: only the scaled copies stay in memory.
        let art = image::load_from_memory_with_format(jpg, image::ImageFormat::Jpeg).ok()?.into_rgb8();
        let (mut still, place) = cover(&art, w, h);
        drop(art);

        let flame = match scene {
            FIRESIDE => Some(Flame::new(&place, (0.7227, 0.868), &still)),
            CAMPFIRE => Some(Flame::new(&place, (0.623, 0.868), &still)),
            _ => None,
        };
        // Stars only twinkle on open sky, not on trees or the moon.
        let mut stars = Vec::new();
        if scene == CAMPFIRE {
            for i in 0..400 {
                let (fx, fy) = (random(i, 1), random(i, 2) * 0.3);
                let (x, y) = place.at(fx, fy);
                if x >= 2.0 && y >= 2.0 && x < w as f32 - 2.0 && y < h as f32 - 2.0 {
                    let px = &still[(y as usize * w as usize + x as usize) * 3..][..3];
                    if px[2] > px[0].saturating_add(12) && (70..200).contains(&px[2]) && stars.len() < 36 {
                        stars.push((fx, fy, i));
                    }
                }
            }
        }

        let dim = dim.min(80);
        let keep = 100 - dim;
        if dim > 0 {
            let lut: [u8; 256] = std::array::from_fn(|i| ((i as u32 * keep + 50) / 100) as u8);
            for v in &mut still {
                *v = lut[*v as usize];
            }
        }

        let rgba: Vec<u8> = still.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let glass = frost.glass(&rgba, (w, h), (w, h), tint);
        drop(rgba);

        let mask = mask.and_then(Mask::load);
        let glow = match scene {
            FIRESIDE => Some(Glow::new(&place, (0.7227, 0.868), (190.0, 140.0), 1.0)),
            CAMPFIRE => Some(Glow::new(&place, (0.623, 0.868), (170.0, 100.0), 1.0)),
            GREENHOUSE => Some(Glow::new(&place, (0.643, 0.82), (110.0, 90.0), 1.0)),
            BOATHOUSE => Some(Glow::new(&place, (0.575, 0.758), (80.0, 70.0), 1.0)),
            _ => None,
        };
        let mut water = Vec::new();
        if scene == CAFE || scene == BOATHOUSE {
            let top = place.at(0.0, if scene == CAFE { 0.905 } else { 0.65 }).1.max(0.0) as u32;
            for y in top..h {
                match &mask {
                    None => water.push(Span { y, x0: 0, x1: w }),
                    Some(mask) => {
                        let mut from = None;
                        for x in 0..=w {
                            let wet = x < w && mask.at(&place, x, y) > 128;
                            match (from, wet) {
                                (None, true) => from = Some(x),
                                (Some(x0), false) => {
                                    if x - x0 > 3 {
                                        water.push(Span { y, x0, x1: x });
                                    }
                                    from = None;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        Some(Self { key: (scene, w, h, dim, tint), scene, place, still, glass, mask, glow, flame, water, stars, keep })
    }

    /// Bytes held for this scene.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.still.len()
            + self.glass.len()
            + self.mask.as_ref().map_or(0, |m| m.pixels.len())
            + self.glow.as_ref().map_or(0, |g| g.weight.len())
            + self.flame.as_ref().map_or(0, |f| f.weight.len())
            + self.water.len() * std::mem::size_of::<Span>()
    }

    /// Puts the still picture back where `dirty` says the last frame drew, then draws the scene at
    /// time `t` and records what changed.
    pub fn draw(&self, out: &mut [u8], t: f32, dirty: &mut Vec<Rect>) {
        let stride = self.place.w as usize * 3;
        for r in dirty.drain(..) {
            for y in r.y0..r.y1 {
                let from = y as usize * stride;
                let range = from + r.x0 as usize * 3..from + r.x1 as usize * 3;
                out[range.clone()].copy_from_slice(&self.still[range]);
            }
        }

        let tau = std::f32::consts::TAU;
        let flicker = 0.10 * (tau * t * 1.83).sin() + 0.07 * (tau * t * 2.83 + 1.0).sin() + 0.05 * (tau * t * 4.83 + 2.0).sin();
        if let Some(glow) = &self.glow {
            // Lanterns barely move; open fires do, and light the room a little.
            let gain = match self.scene {
                FIRESIDE | CAMPFIRE => flicker * 1.1 + 0.07,
                _ => flicker * 0.55 + 0.05,
            };
            glow.draw(&self.still, out, stride, gain);
        }
        if let Some(flame) = &self.flame {
            flame.draw(&self.place, &self.still, out, t);
        }
        self.ripple(out, t, dirty);

        let mut pen = Pen { out, place: self.place, mask: None, dirty, keep: self.keep };
        match self.scene {
            RAINY => pen.masked(&self.mask, |pen, area| rain(pen, area, t, 170, 1.0)),
            SNOW_CABIN => {
                snow(&mut pen, (0.0, 0.0, 1.0, 1.0), t, 70, (0.0, 1.0));
                smoke(&mut pen, (0.7545, 0.56), t, 9, 1.0);
            }
            FIRESIDE => pen.masked(&self.mask, |pen, area| snow(pen, area, t, 16, (0.0, 1.0))),
            CAMPFIRE => {
                embers(&mut pen, (0.623, 0.868), t);
                for &(fx, fy, i) in &self.stars {
                    let shine = (t * (0.6 + random(i, 3)) + random(i, 4) * tau).sin().max(0.0);
                    let (x, y) = pen.place.at(fx, fy);
                    let size = 1.1 * pen.place.unit();
                    pen.disc((x, y), size, [255, 244, 230], shine * shine * 0.9);
                }
            }
            NIGHT_TRAIN => {
                pen.masked(&self.mask, |pen, area| snow(pen, area, t, 30, (-1.0, 0.25)));
                smoke(&mut pen, (0.557, 0.765), t, 5, 0.38);
            }
            GREENHOUSE => fireflies(&mut pen, t),
            CAFE => rain(&mut pen, (0.0, 0.0, 1.0, 1.0), t, 60, 0.6),
            _ => leaves(&mut pen, t),
        }
    }

    /// Shifts each row of water a pixel or so, back and forth.
    fn ripple(&self, out: &mut [u8], t: f32, dirty: &mut Vec<Rect>) {
        let (stride, s) = (self.place.w as usize * 3, self.place.unit());
        for span in &self.water {
            let y = span.y as f32 / s;
            let shift = (y * 0.45 + t * 2.1).sin() * 1.1 * s + (y * 0.17 - t * 1.3).sin() * 0.7 * s;
            let (whole, f) = (shift.floor() as i64, ((shift - shift.floor()) * 256.0) as u16);
            // Stays inside the row, so the two source pixels always exist.
            let x0 = (span.x0 as i64).max(-whole) as usize;
            let x1 = (span.x1 as i64).min(self.place.w as i64 - 1 - whole).max(x0 as i64) as usize;
            if x1 == x0 {
                continue;
            }
            let row = span.y as usize * stride;
            let (to, len) = (row + x0 * 3, (x1 - x0) * 3);
            let from = (to as i64 + whole * 3) as usize;
            let (a, b) = (&self.still[from..from + len], &self.still[from + 3..from + 3 + len]);
            for ((o, &a), &b) in out[to..to + len].iter_mut().zip(a).zip(b) {
                *o = ((a as u16 * (256 - f) + b as u16 * f) >> 8) as u8;
            }
            dirty.push(Rect { x0: x0 as u32, y0: span.y, x1: x1 as u32, y1: span.y + 1 });
        }
    }
}

/// Blends shapes onto the frame and remembers where.
struct Pen<'a> {
    out: &'a mut [u8],
    place: Place,
    mask: Option<&'a Mask>,
    dirty: &'a mut Vec<Rect>,
    keep: u32,
}

impl<'a> Pen<'a> {
    /// Runs `draw` with the mask on, over the area the mask covers.
    fn masked(&mut self, mask: &'a Option<Mask>, draw: impl FnOnce(&mut Self, (f32, f32, f32, f32))) {
        if let Some(mask) = mask {
            self.mask = Some(mask);
            draw(self, mask.bounds);
            self.mask = None;
        }
    }

    fn color(&self, c: [u8; 3]) -> [u32; 3] {
        c.map(|v| v as u32 * self.keep / 100)
    }

    fn blend(&mut self, x: u32, y: u32, c: [u32; 3], alpha: f32) {
        let mut a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if let Some(mask) = self.mask {
            a = a * mask.at(&self.place, x, y) / 255;
        }
        if a == 0 {
            return;
        }
        let px = &mut self.out[(y as usize * self.place.w as usize + x as usize) * 3..][..3];
        for (p, c) in px.iter_mut().zip(c) {
            *p = ((*p as u32 * (256 - a) + c * a) >> 8) as u8;
        }
    }

    /// Calls `cover` for every pixel of the box and blends with the strength it returns.
    fn shape(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), c: [u8; 3], cover: impl Fn(f32, f32) -> f32) {
        let r = self.place.rect(x0, y0, x1, y1);
        if r.x0 >= r.x1 || r.y0 >= r.y1 {
            return;
        }
        let c = self.color(c);
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let a = cover(x as f32 + 0.5, y as f32 + 0.5);
                if a > 0.004 {
                    self.blend(x, y, c, a);
                }
            }
        }
        self.dirty.push(r);
    }

    fn disc(&mut self, (cx, cy): (f32, f32), radius: f32, c: [u8; 3], alpha: f32) {
        let r = radius + 1.0;
        self.shape((cx - r, cy - r, cx + r, cy + r), c, |x, y| {
            alpha * (radius + 0.5 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()).clamp(0.0, 1.0)
        });
    }

    /// Fades out from the middle.
    fn blob(&mut self, (cx, cy): (f32, f32), radius: f32, c: [u8; 3], alpha: f32) {
        self.shape((cx - radius, cy - radius, cx + radius, cy + radius), c, |x, y| {
            let k = (1.0 - ((x - cx).powi(2) + (y - cy).powi(2)) / (radius * radius)).max(0.0);
            alpha * k * k
        });
    }

    /// A thin, nearly upright line: `lean` sideways pixels per pixel down.
    fn streak(&mut self, (x, y): (f32, f32), len: f32, lean: f32, c: [u8; 3], alpha: f32) {
        let r = self.place.rect(x + lean.min(0.0) * len - 1.0, y, x + lean.max(0.0) * len + 2.0, y + len);
        if r.x0 >= r.x1 || r.y0 >= r.y1 {
            return;
        }
        let c = self.color(c);
        for row in r.y0..r.y1 {
            let along = row as f32 - y;
            let at = x + lean * along;
            // Brighter towards the head.
            let a = alpha * (0.35 + 0.65 * (along / len).clamp(0.0, 1.0));
            let left = at.floor();
            for (px, share) in [(left, 1.0 - (at - left)), (left + 1.0, at - left)] {
                if px >= r.x0 as f32 && px < r.x1 as f32 {
                    self.blend(px as u32, row, c, a * share);
                }
            }
        }
        self.dirty.push(r);
    }
}

/// A fixed random number 0..1 for particle `i`.
fn random(i: u32, salt: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

const DEPTHS: [f32; 3] = [0.4, 0.7, 1.0];

fn rain(pen: &mut Pen, (fx0, fy0, fx1, fy1): (f32, f32, f32, f32), t: f32, count: u32, strength: f32) {
    let s = pen.place.unit();
    let (x0, y0) = pen.place.at(fx0, fy0);
    let (x1, y1) = pen.place.at(fx1, fy1);
    for i in 0..count {
        let d = DEPTHS[i as usize % 3];
        let len = (8.0 + 11.0 * d) * s;
        let fall = y1 - y0 + len;
        let y = y0 - len + (random(i, 1) * fall + t * (300.0 + 320.0 * d) * s) % fall;
        let x = x0 + random(i, 2) * (x1 - x0);
        pen.streak((x, y), len, -0.16, [224, 232, 255], (0.14 + 0.26 * d) * strength);
    }
}

/// `wind` is `(sideways, down)`: snow outside a train window drifts past instead of falling.
fn snow(pen: &mut Pen, (fx0, fy0, fx1, fy1): (f32, f32, f32, f32), t: f32, per_depth: u32, wind: (f32, f32)) {
    let s = pen.place.unit();
    let (x0, y0) = pen.place.at(fx0, fy0);
    let (x1, y1) = pen.place.at(fx1, fy1);
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    for i in 0..per_depth * 3 {
        let d = DEPTHS[i as usize % 3];
        let speed = (14.0 + 34.0 * d) * s;
        let sway = 6.0 * d * s * (t * (0.7 + random(i, 4)) + random(i, 3) * 6.3).sin();
        let x = x0 + (random(i, 1) * w + t * speed * wind.0 + sway).rem_euclid(w);
        let y = y0 + (random(i, 2) * h + t * speed * wind.1).rem_euclid(h);
        pen.disc((x, y), (0.5 + 1.3 * d) * s, [240, 242, 255], 0.25 + 0.5 * d);
    }
}

/// Chimney smoke, or the faint steam of a mug.
fn smoke(pen: &mut Pen, (fx, fy): (f32, f32), t: f32, puffs: u32, size: f32) {
    let s = pen.place.unit() * size;
    let (x, y) = pen.place.at(fx, fy);
    for i in 0..puffs {
        let u = (i as f32 / puffs as f32 + t / 7.0) % 1.0;
        let at = (x + (30.0 * u + 9.0 * (u * 7.0).sin()) * s, y - u * 95.0 * s);
        let alpha = 0.34 * (std::f32::consts::PI * u).sin() * (0.45 + 0.55 * size.min(1.0));
        pen.blob(at, (8.0 + 24.0 * u) * s, [222, 208, 208], alpha);
    }
}

fn embers(pen: &mut Pen, (fx, fy): (f32, f32), t: f32) {
    let s = pen.place.unit();
    let (x, y) = pen.place.at(fx, fy);
    for i in 0..9 {
        let u = (random(i, 1) + t / (3.2 + 2.0 * random(i, 2))) % 1.0;
        let side = (random(i, 3) - 0.5) * 28.0 * (1.0 + u) + 8.0 * (u * 9.0 + random(i, 4) * 6.0).sin();
        pen.disc((x + side * s, y - (18.0 + u * 110.0) * s), 1.4 * (1.0 - u) * s, [255, 176, 92], 0.9 * (1.0 - u));
    }
}

fn fireflies(pen: &mut Pen, t: f32) {
    let s = pen.place.unit();
    for i in 0..10 {
        let slow = |salt: u32| 0.12 + 0.2 * random(i, salt);
        let fx = 0.08 + 0.84 * random(i, 1) + 0.05 * (t * slow(3) + random(i, 4) * 6.3).sin();
        let fy = 0.42 + 0.46 * random(i, 2) + 0.04 * (t * slow(5) + random(i, 6) * 6.3).sin();
        let shine = 0.5 + 0.5 * (t * (0.8 + random(i, 7)) + random(i, 8) * 6.3).sin();
        let at = pen.place.at(fx, fy);
        pen.blob(at, 8.0 * s, [214, 232, 120], 0.45 * shine);
        pen.disc(at, 1.2 * s, [250, 255, 190], 0.25 + 0.7 * shine);
    }
}

fn leaves(pen: &mut Pen, t: f32) {
    const COLORS: [[u8; 3]; 3] = [[222, 138, 52], [196, 92, 40], [232, 170, 70]];
    let s = pen.place.unit();
    for i in 0..6 {
        let u = (random(i, 1) + t / (13.0 + 7.0 * random(i, 2))) % 1.0;
        let sway = (u * (9.0 + 5.0 * random(i, 3)) + random(i, 4) * 6.3).sin();
        // Falls from the branch in the top left towards the water.
        let fx = 0.23 + 0.22 * random(i, 5) + 0.14 * u + 0.035 * sway;
        let (x, y) = pen.place.at(fx, 0.05 + 0.72 * u);
        let angle = sway * 1.1 + random(i, 6) * 6.3;
        let (sin, cos) = angle.sin_cos();
        let (long, short) = (4.6 * s, 2.4 * s * (0.4 + 0.6 * (t * 1.7 + i as f32).cos().abs()));
        let alpha = (u * 12.0).min((1.0 - u) * 8.0).min(1.0);
        pen.shape((x - long - 1.0, y - long - 1.0, x + long + 1.0, y + long + 1.0), COLORS[i as usize % 3], |px, py| {
            let (dx, dy) = (px - x, py - y);
            let d = (((dx * cos + dy * sin) / long).powi(2) + ((dy * cos - dx * sin) / short).powi(2)).sqrt();
            alpha * ((1.0 - d) * short + 0.5).clamp(0.0, 1.0)
        });
    }
}

/// Frames drawn into buffers the caller hands in turns. Each remembers what it drew, and is only
/// trusted while a few hundred sample pixels are still as it was left.
#[derive(Default)]
pub struct Canvases {
    seen: Vec<Canvas>,
}

struct Canvas {
    sharp: usize,
    glass: usize,
    samples: Vec<u8>,
    dirty: Vec<Rect>,
}

/// Relay keeps two pairs of buffers; a few spare cover reallocations.
const MAX_CANVASES: usize = 4;
const SAMPLES: usize = 256;

fn samples(sharp: &[u8], glass: &[u8]) -> Vec<u8> {
    let step = (sharp.len() / 3 / SAMPLES).max(1) * 3 + 3;
    [sharp, glass]
        .iter()
        .flat_map(|b| (0..SAMPLES).map(move |i| b[(i * step) % b.len()]))
        .collect()
}

impl Canvases {
    pub fn forget(&mut self) {
        self.seen.clear();
    }

    /// # Safety
    /// `out.sharp` and `out.glass` must each point to `width * height * 3` writable bytes, with the
    /// size `painted` was made for.
    pub unsafe fn draw(&mut self, painted: &Painted, t: f32, out: &Backdrop) {
        let len = painted.still.len();
        let sharp = std::slice::from_raw_parts_mut(out.sharp, len);
        let glass = std::slice::from_raw_parts_mut(out.glass, len);
        let found = self.seen.iter().position(|c| c.sharp == out.sharp as usize && c.glass == out.glass as usize);
        let mut canvas = match found {
            Some(i) => self.seen.remove(i),
            None => Canvas { sharp: out.sharp as usize, glass: out.glass as usize, samples: Vec::new(), dirty: Vec::new() },
        };
        if canvas.samples != samples(sharp, glass) {
            sharp.copy_from_slice(&painted.still);
            glass.copy_from_slice(&painted.glass);
            canvas.dirty.clear();
        }
        painted.draw(sharp, t, &mut canvas.dirty);
        canvas.samples = samples(sharp, glass);
        self.seen.push(canvas);
        if self.seen.len() > MAX_CANVASES {
            self.seen.remove(0);
        }
    }
}
