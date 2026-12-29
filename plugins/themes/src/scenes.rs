//! The painted scenes: a cached still picture plus a few quiet moving things on top.
//!
//! A frame only puts back the small areas the last frame changed in that buffer and draws the new
//! ones, so the cost does not grow with the window size.

use crate::render::Frost;
use relay_plugin_sdk::Backdrop;

/// Effect id of the first scene. Ids 1..=21 belong to the scenes Relay had before 3.0.2.
pub const FIRST_EFFECT: u8 = 32;
pub const SCENES: usize = 16;

const RAINY: usize = 0;
const SNOW_CABIN: usize = 1;
const FIRESIDE: usize = 2;
const CAMPFIRE: usize = 3;
const NIGHT_TRAIN: usize = 4;
const GREENHOUSE: usize = 5;
const CAFE: usize = 6;
const BOATHOUSE: usize = 7;
const CHERRY: usize = 8;
const NORTHERN: usize = 9;
const LIGHTHOUSE: usize = 10;
const STORM: usize = 11;
const NEON: usize = 12;
const REEF: usize = 13;
const SPACE: usize = 14;
const GAMES: usize = 15;

/// The scene that replaces each old effect id, so an older Relay still gets a fitting picture.
const LEGACY: [usize; 21] = [
    RAINY, SNOW_CABIN, STORM, BOATHOUSE, NORTHERN, RAINY, BOATHOUSE, CHERRY, BOATHOUSE, SNOW_CABIN, CAMPFIRE,
    CAMPFIRE, NEON, CAMPFIRE, RAINY, BOATHOUSE, SPACE, GAMES, NEON, FIRESIDE, REEF,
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
        BOATHOUSE => (asset!("boathouse.jpg"), Some(asset!("boathouse_mask.jpg"))),
        CHERRY => (asset!("cherry_blossom.jpg"), Some(asset!("cherry_blossom_mask.jpg"))),
        NORTHERN => (asset!("northern_lights.jpg"), None),
        LIGHTHOUSE => (asset!("lighthouse.jpg"), Some(asset!("lighthouse_mask.jpg"))),
        STORM => (asset!("thunderstorm.jpg"), Some(asset!("thunderstorm_mask.jpg"))),
        NEON => (asset!("neon_street.jpg"), None),
        REEF => (asset!("under_the_sea.jpg"), None),
        SPACE => (asset!("space_station.jpg"), Some(asset!("space_station_mask.jpg"))),
        _ => (asset!("game_room.jpg"), None),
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

/// Soft light around a flame, lantern or sign that breathes with it, or the northern lights.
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

    /// The green curtains in the sky of `still`, down to where the mountains start.
    fn curtains(place: &Place, still: &[u8]) -> Self {
        let (top, bottom) = (place.at(0.0, 0.34).1, place.at(0.0, 0.42).1);
        let area = place.rect(0.0, 0.0, place.w as f32, bottom);
        let mut weight = Vec::with_capacity((area.x1 * area.y1 * 3) as usize);
        for (i, px) in still.chunks_exact(3).take((area.x1 * area.y1) as usize).enumerate() {
            let fade = ((bottom - (i as u32 / place.w) as f32) / (bottom - top)).clamp(0.0, 1.0);
            weight.extend([(px[1].saturating_sub(px[0]) as f32 * 3.0 * fade).min(255.0) as u8; 3]);
        }
        Self { area, weight }
    }

    /// Writes the lit area from the still picture, so it also undoes the previous frame. `gain` is
    /// asked per column, in window pixels.
    fn draw(&self, still: &[u8], out: &mut [u8], stride: usize, gain: impl Fn(f32) -> f32) {
        // Below a half, so the product stays within 16 bits.
        let k: Vec<i16> = (self.area.x0..self.area.x1).flat_map(|x| [(gain(x as f32).min(0.49) * 256.0) as i16; 3]).collect();
        let len = k.len();
        if len == 0 {
            return;
        }
        for (row, weight) in self.weight.chunks_exact(len).enumerate() {
            let start = (self.area.y0 as usize + row) * stride + self.area.x0 as usize * 3;
            for (((o, &v), &w), &k) in out[start..start + len].iter_mut().zip(&still[start..start + len]).zip(weight).zip(&k) {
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
        let mask = mask.and_then(Mask::load);
        // Stars only twinkle on open sky, not on trees, walls or the moon.
        let mut stars = Vec::new();
        let (low, dark) = match scene {
            CAMPFIRE => (0.3, 70),
            NORTHERN | LIGHTHOUSE => (0.24, 45),
            SPACE => (0.5, 30),
            _ => (0.0, 0),
        };
        for i in 0..if low > 0.0 { 400 } else { 0 } {
            let (fx, fy) = (random(i, 1), random(i, 2) * low);
            let (x, y) = place.at(fx, fy);
            if x >= 2.0 && y >= 2.0 && x < w as f32 - 2.0 && y < h as f32 - 2.0 {
                let px = &still[(y as usize * w as usize + x as usize) * 3..][..3];
                let open = mask.as_ref().filter(|_| scene == SPACE).map_or(true, |m| m.at(&place, x as u32, y as u32) > 250);
                if open && px[2] > px[0].saturating_add(12) && (dark..200).contains(&px[2]) && stars.len() < 36 {
                    stars.push((fx, fy, i));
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

        let glow = match scene {
            FIRESIDE => Some(Glow::new(&place, (0.7227, 0.868), (190.0, 140.0), 1.0)),
            CAMPFIRE => Some(Glow::new(&place, (0.623, 0.868), (170.0, 100.0), 1.0)),
            GREENHOUSE => Some(Glow::new(&place, (0.643, 0.82), (110.0, 90.0), 1.0)),
            BOATHOUSE => Some(Glow::new(&place, (0.575, 0.758), (80.0, 70.0), 1.0)),
            CHERRY => Some(Glow::new(&place, (0.8136, 0.786), (74.0, 66.0), 1.0)),
            NORTHERN => Some(Glow::curtains(&place, &still)),
            LIGHTHOUSE => Some(Glow::new(&place, LAMP, (90.0, 90.0), 1.0)),
            STORM => Some(Glow::new(&place, (0.52, 0.30), (270.0, 160.0), 1.0)),
            NEON => Some(Glow::new(&place, (0.861, 0.527), (90.0, 70.0), 1.0)),
            GAMES => Some(Glow::new(&place, (0.38, 0.405), (90.0, 70.0), 1.0)),
            _ => None,
        };
        let mut water = Vec::new();
        let shore = match scene {
            CAFE => Some(0.905),
            BOATHOUSE => Some(0.65),
            CHERRY => Some(0.66),
            LIGHTHOUSE => Some(0.595),
            NEON => Some(0.9),
            _ => None,
        };
        if let Some(shore) = shore {
            let top = place.at(0.0, shore).1.max(0.0) as u32;
            // `ripple` takes pixels from this far away, so water keeps that distance from walls.
            let reach = (1.8 * place.unit()).ceil() as u32 + 1;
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
                                    let x0 = if x0 > 0 { x0 + reach } else { 0 };
                                    let x1 = if x < w { x.saturating_sub(reach) } else { w };
                                    if x1 > x0 + 3 {
                                        water.push(Span { y, x0, x1 });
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
            let unit = self.place.unit();
            match self.scene {
                // Slow waves of light that wander along the curtains.
                NORTHERN => glow.draw(&self.still, out, stride, |x| {
                    let x = x / unit;
                    0.16 + 0.20 * (x * 0.021 - t * 0.55).sin() + 0.13 * (x * 0.047 + t * 0.8).sin()
                }),
                STORM => {
                    let flash = lightning(t);
                    glow.draw(&self.still, out, stride, |_| flash);
                }
                // Lanterns and signs barely move; open fires do, and light the room a little.
                FIRESIDE | CAMPFIRE => glow.draw(&self.still, out, stride, |_| flicker * 1.1 + 0.07),
                LIGHTHOUSE => glow.draw(&self.still, out, stride, |_| 0.12 + 0.12 * (t * TURN).sin()),
                _ => glow.draw(&self.still, out, stride, |_| flicker * 0.55 + 0.05),
            }
        }
        if let Some(flame) = &self.flame {
            flame.draw(&self.place, &self.still, out, t);
        }
        self.ripple(out, t, dirty);

        let mut pen = Pen { out, place: self.place, mask: None, dirty, keep: self.keep };
        for &(fx, fy, i) in &self.stars {
            let shine = (t * (0.6 + random(i, 3)) + random(i, 4) * tau).sin().max(0.0);
            let (x, y) = pen.place.at(fx, fy);
            let size = 1.1 * pen.place.unit();
            pen.disc((x, y), size, [255, 244, 230], shine * shine * 0.9);
        }
        match self.scene {
            RAINY => pen.masked(&self.mask, |pen, area| rain(pen, area, t, 170, 1.0)),
            SNOW_CABIN => {
                snow(&mut pen, (0.0, 0.0, 1.0, 1.0), t, 70, (0.0, 1.0));
                smoke(&mut pen, (0.7545, 0.56), t, 9, 1.0);
            }
            FIRESIDE => pen.masked(&self.mask, |pen, area| snow(pen, area, t, 16, (0.0, 1.0))),
            CAMPFIRE => {
                embers(&mut pen, (0.623, 0.868), t);
            }
            NIGHT_TRAIN => {
                pen.masked(&self.mask, |pen, area| snow(pen, area, t, 30, (-1.0, 0.25)));
                smoke(&mut pen, (0.557, 0.765), t, 5, 0.38);
            }
            GREENHOUSE => fireflies(&mut pen, t),
            CAFE => rain(&mut pen, (0.0, 0.0, 1.0, 1.0), t, 60, 0.6),
            BOATHOUSE => leaves(&mut pen, t),
            CHERRY => petals(&mut pen, t),
            NORTHERN => smoke(&mut pen, (0.7966, 0.642), t, 9, 0.8),
            LIGHTHOUSE => beam(&mut pen, t),
            STORM => {
                pen.masked(&self.mask, |pen, area| rain(pen, area, t, 150, 0.9));
                smoke(&mut pen, (0.802, 0.855), t, 5, 0.3);
            }
            NEON => {
                smoke(&mut pen, (0.81, 0.73), t, 5, 0.3);
                rain(&mut pen, (0.0, 0.0, 1.0, 1.0), t, 70, 0.6);
            }
            REEF => {
                bubbles(&mut pen, t);
                for (i, &(fx, fy, size)) in JELLIES.iter().enumerate() {
                    jelly(&mut pen, (fx, fy), size, i as f32, t);
                }
            }
            SPACE => {
                pen.masked(&self.mask, |pen, _| shooting_star(pen, t));
                let lamp = pen.place.at(0.809, 0.292);
                let s = pen.place.unit();
                pen.blob(lamp, 9.0 * s, [255, 90, 90], (t * 2.6).sin().max(0.0).powi(6) * 0.9);
                smoke(&mut pen, (0.5575, 0.742), t, 5, 0.36);
            }
            _ => games(&mut pen, t),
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
        let short = 2.4 * s * (0.4 + 0.6 * (t * 1.7 + i as f32).cos().abs());
        let alpha = (u * 12.0).min((1.0 - u) * 8.0).min(1.0);
        leaf(pen, (x, y), (4.6 * s, short), sway * 1.1 + random(i, 6) * 6.3, COLORS[i as usize % 3], alpha);
    }
}

fn leaf(pen: &mut Pen, (x, y): (f32, f32), (long, short): (f32, f32), angle: f32, color: [u8; 3], alpha: f32) {
    let (sin, cos) = angle.sin_cos();
    pen.shape((x - long - 1.0, y - long - 1.0, x + long + 1.0, y + long + 1.0), color, |px, py| {
        let (dx, dy) = (px - x, py - y);
        let d = (((dx * cos + dy * sin) / long).powi(2) + ((dy * cos - dx * sin) / short).powi(2)).sqrt();
        alpha * ((1.0 - d) * short + 0.5).clamp(0.0, 1.0)
    });
}

/// Cherry petals on a light wind from the right.
fn petals(pen: &mut Pen, t: f32) {
    const COLORS: [[u8; 3]; 3] = [[255, 214, 222], [247, 170, 190], [255, 190, 205]];
    let s = pen.place.unit();
    for i in 0..30 {
        let u = (random(i, 1) + t / (15.0 + 9.0 * random(i, 2))) % 1.0;
        let sway = (u * (10.0 + 6.0 * random(i, 3)) + random(i, 4) * 6.3).sin();
        let at = pen.place.at(0.24 + 1.05 * random(i, 5) - 0.32 * u + 0.025 * sway, -0.02 + 0.98 * u);
        let size = (2.2 + 1.6 * random(i, 7)) * s;
        let short = size * (0.3 + 0.45 * (t * 1.5 + i as f32).cos().abs());
        leaf(pen, at, (size, short), sway * 1.3 + random(i, 6) * 6.3, COLORS[i as usize % 3], ((1.0 - u) * 9.0).min(0.9));
    }
}

/// The lamp of the lighthouse, and how fast it turns (radians per second).
const LAMP: (f32, f32) = (0.7591, 0.2838);
const TURN: f32 = 0.5;

/// The beam seen from the side: it reaches out left, shrinks towards us, then goes right.
fn beam(pen: &mut Pen, t: f32) {
    let s = pen.place.unit();
    let (x, y) = pen.place.at(LAMP.0, LAMP.1);
    let (toward, side) = (t * TURN).sin_cos();
    let reach = 430.0 * s * side.abs();
    if reach > 6.0 * s {
        let (left, right) = if side < 0.0 { (x - reach, x) } else { (x, x + reach) };
        let half = |d: f32| (5.0 + 38.0 * d) * s;
        let strength = 0.42 * side.abs().sqrt();
        pen.shape((left, y - half(1.0), right, y + half(1.0)), [255, 236, 178], |px, py| {
            let d = (px - x).abs() / reach;
            let edge = 1.0 - (py - y).abs() / half(d);
            if edge <= 0.0 { 0.0 } else { strength * (1.0 - d) * (edge * 2.0).min(1.0) }
        });
    }
    // Looking straight into it, once per turn.
    pen.blob((x, y), 60.0 * s, [255, 246, 214], toward.max(0.0).powi(10) * 0.8);
}

/// Far away lightning: the clouds light up softly twice, every thirteen seconds. Slow on purpose,
/// so it never flashes.
fn lightning(t: f32) -> f32 {
    let t = (t + 4.0) % 13.0;
    let pulse = |at: f32, wide: f32| (-((t - at) / wide).powi(2)).exp();
    0.49 * pulse(2.0, 0.45) + 0.30 * pulse(3.5, 0.6)
}

fn bubbles(pen: &mut Pen, t: f32) {
    // The chest and two spots on the reef.
    const FROM: [(f32, f32); 3] = [(0.593, 0.86), (0.815, 0.80), (0.30, 0.86)];
    let s = pen.place.unit();
    for i in 0..18 {
        let (fx, fy) = FROM[i as usize % 3];
        let u = (random(i, 1) + t / (11.0 + 7.0 * random(i, 2))) % 1.0;
        let side = 0.03 * (random(i, 3) - 0.5) + 0.008 * (u * 20.0 + random(i, 4) * 6.3).sin();
        let (x, y) = pen.place.at(fx + side, fy * (1.0 - u));
        let radius = (1.6 + 3.0 * random(i, 5)) * (0.7 + 0.5 * u) * s;
        let alpha = (u * 14.0).min((1.0 - u) * 7.0).min(1.0) * 0.7;
        let r = radius + 1.0;
        pen.shape((x - r, y - r, x + r, y + r), [226, 255, 250], |px, py| {
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            let ring = (1.0 - (d - radius + 0.6 * s).abs() / (0.8 * s)).max(0.0);
            alpha * (ring + if d < radius { 0.16 } else { 0.0 })
        });
        pen.disc((x - radius * 0.35, y - radius * 0.35), radius * 0.18, [255, 255, 255], alpha);
    }
}

/// Where each jellyfish hovers, and its size.
const JELLIES: [(f32, f32, f32); 4] = [(0.44, 0.43, 25.0), (0.64, 0.56, 15.0), (0.905, 0.40, 19.0), (0.31, 0.60, 11.0)];

fn jelly(pen: &mut Pen, (fx, fy): (f32, f32), size: f32, i: f32, t: f32) {
    const COLORS: [([u8; 3], [u8; 3]); 2] = [([255, 150, 200], [255, 226, 240]), ([186, 156, 255], [236, 226, 255])];
    let (body, light) = COLORS[i as usize % 2];
    let s = pen.place.unit();
    let (x, y) = pen.place.at(fx + 0.035 * (t * 0.13 + i * 2.1).sin(), fy + 0.045 * (t * 0.21 + i * 1.7).sin());
    // It squeezes, then glides.
    let beat = (t * 1.5 + i * 2.0).sin();
    let (rx, ry) = (size * s * (1.0 + 0.09 * beat), size * s * (0.92 - 0.07 * beat));
    pen.blob((x, y), rx * 2.1, body, 0.26);
    pen.shape((x - rx * 1.3, y, x + rx * 1.3, y + ry * 3.2), light, |px, py| {
        let v = (py - y) / ry;
        let fade = (1.0 - v / 3.2).max(0.0);
        let mut a = 0.0f32;
        for k in 0..6 {
            let k = k as f32 - 2.5;
            let reach = 1.0 - 0.09 * k * k;
            let at = x + rx * (k * 0.29 + 0.13 * v * (v * 2.3 - t * 1.8 + k * 0.9 + i).sin());
            let wide = if k.abs() < 1.0 { 1.7 * s * (1.0 + 0.5 * (v * 6.0 - t * 2.0).sin()) } else { 0.8 * s };
            a = a.max((wide + 0.5 - (px - at).abs()).clamp(0.0, 1.0) * (reach - v / 3.2).clamp(0.0, 0.25) * 4.0);
        }
        a * fade * 0.62
    });
    let hem = |px: f32| 0.16 + 0.07 * ((px - x) / rx * 13.0).cos();
    let inside = move |px: f32, py: f32| {
        let (u, v) = ((px - x) / rx, (py - y) / ry);
        let edge = if v < 0.0 { 1.0 - (u * u + v * v).sqrt() } else { (1.0 - u.abs()).min(hem(px) - v) };
        (edge, v)
    };
    let bell = (x - rx - 1.0, y - ry - 1.0, x + rx + 1.0, y + ry * 0.3 + 1.0);
    pen.shape(bell, body, |px, py| {
        let (edge, v) = inside(px, py);
        (edge * ry + 0.5).clamp(0.0, 1.0) * (0.62 + 0.28 * v.max(-1.0))
    });
    pen.shape(bell, light, |px, py| {
        let (edge, v) = inside(px, py);
        let rim = (1.0 - edge * 5.0).clamp(0.0, 1.0) * 0.5;
        (edge * ry + 0.5).clamp(0.0, 1.0) * (rim + 0.45 * (-v - 0.45).max(0.0))
    });
}

fn shooting_star(pen: &mut Pen, t: f32) {
    const EVERY: f32 = 9.0;
    let (round, u) = ((t / EVERY) as u32, (t % EVERY) / 1.1);
    if u >= 1.0 {
        return;
    }
    let s = pen.place.unit();
    let (x, y) = pen.place.at(0.42 + 0.42 * random(round, 1), 0.12 + 0.16 * random(round, 2));
    for i in 0..26 {
        let back = i as f32 / 26.0;
        let along = (u * 190.0 - back * 62.0) * s;
        if along > 0.0 {
            let alpha = (1.0 - back) * (std::f32::consts::PI * u).sin();
            pen.disc((x - along, y + along * 0.42), (1.5 - back) * s, [255, 246, 226], alpha);
        }
    }
}

/// The three arcade games, on a grid of 20 x 22 blocks each, and the lava lamp.
fn games(pen: &mut Pen, t: f32) {
    let s = pen.place.unit();
    let block = pen.place.pic_w * 4.0 / 880.0;
    let mut put = |cab: usize, x: f32, y: f32, w: f32, h: f32, c: [u8; 3]| {
        let (ox, oy) = pen.place.at([472.0, 606.0, 740.0][cab] / 880.0, 377.0 / 740.0);
        let (x0, y0) = (ox + x * block, oy + y * block);
        let (x1, y1) = (x0 + w * block, y0 + h * block);
        pen.shape((x0, y0, x1, y1), c, |px, py| {
            let share = |v: f32, a: f32, b: f32| ((v + 0.5).min(b) - (v - 0.5).max(a)).clamp(0.0, 1.0);
            share(px, x0, x1) * share(py, y0, y1) * 0.92
        });
    };
    let bounce = |v: f32, max: f32| max - (v.rem_euclid(2.0 * max) - max).abs();

    // Little ghosts march from side to side above a ship that shoots.
    let step = bounce((t * 1.6).floor(), 4.0);
    for row in 0..3 {
        for col in 0..3 {
            let (x, y) = (2.0 + col as f32 * 5.0 + step, 2.0 + row as f32 * 4.0);
            let c = [[111, 232, 255], [255, 143, 192], [255, 210, 122]][row];
            put(0, x, y, 3.0, 2.0, c);
            let foot = if (t * 1.6) as u32 % 2 == 0 { 0.0 } else { 1.0 };
            put(0, x + foot, y + 2.0, 1.0, 1.0, c);
            put(0, x + 2.0 - foot, y + 2.0, 1.0, 1.0, c);
        }
    }
    let ship = 2.0 + bounce(t * 3.0, 13.0);
    put(0, ship, 19.0, 4.0, 1.0, [240, 244, 255]);
    put(0, ship + 1.5, 18.0, 1.0, 1.0, [240, 244, 255]);
    let shot = (t * 0.9) % 1.0;
    put(0, 2.0 + bounce((t - shot / 0.9) * 3.0, 13.0) + 1.5, 17.0 - shot * 4.0, 1.0, 1.5, [140, 247, 180]);

    // A ball between a wall of blocks and a paddle that always gets there.
    for row in 0..3 {
        for col in 0..4 {
            let c = [[255, 111, 143], [255, 176, 106], [255, 224, 138]][row];
            put(1, 1.0 + col as f32 * 4.6, 2.0 + row as f32 * 2.0, 4.0, 1.4, c);
        }
    }
    let ball = 1.0 + bounce(t * 7.0, 17.0);
    put(1, ball, 8.5 + bounce(t * 6.0, 9.0), 1.3, 1.3, [255, 255, 255]);
    put(1, (ball - 2.0).clamp(0.5, 14.5), 19.0, 5.0, 1.2, [111, 232, 255]);

    // A snake on its round, with the next bite waiting on the way.
    const LAP: i32 = 52;
    let cell = |i: i32| match i.rem_euclid(LAP) {
        i @ 0..=13 => (3 + i, 4),
        i @ 14..=25 => (16, 4 + i - 13),
        i @ 26..=39 => (16 - (i - 26), 17),
        i => (3, 17 - (i - 39)),
    };
    let head = (t * 6.0) as i32;
    let bite = cell(head.div_euclid(18) * 18 + 18);
    put(2, bite.0 as f32, bite.1 as f32, 1.0, 1.0, [255, 111, 143]);
    for i in 0..11 {
        let (x, y) = cell(head - i);
        put(2, x as f32, y as f32, 1.0, 1.0, if i == 0 { [232, 255, 214] } else { [140, 247, 180] });
    }

    for i in 0..4 {
        let u = 0.5 + 0.5 * (t * (0.22 + 0.07 * i as f32) + i as f32 * 1.9).sin();
        let at = pen.place.at((406.0 + 3.0 * (i as f32 * 2.4 + t * 0.2).sin()) / 880.0, (645.0 - 34.0 * u) / 740.0);
        pen.disc(at, (3.4 - 0.9 * u) * s * 0.8, [255, 236, 170], 0.85);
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
