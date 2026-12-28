//! Classic v2 procedural scenic backdrops (`effect_id` 1..=5).
//!
//! Uses cached dithered base layers + sparse animated overlays for low CPU.

use crate::render::{
    add_light, add_px, bake_water, bake_ridge_buf, bake_stars_buf, blend_px, draw_aa_streak_buf, draw_pine_line_buf,
    ellipse, fbm1, fbm2, fill_poly, hash_u32, lerp3, lerp4, put_dithered, soft_disc, unit,
};

const LAMP_LIGHT: (f32, f32, f32) = (255.0, 176.0, 84.0);

/// A small house with lit windows, standing on `at` (bottom center, in pixels).
pub(super) fn bake_cabin(base: &mut [u8], w: u32, h: u32, at: (f32, f32), roof: (f32, f32, f32)) {
    bake_house(base, w, h, at, unit(h), roof);
}

/// The same house at its own scale `s`.
pub(super) fn bake_house(base: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), s: f32, roof: (f32, f32, f32)) {
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    soft_disc(base, w, h, at(0.0, -10.0), 62.0 * s, LAMP_LIGHT, 0.20, true);
    fill_poly(base, w, h, &[at(13.0, -44.0), at(20.0, -44.0), at(20.0, -26.0), at(13.0, -26.0)], (30.0, 22.0, 28.0), 1.0);
    fill_poly(base, w, h, &[at(-28.0, -23.0), at(28.0, -23.0), at(28.0, 0.0), at(-28.0, 0.0)], (46.0, 29.0, 28.0), 1.0);
    fill_poly(base, w, h, &[at(-36.0, -21.0), at(-3.0, -44.0), at(3.0, -44.0), at(36.0, -21.0)], roof, 1.0);
    for dx in [-20.0, 8.0] {
        fill_poly(base, w, h, &[at(dx, -17.0), at(dx + 12.0, -17.0), at(dx + 12.0, -6.0), at(dx, -6.0)], (255.0, 204.0, 112.0), 1.0);
        fill_poly(base, w, h, &[at(dx + 5.4, -17.0), at(dx + 6.8, -17.0), at(dx + 6.8, -6.0), at(dx + 5.4, -6.0)], (96.0, 54.0, 32.0), 1.0);
        soft_disc(base, w, h, at(dx + 6.0, -11.0), 17.0 * s, LAMP_LIGHT, 0.32, true);
    }
}

/// Lamplight in the two windows wavering a little.
pub(super) fn overlay_windows(buf: &mut [u8], w: u32, h: u32, at: (f32, f32), time: f32) {
    overlay_house_windows(buf, w, h, at, unit(h), time);
}

pub(super) fn overlay_house_windows(buf: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), s: f32, time: f32) {
    for (i, dx) in [-14.0, 14.0].into_iter().enumerate() {
        let k = 0.10 + 0.05 * (time * 2.3 + i as f32 * 2.0).sin() * (time * 0.7 + i as f32).sin();
        soft_disc(buf, w, h, (x + dx * s, y - 11.0 * s), 13.0 * s, LAMP_LIGHT, k, true);
    }
}

/// Chimney smoke: a few soft puffs that rise, spread and lean with the air.
pub(super) fn overlay_smoke(buf: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), time: f32) {
    let s = unit(h);
    for i in 0..9 {
        let u = (time * 0.085 + i as f32 / 9.0).fract();
        let at = (
            x + (u * u * 42.0 + (u * 8.0 - time * 0.5 + i as f32).sin() * 5.0 * u) * s,
            y - u * 66.0 * s,
        );
        let a = 0.34 * (1.0 - u) * (u * 6.0).min(1.0);
        soft_disc(buf, w, h, at, (4.0 + u * 11.0) * s, (176.0, 188.0, 214.0), a, false);
    }
}

/// Where the snow cabin and the lighthouse lamp stand, as fractions of the picture.
const CABIN: (f32, f32) = (0.83, 0.868);
const LAMP: (f32, f32) = (0.87, 0.625);

fn spot(w: u32, h: u32, (x, y): (f32, f32)) -> (f32, f32) {
    (w as f32 * x, h as f32 * y)
}

fn bake_lighthouse(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (x, y) = spot(w, h, LAMP);
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    let (wf, hf) = (w as f32, h as f32);
    // Rocky headland the tower stands on.
    let foot = y + 62.0 * s;
    fill_poly(base, w, h, &[(wf * 0.68, hf * 0.91), (wf * 0.74, hf * 0.855), (x - 26.0 * s, foot + 7.0 * s), (x - 14.0 * s, foot), (x + 18.0 * s, foot - 2.0 * s), (wf * 0.95, foot + 12.0 * s), (wf, foot + 8.0 * s), (wf, hf * 0.91)], (8.0, 11.0, 23.0), 1.0);
    fill_poly(base, w, h, &[at(-11.0, 63.0), at(-6.5, 7.0), at(6.5, 7.0), at(11.0, 63.0)], (150.0, 156.0, 178.0), 1.0);
    // Shaded side and two red bands.
    fill_poly(base, w, h, &[at(1.0, 7.0), at(6.5, 7.0), at(11.0, 63.0), at(2.0, 63.0)], (84.0, 90.0, 118.0), 1.0);
    for (top, half) in [(20.0, 7.6), (42.0, 9.3)] {
        fill_poly(base, w, h, &[at(-half, top), at(half, top), at(half + 0.9, top + 9.0), at(-half - 0.9, top + 9.0)], (112.0, 46.0, 56.0), 1.0);
    }
    fill_poly(base, w, h, &[at(-9.0, 4.0), at(9.0, 4.0), at(9.0, 8.0), at(-9.0, 8.0)], (22.0, 24.0, 40.0), 1.0);
    soft_disc(base, w, h, at(0.0, -2.0), 30.0 * s, LAMP_LIGHT, 0.45, true);
    fill_poly(base, w, h, &[at(-5.0, -7.0), at(5.0, -7.0), at(5.0, 4.0), at(-5.0, 4.0)], (255.0, 222.0, 140.0), 1.0);
    fill_poly(base, w, h, &[at(-8.0, -7.0), at(0.0, -16.0), at(8.0, -7.0)], (22.0, 24.0, 40.0), 1.0);
    // Keeper's window.
    fill_poly(base, w, h, &[at(-4.0, 33.0), at(0.0, 33.0), at(0.0, 39.0), at(-4.0, 39.0)], (255.0, 196.0, 108.0), 1.0);
}

/// The lighthouse beam turning slowly: long when it points sideways, short when it faces us.
fn overlay_beam(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let s = unit(h);
    let (x, y) = spot(w, h, LAMP);
    let y = y - 2.0 * s;
    let turn = (time * 0.45).cos();
    let len = turn.abs() * w as f32 * 0.42;
    for i in (4.0 * s) as i32..len as i32 {
        let u = i as f32 / len;
        let half = (2.0 * s + i as f32 * 0.085).max(1.0);
        let k = (1.0 - u) * 0.22 * turn.abs().sqrt() / half;
        let px = (x + i as f32 * turn.signum()) as i32;
        for dy in -half as i32..=half as i32 {
            add_px(buf, w, h, px, y as i32 + dy, 255.0, 226.0, 170.0, k * (half - dy.abs() as f32));
        }
    }
    // The beam is foreshortened when it points at us, so the lamp swells instead of going out.
    let toward = (time * 0.45).sin().max(0.0).powi(4);
    soft_disc(buf, w, h, (x, y), (11.0 + 9.0 * toward) * s, (255.0, 236.0, 190.0), 0.30 + 0.35 * toward, true);
}

pub(super) fn bake_base(effect: u8, base: &mut [u8], w: u32, h: u32) {
    match effect {
        1 => bake_rain_base(base, w, h),
        2 => bake_snow_base(base, w, h),
        3 => bake_thunder_base(base, w, h),
        4 => bake_sunset_base(base, w, h),
        5 => bake_aurora_base(base, w, h),
        _ => {}
    }
}

/// The snow scene: flakes over a warm cabin with a smoking chimney.
pub(super) fn overlay_snow_scene(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let s = unit(h);
    let (x, y) = spot(w, h, CABIN);
    overlay_windows(buf, w, h, (x, y), time);
    overlay_smoke(buf, w, h, (x + 16.5 * s, y - 45.0 * s), time);
    overlay_snow(buf, w, h, time);
}

pub(super) fn overlay_storm_light(buf: &mut [u8], w: u32, h: u32, time: f32) {
    overlay_beam(buf, w, h, time);
}

pub(super) fn overlay_rain(buf: &mut [u8], w: u32, h: u32, time: f32, flash: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let planes: [(u32, f32, f32, f32); 3] = [
        (((w * h) / 7200).clamp(28, 96), 215.0, 12.0, 0.16),
        (((w * h) / 9600).clamp(22, 76), 318.0, 19.0, 0.27),
        (((w * h) / 14500).clamp(16, 52), 445.0, 27.0, 0.40),
    ];
    for (p_idx, &(count, speed, len, alpha)) in planes.iter().enumerate() {
        for i in 0..count {
            let hh = hash_u32(i.wrapping_mul(0x45D9_F3B) ^ ((p_idx as u32 + 1) * 0x9E37));
            let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
            let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
            let cy = (y0 + time * speed) % (h_f + len * 2.0) - len;
            let cx = (x0 + time * speed * 0.16).rem_euclid(w_f);
            let x1 = cx - len * 0.16;
            let y1 = cy - len;
            let a = (alpha + flash * 0.24).clamp(0.0, 0.74);
            draw_aa_streak_buf(buf, w, h, x1, y1, cx, cy, 178.0, 214.0, 252.0, a);
            if p_idx == 2 && cy > h_f * 0.86 && cy < h_f * 0.99 {
                let prog = ((cy - h_f * 0.86) / (h_f * 0.13)).clamp(0.0, 1.0);
                let rx = (3.0 + prog * 11.0) as i32;
                let ry = cy as i32;
                let xi = cx as i32;
                let ra = (1.0 - prog) * 0.26;
                for d in -rx..=rx {
                    let e = 1.0 - (d.abs() as f32 / (rx.max(1) as f32));
                    blend_px(buf, w, h, xi + d, ry, 185.0, 218.0, 252.0, ra * e);
                }
            }
        }
    }
}

pub(super) fn overlay_cloud_flash(buf: &mut [u8], w: u32, h: u32, bx: f32, intensity: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let cy = h_f * 0.20;
    let max_y = (h * 3 / 5).max(1);
    let rx = (w_f * 0.40).max(1.0);
    let ry = (h_f * 0.30).max(1.0);
    let x0 = (bx - rx).floor().max(0.0) as i32;
    let x1 = (bx + rx).ceil().min(w_f - 1.0) as i32;
    for y in 0..max_y as i32 {
        let dy = (y as f32 - cy) / ry;
        let dy2 = dy * dy;
        if dy2 > 1.0 {
            continue;
        }
        for x in x0..=x1 {
            let dx = (x as f32 - bx) / rx;
            let d2 = dx * dx + dy2;
            if d2 < 1.0 {
                let s = (-d2 * 3.4).exp() * intensity * 0.58;
                add_px(buf, w, h, x, y, 168.0, 202.0, 255.0, s);
            }
        }
    }
}

pub(super) fn overlay_forked_bolt(
    buf: &mut [u8],
    w: u32,
    h: u32,
    segs: &[(f32, f32, f32, f32, f32)],
    intensity: f32,
) {
    for &(x0, y0, x1, y1, width) in segs {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let steps = (len * 0.95).ceil() as i32;
        let core_a = intensity * width;
        let halo_r = if width > 0.7 { 4 } else { 2 };
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let px = x0 + dx * t;
            let py = y0 + dy * t;
            let ix = px.round() as i32;
            let iy = py.round() as i32;
            for oy in -halo_r..=halo_r {
                for ox in -halo_r..=halo_r {
                    let d2 = (ox * ox + oy * oy) as f32;
                    if d2 <= (halo_r * halo_r) as f32 {
                        let fall = (-d2 * 0.45).exp() * core_a * 0.22;
                        add_px(buf, w, h, ix + ox, iy + oy, 140.0, 192.0, 255.0, fall);
                    }
                }
            }
            add_px(buf, w, h, ix, iy, 248.0, 252.0, 255.0, core_a);
        }
    }
}

pub(super) fn overlay_snow(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let flakes = ((w * h) / 4800).clamp(52, 150);
    for i in 0..flakes {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0xA5A5);
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let depth = i % 3;
        let (speed, radius, alpha) = match depth {
            0 => (15.0, 1.15_f32, 0.30_f32),
            1 => (26.0, 2.05_f32, 0.48_f32),
            _ => (40.0, 3.30_f32, 0.65_f32),
        };
        let phase = i as f32 * 0.73;
        let y = (y0 + time * speed) % (h_f + 12.0) - 6.0;
        let sway = (time * (0.58 + depth as f32 * 0.24) + phase).sin() * (8.0 + depth as f32 * 6.5);
        let x = (x0 + sway).rem_euclid(w_f);
        let r_ceil = radius.ceil() as i32;
        let xi = x.floor() as i32;
        let yi = y.floor() as i32;
        for oy in -r_ceil..=r_ceil {
            for ox in -r_ceil..=r_ceil {
                let px = xi + ox;
                let py = yi + oy;
                let d = ((px as f32 - x).powi(2) + (py as f32 - y).powi(2)).sqrt();
                if d < radius {
                    let fall = (1.0 - d / radius).powf(1.6);
                    blend_px(buf, w, h, px, py, 236.0, 246.0, 255.0, alpha * fall);
                }
            }
        }
    }
}

pub(super) fn overlay_sunset(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w.max(1) as f32;
    let h_f = h.max(1) as f32;
    let start_y = (h_f * 0.77) as u32;
    let sun_x = 0.52_f32;
    for y in start_y..h {
        let wt = (y as f32 - start_y as f32) / ((h - start_y).max(1) as f32);
        let half_w = (0.04 + wt * 0.16) * w_f;
        let wave = (time * 1.45 + y as f32 * 0.28).sin() * (2.0 + wt * 9.0);
        let cx = sun_x * w_f + wave;
        let pulse = 0.85 + 0.15 * (time * 1.1 + y as f32 * 0.4).sin();
        let a = (1.0 - wt * 0.72) * 0.20 * pulse;
        let x0 = (cx - half_w).max(0.0) as i32;
        let x1 = (cx + half_w).min(w_f - 1.0) as i32;
        for x in x0..=x1 {
            let d = ((x as f32 - cx) / half_w.max(1.0)).abs();
            let s = (1.0 - d * d).max(0.0) * a;
            add_px(buf, w, h, x, y as i32, 255.0, 174.0, 108.0, s);
        }
    }

    // Distant drifting bird silhouettes crossing the warm horizon.
    for i in 0..4 {
        let speed = 10.0 + i as f32 * 2.2;
        let bx = ((i as f32 * 78.0) + time * speed).rem_euclid(w_f + 30.0) - 15.0;
        let by = h_f * (0.38 + (i as f32 * 0.045) + (time * 0.9 + i as f32).sin() * 0.008);
        let wing = (time * 5.2 + i as f32 * 1.7).sin() * 2.2;
        let ix = bx.round() as i32;
        let iy = by.round() as i32;
        blend_px(buf, w, h, ix, iy, 36.0, 18.0, 42.0, 0.72);
        blend_px(buf, w, h, ix - 2, iy - wing.round() as i32, 36.0, 18.0, 42.0, 0.65);
        blend_px(buf, w, h, ix - 1, iy - (wing * 0.5).round() as i32, 36.0, 18.0, 42.0, 0.70);
        blend_px(buf, w, h, ix + 1, iy - (wing * 0.5).round() as i32, 36.0, 18.0, 42.0, 0.70);
        blend_px(buf, w, h, ix + 2, iy - wing.round() as i32, 36.0, 18.0, 42.0, 0.65);
    }
}

pub(super) fn overlay_aurora_curtains(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w.max(1) as f32;
    let h_f = h.max(1) as f32;
    let drift = time * 0.26;
    let lake_y = (h_f * 0.76) as u32;
    // Light from the top to the bottom of a curtain, worked out once instead of per pixel.
    const STEPS: usize = 64;
    let curtain = |power: f32, fade: f32, strength: f32, color: fn(f32) -> (f32, f32, f32)| {
        std::array::from_fn::<[f32; 3], STEPS, _>(|i| {
            let v = i as f32 / (STEPS - 1) as f32;
            let s = (v * std::f32::consts::PI).sin().max(0.0).powf(power) * (1.0 - v * fade) * strength;
            let c = color(v);
            [c.0 * s, c.1 * s, c.2 * s]
        })
    };
    let green = curtain(0.75, 0.52, 0.62, |v| (34.0 + (1.0 - v) * 108.0, 122.0 + 114.0 * v, 242.0 - 84.0 * v));
    let violet = curtain(0.85, 0.62, 0.42, |_| (139.0, 92.0, 246.0));
    let mut draw = |x: u32, table: &[[f32; 3]; STEPS], base: f32, span: f32, fold: f32| {
        let start = (base * h_f).max(0.0) as u32;
        let end = ((base + span) * h_f).min(lake_y as f32) as u32;
        let step = STEPS as f32 / (span * h_f);
        for y in start..end {
            let c = table[(((y - start) as f32 * step) as usize).min(STEPS - 1)];
            let px = &mut buf[((y * w + x) * 4) as usize..][..3];
            for i in 0..3 {
                px[i] = px[i].saturating_add((c[i] * fold) as u8);
            }
        }
    };
    let mut lake = vec![[0.0f32; 3]; w as usize];
    for x in 0..w {
        let xf = x as f32 / w_f;
        let n1 = fbm1(xf * 3.1 + drift, 0x31, 3);
        let n2 = fbm1(xf * 2.4 - drift * 0.72, 0x73, 3);
        // Fine vertical rays, the detail that makes it read as an aurora.
        let rays = 0.62 + 0.62 * fbm1(xf * 46.0 + drift * 2.6, 0x5D, 2);
        let fold1 = (fbm1(xf * 8.6 + drift * 0.45, 0x91, 2) * 1.35 * rays).clamp(0.10, 1.0);
        let fold2 = (fbm1(xf * 7.0 - drift * 0.36, 0xB7, 2) * 1.15 * rays).clamp(0.08, 0.95);
        draw(x, &green, 0.16 + n1 * 0.29, 0.32, fold1);
        draw(x, &violet, 0.26 + n2 * 0.27, 0.24, fold2);
        let wave = ((time * 1.1 + xf * 18.0).sin() * 0.5 + 0.5) * 0.25 + 0.75;
        let s = fold1 * wave * 0.17;
        lake[x as usize] = [46.0 * s, 208.0 * s, 178.0 * s];
    }
    let rows = (0..h).map(|y| {
        let d = y.saturating_sub(lake_y) as f32 / (h - lake_y).max(1) as f32;
        if y < lake_y { 0.0 } else { (1.0 - d * 0.85) * (0.82 + 0.18 * (y as f32 * 0.9 + time * 1.6).sin()) }
    });
    add_light(buf, w, &lake, rows);
}

fn bake_rain_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = if t < 0.80 {
            lerp3(t / 0.80, (14.0, 26.0, 48.0), (28.0, 50.0, 82.0), (36.0, 62.0, 98.0))
        } else {
            lerp3((t - 0.80) / 0.20, (24.0, 42.0, 68.0), (16.0, 28.0, 48.0), (12.0, 20.0, 36.0))
        };
        for x in 0..w {
            let xf = x as f32 / w_f;
            let cloud = fbm2(xf * 3.8, t * 2.9, 0x101, 4);
            let mist = (cloud - 0.28).max(0.0) * (1.0 - (t - 0.44).abs() * 1.4).clamp(0.12, 1.0);
            // Soft bokeh glows reflecting off wet distant glass/avenue.
            let b1 = (-((xf - 0.22) * 4.2).powi(2) - ((t - 0.72) * 5.0).powi(2)).exp();
            let b2 = (-((xf - 0.68) * 3.6).powi(2) - ((t - 0.78) * 4.6).powi(2)).exp();
            let b3 = (-((xf - 0.84) * 5.4).powi(2) - ((t - 0.68) * 5.8).powi(2)).exp();
            let r = br + mist * 32.0 + b1 * 88.0 + b2 * 40.0 + b3 * 72.0;
            let g = bg + mist * 44.0 + b1 * 64.0 + b2 * 76.0 + b3 * 48.0;
            let b = bb + mist * 58.0 + b1 * 52.0 + b2 * 108.0 + b3 * 92.0;
            put_dithered(base, w, x, y, r, g, b);
        }
    }

    bake_city(base, w, h);
}

const SHORE: f32 = 0.84;
const WARM: (f32, f32, f32) = (255.0, 194.0, 108.0);

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> [(f32, f32); 4] {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// Visits a row of houses as (left, top, width, hash); sized by the picture so thumbnails match.
fn city_row(w: u32, h: u32, seed: u32, low: f32, vary: f32, mut visit: impl FnMut(f32, f32, f32, u32)) {
    let (w_f, h_f) = (w as f32, h as f32);
    let (mut x, mut i) = (-0.02 * w_f, 0u32);
    while x < w_f {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ seed);
        let width = w_f * (0.065 + (hh & 0xFF) as f32 / 255.0 * 0.065);
        // Taller toward the right edge, where no panel covers it.
        let rise = ((x / w_f - 0.6).max(0.0)) * 0.14;
        let top = h_f * (SHORE - low - ((hh >> 8) & 0xFF) as f32 / 255.0 * vary - rise);
        visit(x.floor(), top.floor(), width.ceil(), hh);
        x += width;
        i += 1;
    }
}

/// Visits every window of the near houses with its own hash.
fn city_windows(w: u32, h: u32, mut visit: impl FnMut([(f32, f32); 4], u32)) {
    let s = unit(h);
    city_row(w, h, 0x517C, 0.045, 0.085, |x, top, width, hh| {
        let cols = ((width - 6.0 * s) / (10.0 * s)).floor().max(1.0);
        let left = x + (width - cols * 10.0 * s) * 0.5 + 3.0 * s;
        let (mut y, mut row) = (top + 8.0 * s, 0u32);
        while y < h as f32 * SHORE - 10.0 * s {
            for col in 0..cols as u32 {
                let wx = left + col as f32 * 10.0 * s;
                visit(rect(wx, y, wx + 4.0 * s, y + 6.0 * s), hash_u32(hh ^ (row * 31 + col + 1).wrapping_mul(0x85EB_CA6B)));
            }
            y += 13.0 * s;
            row += 1;
        }
    });
}

fn bake_city(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let shore = h_f * SHORE;
    // Hazy far blocks give depth behind the near houses.
    city_row(w, h, 0x2B1D, 0.10, 0.10, |x, top, width, hh| {
        fill_poly(base, w, h, &rect(x, top, x + width * 0.82, shore), (32.0, 49.0, 80.0), 1.0);
        if hh >> 30 == 0 {
            fill_poly(base, w, h, &rect(x + width * 0.4, top - 14.0 * s, x + width * 0.4 + 1.5 * s, top), (32.0, 49.0, 80.0), 1.0);
        }
    });
    city_row(w, h, 0x517C, 0.045, 0.085, |x, top, width, hh| {
        let wall = [(24.0, 24.0, 42.0), (30.0, 25.0, 40.0), (19.0, 26.0, 44.0)][(hh >> 16) as usize % 3];
        let roof = (12.0, 15.0, 28.0);
        fill_poly(base, w, h, &rect(x, top, x + width, shore), wall, 1.0);
        match (hh >> 20) % 4 {
            0 | 1 => fill_poly(base, w, h, &[(x - 2.0 * s, top + s), (x + width * 0.5, top - width * 0.3), (x + width + 2.0 * s, top + s)], roof, 1.0),
            2 => {
                fill_poly(base, w, h, &rect(x, top - 3.0 * s, x + width, top + s), roof, 1.0);
                fill_poly(base, w, h, &rect(x + width * 0.62, top - 12.0 * s, x + width * 0.78, top), roof, 1.0);
            }
            _ => {
                let cx = x + width * 0.45;
                fill_poly(base, w, h, &rect(cx - 7.0 * s, top - 17.0 * s, cx + 7.0 * s, top - 6.0 * s), roof, 1.0);
                fill_poly(base, w, h, &[(cx - 8.0 * s, top - 17.0 * s), (cx, top - 23.0 * s), (cx + 8.0 * s, top - 17.0 * s)], roof, 1.0);
                for dx in [-6.0, 4.5] {
                    fill_poly(base, w, h, &rect(cx + dx * s, top - 6.0 * s, cx + (dx + 1.5) * s, top), roof, 1.0);
                }
            }
        }
    });
    city_windows(w, h, |pane, hh| {
        // One in eleven is left dark here for the overlay to switch.
        let lit = hh % 11 != 0 && hh % 3 == 1;
        fill_poly(base, w, h, &pane, if lit { WARM } else { (11.0, 15.0, 29.0) }, if lit { 0.85 } else { 0.7 });
    });
    fill_poly(base, w, h, &rect(0.0, shore - 3.0 * s, w_f, shore), (8.0, 11.0, 22.0), 1.0);
    for x in LAMPS {
        let (x, y) = (w_f * x, shore - 26.0 * s);
        soft_disc(base, w, h, (x, y), 34.0 * s, LAMP_LIGHT, 0.42, true);
        fill_poly(base, w, h, &rect(x - s, y, x + s, shore), (10.0, 12.0, 22.0), 1.0);
        soft_disc(base, w, h, (x, y), 4.5 * s, (255.0, 226.0, 160.0), 1.0, true);
    }
    bake_water(base, w, h, SHORE, (10.0, 17.0, 32.0), 0.62);
    // Broken golden smears under each lamp on the wet quay.
    for (i, x) in LAMPS.into_iter().enumerate() {
        for k in 0..16u32 {
            let hh = hash_u32(k.wrapping_mul(0x27D4_EB2D) ^ (i as u32 + 9));
            let u = k as f32 / 16.0;
            let cx = w_f * x + ((hh & 0xFF) as f32 / 255.0 - 0.5) * 7.0 * s;
            let cy = shore + (6.0 + u * 50.0) * s;
            let half = (3.0 + ((hh >> 8) & 0xFF) as f32 / 255.0 * 7.0) * s;
            fill_poly(base, w, h, &ellipse((cx, cy), half, 1.2 * s), LAMP_LIGHT, 0.45 * (1.0 - u));
        }
    }
}

const LAMPS: [f32; 3] = [0.60, 0.79, 0.955];

/// A few windows slowly coming on and going dark, each on its own uneven clock.
pub(super) fn overlay_city_lights(buf: &mut [u8], w: u32, h: u32, time: f32) {
    city_windows(w, h, |pane, hh| {
        if hh % 11 == 0 {
            let on = ((fbm1(time * 0.09 + (hh % 977) as f32, hh, 1) - 0.5) * 7.0).clamp(0.0, 1.0);
            if on > 0.0 {
                fill_poly(buf, w, h, &pane, WARM, 0.85 * on);
            }
        }
    });
}

fn bake_thunder_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (14.0, 18.0, 36.0), (34.0, 42.0, 74.0), (18.0, 24.0, 48.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            let c1 = fbm2(xf * 3.2 + 0.5, t * 2.4, 0x707, 4);
            let c2 = fbm2(xf * 6.5 - 0.8, t * 4.2, 0x919, 3);
            let rim = (c1 - 0.30).max(0.0) * (1.15 - t * 0.45);
            let anvil = (c2 - 0.44).max(0.0) * (1.0 - t * 0.7).max(0.0) * 1.4;
            let glow = (-((xf - 0.54) * 2.3).powi(2) - ((t - 0.36) * 2.6).powi(2)).exp() * 52.0;
            put_dithered(
                base,
                w,
                x,
                y,
                br + rim * 42.0 + anvil * 46.0 + glow * 0.70,
                bg + rim * 50.0 + anvil * 54.0 + glow * 0.80,
                bb + rim * 76.0 + anvil * 80.0 + glow * 1.15,
            );
        }
    }
    bake_ridge_buf(base, w, h, 0.83, 0.12, 0x44, 4.8, (18.0, 24.0, 44.0), 0.34);
    bake_ridge_buf(base, w, h, 0.90, 0.08, 0x51, 6.2, (11.0, 15.0, 30.0), 0.18);
    bake_lighthouse(base, w, h);
    bake_water(base, w, h, 0.91, (14.0, 20.0, 40.0), 0.60);
}

fn bake_snow_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let moon_x = 0.74_f32;
    let moon_y = 0.24_f32;
    let aspect = w_f / h_f;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (14.0, 26.0, 56.0), (34.0, 58.0, 102.0), (60.0, 92.0, 140.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - moon_x) * aspect;
            let dy = t - moon_y;
            let d2 = dx * dx + dy * dy;
            let halo = (-d2 * 3.5).exp() * 68.0 + (-d2 * 34.0).exp() * 115.0;
            let disc = (1.0 - (d2.sqrt() / 0.048)).clamp(0.0, 1.0);
            let moon = disc * disc * 126.0;
            // Delicate faint cold aurora wisp high in the winter sky.
            let wisp = (-((t - 0.22 - (xf * 4.2).sin() * 0.06) * 7.5).powi(2)).exp()
                * (fbm1(xf * 5.0, 0x3A2, 2) * 0.9);
            put_dithered(
                base,
                w,
                x,
                y,
                br + halo * 0.74 + moon + wisp * 18.0,
                bg + halo * 0.86 + moon + wisp * 42.0,
                bb + halo + moon + wisp * 48.0,
            );
        }
    }
    bake_stars_buf(base, w, h, 0x5A17, 0.54, 3400, 0.88);
    bake_ridge_buf(base, w, h, 0.78, 0.16, 0x66, 3.8, (54.0, 84.0, 126.0), 0.34);
    bake_ridge_buf(base, w, h, 0.86, 0.11, 0x77, 5.6, (34.0, 56.0, 94.0), 0.22);
    draw_pine_line_buf(base, w, h, 0.87, 0x89, (18.0, 32.0, 58.0));
    let at = spot(w, h, CABIN);
    // Snow bank under the cabin and its snowy roof.
    let point = |dx: f32, dy: f32| (at.0 + dx * unit(h), at.1 + dy * unit(h));
    let drift = [point(-96.0, 17.0), point(-70.0, 8.0), point(-48.0, 4.0), point(-30.0, -1.0), point(24.0, -1.0), point(46.0, 2.0), point(62.0, -2.0), (w as f32, at.1 - 3.0 * unit(h)), (w as f32, at.1 + 17.0 * unit(h))];
    fill_poly(base, w, h, &drift, (86.0, 114.0, 160.0), 1.0);
    bake_cabin(base, w, h, at, (176.0, 196.0, 226.0));
    fill_poly(base, w, h, &[point(12.0, -46.0), point(21.0, -46.0), point(21.0, -43.0), point(12.0, -43.0)], (196.0, 212.0, 238.0), 1.0);
    bake_water(base, w, h, 0.89, (34.0, 58.0, 98.0), 0.62);
}

fn bake_sunset_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let sun_x = 0.52_f32;
    let sun_y = 0.62_f32;
    let aspect = w_f / h_f;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = if t < 0.72 {
            lerp4(
                t / 0.72,
                (22.0, 22.0, 62.0),
                (92.0, 44.0, 114.0),
                (204.0, 86.0, 114.0),
                (252.0, 160.0, 92.0),
            )
        } else {
            let wt = (t - 0.72) / 0.28;
            lerp3(wt, (158.0, 76.0, 96.0), (76.0, 42.0, 78.0), (34.0, 24.0, 54.0))
        };
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - sun_x) * aspect;
            let dy = t - sun_y;
            let d2 = dx * dx + dy * dy;
            let sun_glow = (-d2 * 3.6).exp() * 88.0 + (-d2 * 40.0).exp() * 135.0;
            let disc = (1.0 - (d2.sqrt() / 0.055)).clamp(0.0, 1.0);
            let mut r = br + sun_glow * 1.06 + disc * 110.0;
            let mut g = bg + sun_glow * 0.66 + disc * 85.0;
            let mut b = bb + sun_glow * 0.34 + disc * 40.0;

            if t < 0.70 {
                let c = fbm2(xf * 4.8 + 1.2, t * 6.8, 0x909, 4);
                let cloud_band = (1.0 - (t - 0.40).abs() * 2.5).clamp(0.0, 1.0);
                let lit = (c - 0.40).max(0.0) * 2.1 * cloud_band;
                let rim = (-((xf - sun_x) * 2.0).powi(2)).exp();
                r += lit * (74.0 + rim * 78.0);
                g += lit * (36.0 + rim * 46.0);
                b += lit * (36.0 + rim * 18.0);
            } else {
                let water_glow = (-((xf - sun_x) * 3.2).powi(2)).exp()
                    * (1.0 - (t - 0.72) / 0.28 * 0.52);
                r += water_glow * 132.0;
                g += water_glow * 68.0;
                b += water_glow * 36.0;
            }
            put_dithered(base, w, x, y, r, g, b);
        }
    }
    bake_stars_buf(base, w, h, 0xA9E1, 0.30, 4400, 0.72);
    bake_ridge_buf(base, w, h, 0.73, 0.11, 0x88, 3.6, (54.0, 28.0, 62.0), 0.36);
    bake_ridge_buf(base, w, h, 0.75, 0.05, 0x9B, 6.4, (36.0, 18.0, 42.0), 0.14);
    bake_water(base, w, h, 0.765, (30.0, 18.0, 48.0), 0.72);
}

fn bake_aurora_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = if t < 0.74 {
            lerp3(t / 0.74, (8.0, 20.0, 42.0), (14.0, 50.0, 74.0), (22.0, 76.0, 98.0))
        } else {
            lerp3((t - 0.74) / 0.26, (22.0, 74.0, 94.0), (14.0, 46.0, 68.0), (9.0, 26.0, 46.0))
        };
        for x in 0..w {
            let xf = x as f32 / w_f;
            let ribbon = (-((t - 0.35 - (xf * 5.0).sin() * 0.08) * 4.4).powi(2)).exp();
            let mirror = if t >= 0.74 {
                (-((xf - 0.52) * 2.6).powi(2)).exp() * 0.68
            } else {
                0.0
            };
            put_dithered(
                base,
                w,
                x,
                y,
                br + ribbon * 28.0 + mirror * 22.0,
                bg + ribbon * 98.0 + mirror * 68.0,
                bb + ribbon * 88.0 + mirror * 62.0,
            );
        }
    }
    bake_stars_buf(base, w, h, 0xC107, 0.54, 2600, 0.96);
    bake_ridge_buf(base, w, h, 0.74, 0.13, 0xAA, 4.1, (14.0, 32.0, 50.0), 0.28);
    draw_pine_line_buf(base, w, h, 0.76, 0xBC, (8.0, 18.0, 32.0));
    bake_water(base, w, h, 0.76, (6.0, 20.0, 36.0), 0.62);
}
