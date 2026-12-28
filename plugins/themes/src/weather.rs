//! Weather (`effect_id` 6..=12) and Ambient (`effect_id` 19..=21) procedural backdrops.

use crate::render::{
    add_light, add_px, bake_water, blend_disc, bake_ridge_buf, bake_stars_buf, blend_px, draw_aa_streak_buf, draw_pine_line_buf,
    ellipse, fbm1, fbm2, fill_poly, fireflies, hash_u32, lerp3, lerp4, put_dithered, soft_disc, unit,
};
use crate::scenic::{bake_cabin, bake_house, overlay_house_windows, overlay_smoke, overlay_windows};

pub(super) fn bake_base(effect: u8, base: &mut [u8], w: u32, h: u32) {
    match effect {
        6 => bake_monsoon_base(base, w, h),
        7 => bake_golden_fog_base(base, w, h),
        8 => bake_sakura_breeze_base(base, w, h),
        9 => bake_autumn_wind_base(base, w, h),
        10 => bake_blizzard_base(base, w, h),
        11 => bake_starfield_base(base, w, h),
        12 => bake_desert_dusk_base(base, w, h),
        19 => bake_cyber_neon_base(base, w, h),
        20 => bake_lofi_hearth_base(base, w, h),
        21 => bake_abyssal_base(base, w, h),
        _ => {}
    }
}

pub(super) fn overlay(effect: u8, buf: &mut [u8], w: u32, h: u32, time: f32) {
    match effect {
        6 => overlay_monsoon(buf, w, h, time),
        7 => overlay_golden_fog(buf, w, h, time),
        8 => overlay_sakura_breeze(buf, w, h, time),
        9 => overlay_autumn_wind(buf, w, h, time),
        10 => overlay_blizzard(buf, w, h, time),
        11 => overlay_starfield(buf, w, h, time),
        12 => overlay_desert_dusk(buf, w, h, time),
        19 => overlay_cyber_neon(buf, w, h, time),
        20 => overlay_lofi_hearth(buf, w, h, time),
        21 => overlay_abyssal(buf, w, h, time),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// 6: Monsoon
// ---------------------------------------------------------------------------

fn bake_monsoon_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (10.0, 28.0, 38.0), (22.0, 56.0, 68.0), (14.0, 36.0, 46.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            let c = fbm2(xf * 3.6 + 0.3, t * 2.5, 0x606, 4);
            let bank = (c - 0.30).max(0.0) * (1.2 - t * 0.5).max(0.0);
            let horizon_glow = (-((t - 0.56) * 4.5).powi(2)).exp() * 34.0;
            put_dithered(
                base,
                w,
                x,
                y,
                br + bank * 26.0 + horizon_glow * 0.55,
                bg + bank * 46.0 + horizon_glow * 0.95,
                bb + bank * 54.0 + horizon_glow * 1.05,
            );
        }
    }
    bake_ridge_buf(base, w, h, 0.76, 0.14, 0x611, 3.2, (16.0, 42.0, 50.0), 0.45);
    bake_ridge_buf(base, w, h, 0.87, 0.09, 0x622, 4.9, (10.0, 26.0, 34.0), 0.24);
    // A lamp-lit house on stilts above the flooded paddy, between leaning palms.
    let s = unit(h);
    let (x, y) = (w_f * HOUSE.0, h_f * HOUSE.1);
    let wood = (8.0, 17.0, 22.0);
    for dx in [-30.0_f32, -10.0, 10.0, 30.0] {
        let x = x + dx * s;
        fill_poly(base, w, h, &[(x - 1.8 * s, y), (x + 1.8 * s, y), (x + 1.8 * s, h_f * 0.88), (x - 1.8 * s, h_f * 0.88)], wood, 1.0);
    }
    bake_cabin(base, w, h, (x, y), (20.0, 30.0, 34.0));
    fill_poly(base, w, h, &[(x - 40.0 * s, y - 1.0 * s), (x + 40.0 * s, y - 1.0 * s), (x + 40.0 * s, y + 3.0 * s), (x - 40.0 * s, y + 3.0 * s)], wood, 1.0);
    bake_palm(base, w, h, (w_f * 0.965, h_f * 0.90), (-14.0 * s, -170.0 * s), 0x61);
    bake_palm(base, w, h, (w_f * 0.925, h_f * 0.90), (-42.0 * s, -112.0 * s), 0x62);
    bake_palm(base, w, h, (w_f * 0.05, h_f * 0.90), (22.0 * s, -130.0 * s), 0x63);
    bake_water(base, w, h, 0.875, (14.0, 40.0, 50.0), 0.80);
}

const HOUSE: (f32, f32) = (0.79, 0.825);

/// A palm whose trunk bows from `foot` to `foot + lean`, crowned with drooping fronds.
fn bake_palm(base: &mut [u8], w: u32, h: u32, foot: (f32, f32), lean: (f32, f32), seed: u32) {
    const LEAF: (f32, f32, f32) = (6.0, 22.0, 25.0);
    let s = unit(h);
    for i in 0..=120 {
        let u = i as f32 / 120.0;
        blend_disc(base, w, h, (foot.0 + lean.0 * u * u, foot.1 + lean.1 * u), (4.2 - u * 2.2) * s, LEAF, 1.0);
    }
    let top = (foot.0 + lean.0, foot.1 + lean.1);
    for (k, angle) in [-3.05_f32, -2.45, -1.85, -1.2, -0.55, 0.05].into_iter().enumerate() {
        let hh = hash_u32(seed.wrapping_mul(0x9E37_79B9) ^ k as u32);
        let len = (44.0 + (hh % 24) as f32) * s;
        let point = |u: f32| (top.0 + angle.cos() * len * u, top.1 + angle.sin() * len * u * 0.7 + u * u * len * 0.6);
        for i in 0..36 {
            let u = i as f32 / 36.0;
            let (a, b) = (point(u), point(u + 0.09));
            let leaflet = (1.0 - u * 0.7) * 17.0 * s;
            fill_poly(base, w, h, &[a, b, (a.0 + angle.cos() * 5.0 * s, a.1 + leaflet)], LEAF, 0.96);
            blend_disc(base, w, h, a, 1.3 * s, LEAF, 1.0);
        }
    }
}

fn overlay_monsoon(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Occasional distant sheet flash across monsoon clouds.
    let cycle = (time * 0.32).rem_euclid(4.8);
    let flash = if cycle < 0.22 {
        (1.0 - cycle / 0.22).powi(2) * 0.35
    } else if cycle > 0.30 && cycle < 0.46 {
        (1.0 - (cycle - 0.30) / 0.16).powi(2) * 0.22
    } else {
        0.0
    };
    if flash > 0.01 {
        let max_y = (h * 2 / 3) as i32;
        for y in 0..max_y {
            let fy = 1.0 - y as f32 / max_y.max(1) as f32;
            for x in 0..w as i32 {
                add_px(buf, w, h, x, y, 110.0, 220.0, 238.0, flash * fy * 0.45);
            }
        }
    }
    // Heavy dense slanted sheets of rain.
    let count = ((w * h) / 4800).clamp(42, 130);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x3C6E_F372) ^ 0x606);
        let depth = i % 3;
        let (speed, len, alpha) = match depth {
            0 => (320.0, 16.0, 0.18),
            1 => (440.0, 24.0, 0.28),
            _ => (560.0, 32.0, 0.40),
        };
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let cy = (y0 + time * speed) % (h_f + len * 2.0) - len;
        let cx = (x0 + time * speed * 0.26).rem_euclid(w_f);
        draw_aa_streak_buf(
            buf,
            w,
            h,
            cx - len * 0.26,
            cy - len,
            cx,
            cy,
            148.0,
            224.0,
            238.0,
            (alpha + flash * 0.4).min(0.75),
        );
    }
    // Drifting low mist band.
    let mist: Vec<[f32; 3]> = (0..w)
        .map(|x| {
            let n = fbm1(x as f32 / w_f * 4.0 + time * 0.18, 0x660, 2);
            let s = (n - 0.30).max(0.0) * 0.55;
            [96.0 * s, 150.0 * s, 160.0 * s]
        })
        .collect();
    let rows = (0..h).map(|y| {
        let v = ((y as f32 / h_f - 0.72) / 0.28).max(0.0);
        (v * std::f32::consts::PI).sin().max(0.0) * 0.7
    });
    add_light(buf, w, &mist, rows);
    let s = unit(h);
    overlay_windows(buf, w, h, (w_f * HOUSE.0, (h - 1) as f32 * HOUSE.1), time);
    // Rings where drops land on the flooded field, each at a new spot every time.
    for i in 0..16u32 {
        let t = time * (0.8 + (i % 4) as f32 * 0.13) + i as f32 * 0.37;
        let u = t.fract();
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ (t as u32).wrapping_mul(0x85EB_CA6B));
        let at = (
            (hh & 0xFFFF) as f32 / 65535.0 * w_f,
            h_f * (0.91 + ((hh >> 16) & 0xFF) as f32 / 255.0 * 0.085),
        );
        let r = (2.0 + u * 11.0) * s;
        for p in ellipse(at, r, r * 0.28) {
            add_px(buf, w, h, p.0 as i32, p.1 as i32, 130.0, 196.0, 208.0, (1.0 - u) * 0.34);
        }
    }
}

// ---------------------------------------------------------------------------
// 7: Golden Fog
// ---------------------------------------------------------------------------

fn bake_golden_fog_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp4(
            t,
            (28.0, 26.0, 32.0),
            (72.0, 56.0, 42.0),
            (156.0, 114.0, 62.0),
            (62.0, 46.0, 34.0),
        );
        for x in 0..w {
            let xf = x as f32 / w_f;
            let glow = (-((xf - 0.72) * 2.1).powi(2) - ((t - 0.42) * 2.3).powi(2)).exp();
            // Soft diagonal crepuscular sunbeams slicing from upper right.
            let beam_u = xf * 0.85 + t * 0.45;
            let beam = ((beam_u * 14.0).sin() * 0.5 + 0.5).powi(3)
                * (1.0 - t * 0.55).max(0.0)
                * (-((xf - 0.65) * 1.9).powi(2)).exp();
            put_dithered(
                base,
                w,
                x,
                y,
                br + glow * 88.0 + beam * 54.0,
                bg + glow * 64.0 + beam * 40.0,
                bb + glow * 26.0 + beam * 18.0,
            );
        }
    }
    const MIST: (f32, f32, f32) = (232.0, 188.0, 126.0);
    bake_ridge_buf(base, w, h, 0.70, 0.14, 0x711, 3.0, (112.0, 82.0, 50.0), 0.56);
    bake_mist(base, w, h, 0.69, 0.055, MIST, 0.34, 0x751);
    bake_ridge_buf(base, w, h, 0.80, 0.11, 0x722, 4.2, (74.0, 54.0, 36.0), 0.42);
    bake_mist(base, w, h, 0.79, 0.055, MIST, 0.30, 0x762);
    bake_ridge_buf(base, w, h, 0.90, 0.08, 0x733, 5.5, (42.0, 32.0, 24.0), 0.24);
    bake_farm(base, w, h);
}

/// A still layer of mist lying between two ridges.
#[allow(clippy::too_many_arguments)]
fn bake_mist(base: &mut [u8], w: u32, h: u32, y_frac: f32, half_frac: f32, c: (f32, f32, f32), alpha: f32, seed: u32) {
    let h_f = h as f32;
    for x in 0..w {
        let n = fbm1(x as f32 / w as f32 * 4.0, seed, 3);
        let cy = (y_frac + (n - 0.5) * 0.07) * h_f;
        let half = (half_frac * h_f).max(1.0);
        for y in (cy - half) as i32..=(cy + half) as i32 {
            let fall = (1.0 - ((y as f32 - cy) / half).powi(2)).max(0.0);
            blend_px(base, w, h, x as i32, y, c.0, c.1, c.2, fall * fall * alpha * (0.4 + n));
        }
    }
}

const FARM: (f32, f32) = (0.77, 0.885);
const MILL: (f32, f32) = (0.905, 0.90);

/// A farmhouse, a windmill and a lone tree on the nearest knoll.
fn bake_farm(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let ground = (40.0, 29.0, 21.0);
    let dark = (30.0, 20.0, 17.0);
    fill_poly(base, w, h, &ellipse((w_f * 0.84, h_f * 1.01), w_f * 0.36, h_f * 0.135), ground, 1.0);
    let (mx, my) = (w_f * MILL.0, h_f * MILL.1);
    let at = |dx: f32, dy: f32| (mx + dx * s, my + dy * s);
    fill_poly(base, w, h, &[at(-15.0, 4.0), at(-8.0, -76.0), at(8.0, -76.0), at(15.0, 4.0)], (62.0, 40.0, 30.0), 1.0);
    fill_poly(base, w, h, &[at(-11.0, -75.0), at(0.0, -90.0), at(11.0, -75.0)], dark, 1.0);
    fill_poly(base, w, h, &[at(-3.0, -44.0), at(3.0, -44.0), at(3.0, -35.0), at(-3.0, -35.0)], (255.0, 196.0, 108.0), 0.9);
    let (tx, ty) = (w_f * 0.63, h_f * 0.915);
    fill_poly(base, w, h, &[(tx - 3.0 * s, ty), (tx - 1.5 * s, ty - 34.0 * s), (tx + 1.5 * s, ty - 34.0 * s), (tx + 3.0 * s, ty)], dark, 1.0);
    for i in 0..150u32 {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ 0x7733);
        let a = (hh & 0xFFFF) as f32 / 65535.0 * std::f32::consts::TAU;
        let d = (((hh >> 16) & 0xFF) as f32 / 255.0).sqrt();
        let p = (tx + a.cos() * d * 19.0 * s, ty - (50.0 - a.sin() * d * 24.0) * s);
        // The low sun catches the right side of the crown.
        let lit = (a.cos() * d).max(0.0);
        blend_disc(base, w, h, p, (3.0 + (hh >> 29) as f32 * 0.4) * s, (34.0 + lit * 62.0, 25.0 + lit * 36.0, 18.0 + lit * 10.0), 0.95);
    }
    bake_cabin(base, w, h, (w_f * FARM.0, h_f * FARM.1), (104.0, 54.0, 36.0));
}

/// Four slow sails and a small flock crossing the light.
fn overlay_farm(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let farm = (w_f * FARM.0, h_f * FARM.1);
    overlay_windows(buf, w, h, farm, time);
    overlay_smoke(buf, w, h, (farm.0 + 16.5 * s, farm.1 - 45.0 * s), time);
    let hub = (w_f * MILL.0, h_f * MILL.1 - 74.0 * s);
    for k in 0..4 {
        let (sin, cos) = (time * 0.32 + k as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        let at = |along: f32, side: f32| (hub.0 + (cos * along - sin * side) * s, hub.1 + (sin * along + cos * side) * s);
        fill_poly(buf, w, h, &[at(0.0, -1.2), at(46.0, -1.2), at(46.0, 1.2), at(0.0, 1.2)], (32.0, 21.0, 17.0), 1.0);
        fill_poly(buf, w, h, &[at(12.0, 1.0), at(45.0, 1.0), at(45.0, 10.0), at(12.0, 8.0)], (48.0, 32.0, 24.0), 0.85);
    }
    blend_disc(buf, w, h, hub, 2.6 * s, (26.0, 18.0, 15.0), 1.0);
    for i in 0..5 {
        let f = i as f32;
        let x = (w_f * (0.78 - f * 0.028) + time * 4.0 * s + (time * 0.5 + f * 2.0).sin() * 4.0 * s).rem_euclid(w_f * 1.2) - w_f * 0.1;
        let y = h_f * (0.17 + (f * 0.021) % 0.055) + (time * 0.7 + f * 1.9).sin() * 4.0 * s;
        let flap = (time * 3.2 + f * 1.3).sin() * 2.6 * s;
        for side in [-1.0, 1.0] {
            draw_aa_streak_buf(buf, w, h, x + side * 6.0 * s, y - flap, x, y, 44.0, 28.0, 22.0, 0.9);
        }
    }
}

fn overlay_golden_fog(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Translucent drifting golden mist ribbons.
    for band in 0..3 {
        let base_y = h_f * (0.52 + band as f32 * 0.14);
        let speed = 0.08 + band as f32 * 0.05;
        for x in (0..w).step_by(2) {
            let xf = x as f32 / w_f;
            let n = fbm1(xf * 3.5 + time * speed, 0x740 + band * 19, 2);
            let cy = base_y + (n - 0.5) * h_f * 0.08;
            let half = (h_f * (0.04 + n * 0.05)) as i32;
            for dy in -half..=half {
                let fall = 1.0 - (dy.abs() as f32 / half.max(1) as f32);
                let row = cy as i32 + dy;
                if row < 0 || row >= h as i32 {
                    continue;
                }
                // Two pixels blended in whole numbers: the ribbons cover most of the picture.
                let k = (fall * fall * 0.14 * 256.0) as u32;
                let start = (row as u32 * w + x) as usize * 4;
                let end = (start + 8).min((row as usize + 1) * w as usize * 4);
                for px in buf[start..end].chunks_exact_mut(4) {
                    for (c, t) in px.iter_mut().zip([244, 198, 124]) {
                        *c = ((*c as u32 * (256 - k) + t * k + 128) >> 8) as u8;
                    }
                }
            }
        }
    }
    // Floating sunlit dust motes.
    let motes = ((w * h) / 6200).clamp(24, 64);
    for i in 0..motes {
        let hh = hash_u32(i.wrapping_mul(0x7F4A_7C15) ^ 0x77);
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let x = (x0 + (time * 0.5 + i as f32 * 0.9).sin() * 14.0 + time * 4.5).rem_euclid(w_f);
        let y = (y0 - time * (3.5 + (i % 4) as f32 * 1.4)).rem_euclid(h_f);
        let tw = 0.45 + 0.55 * (time * 1.8 + i as f32 * 1.3).sin().abs();
        let ix = x as i32;
        let iy = y as i32;
        add_px(buf, w, h, ix, iy, 255.0, 224.0, 148.0, 0.52 * tw);
        add_px(buf, w, h, ix + 1, iy, 255.0, 210.0, 128.0, 0.24 * tw);
        add_px(buf, w, h, ix, iy + 1, 255.0, 210.0, 128.0, 0.24 * tw);
    }
    overlay_farm(buf, w, h, time);
}

// ---------------------------------------------------------------------------
// 8: Sakura Breeze
// ---------------------------------------------------------------------------

fn bake_sakura_breeze_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let aspect = w_f / h_f;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp4(
            t,
            (20.0, 22.0, 52.0),
            (58.0, 38.0, 78.0),
            (132.0, 74.0, 108.0),
            (46.0, 30.0, 58.0),
        );
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - 0.78) * aspect;
            let dy = t - 0.24;
            let d2 = dx * dx + dy * dy;
            let halo = (-d2 * 4.2).exp() * 48.0 + (-d2 * 48.0).exp() * 98.0;
            let disc = (1.0 - (d2.sqrt() / 0.042)).clamp(0.0, 1.0);
            let m = disc * disc * 112.0;
            put_dithered(
                base,
                w,
                x,
                y,
                br + halo * 0.96 + m,
                bg + halo * 0.78 + m * 0.94,
                bb + halo * 0.92 + m * 0.96,
            );
        }
    }
    bake_stars_buf(base, w, h, 0x8811, 0.42, 4200, 0.72);
    bake_ridge_buf(base, w, h, 0.78, 0.13, 0x882, 3.6, (58.0, 36.0, 62.0), 0.34);
    bake_ridge_buf(base, w, h, 0.88, 0.07, 0x883, 5.2, (34.0, 22.0, 40.0), 0.18);

    // Subtle warm lantern dots along the distant hillside.
    for &(lx, ly) in &[(0.18_f32, 0.86_f32), (0.31, 0.84), (0.64, 0.87), (0.81, 0.85)] {
        let cx = (lx * w_f) as i32;
        let cy = (ly * h_f) as i32;
        for oy in -6..=6 {
            for ox in -6..=6 {
                let d2 = (ox * ox + oy * oy) as f32;
                if d2 <= 36.0 {
                    let s = (-d2 * 0.14).exp() * 0.52;
                    add_px(base, w, h, cx + ox, cy + oy, 255.0, 178.0, 128.0, s);
                }
            }
        }
        add_px(base, w, h, cx, cy, 255.0, 232.0, 198.0, 0.9);
    }

    bake_blossom_branch(base, w, h);
}

/// Blossoming branch that reaches in from the top left.
fn bake_blossom_branch(base: &mut [u8], w: u32, h: u32) {
    const BARK: (f32, f32, f32) = (52.0, 28.0, 38.0);
    // Moonlight along the top of the wood keeps it readable against the night.
    const RIM: (f32, f32, f32) = (158.0, 106.0, 132.0);
    let (w_f, h_f) = (w as f32, h as f32);
    let unit = h_f / 370.0;
    let main = |u: f32| (w_f * (u * 0.46 - 0.02), h_f * (0.05 + u * 0.20 - (u * 3.1).sin() * 0.05));
    let mut tips = Vec::new();
    let mut wood = Vec::new();
    for i in 0..=220 {
        let u = i as f32 / 220.0;
        wood.push((main(u), (7.5 * (1.0 - u) + 1.3) * unit));
    }
    for (k, &(u0, dx, dy)) in [
        (0.22_f32, 0.10_f32, 0.15_f32), (0.38, 0.13, -0.10), (0.52, 0.09, 0.16), (0.70, 0.12, -0.08), (0.84, 0.07, 0.11), (1.0, 0.05, 0.03),
    ].iter().enumerate() {
        let (x0, y0) = main(u0);
        for i in 0..=90 {
            let v = i as f32 / 90.0;
            let at = (x0 + w_f * dx * v, y0 + h_f * (dy * v + (v * 3.0).sin() * 0.012));
            wood.push((at, (3.2 * (1.0 - v) + 0.8) * unit));
            if i % 30 == 23 {
                tips.push((at, k as u32 * 97 + i));
            }
        }
        tips.push(((x0 + w_f * dx, y0 + h_f * dy), k as u32 * 131));
    }
    for &(at, r) in &wood {
        blend_disc(base, w, h, (at.0, at.1 - r * 0.45), r * 0.8, RIM, 1.0);
        blend_disc(base, w, h, (at.0, at.1 + r * 0.1), r * 0.9, BARK, 1.0);
    }
    for (at, seed) in tips {
        for n in 0..7u32 {
            let hh = hash_u32(seed.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B));
            let off = |shift: u32| (((hh >> shift) & 0xFF) as f32 / 255.0 - 0.5) * 24.0 * unit;
            let c = (at.0 + off(0), at.1 + off(8));
            let color = [(214.0, 122.0, 168.0), (240.0, 160.0, 198.0), (255.0, 208.0, 228.0)][(n / 3).min(2) as usize];
            let r = (2.0 + ((hh >> 16) & 3) as f32 * 0.7) * unit;
            blend_disc(base, w, h, c, r, color, 0.88);
            blend_disc(base, w, h, c, r * 0.3, (255.0, 236.0, 214.0), 0.75);
        }
    }
}

fn overlay_sakura_breeze(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let petals = ((w * h) / 4800).clamp(36, 96);
    for i in 0..petals {
        let hh = hash_u32(i.wrapping_mul(0x85EB_CA6B) ^ 0x808);
        let depth = i % 3;
        let (speed_x, speed_y, size, alpha) = match depth {
            0 => (16.0, 18.0, 1.4_f32, 0.42),
            1 => (26.0, 28.0, 2.2_f32, 0.62),
            _ => (38.0, 40.0, 3.1_f32, 0.82),
        };
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let ph = i as f32 * 0.91;
        let y = (y0 + time * speed_y + (time * 1.4 + ph).sin() * 8.0).rem_euclid(h_f + 10.0) - 5.0;
        let x = (x0 + time * speed_x + (time * 1.1 + ph).cos() * 14.0).rem_euclid(w_f + 10.0) - 5.0;
        let ang = time * (1.8 + depth as f32 * 0.6) + ph;
        let cx = ang.cos();
        let sy = ang.sin();
        let (pr, pg, pb) = if (i & 1) == 0 {
            (252.0, 184.0, 214.0)
        } else {
            (255.0, 216.0, 232.0)
        };
        let s_int = size.ceil() as i32;
        for oy in -s_int..=s_int {
            for ox in -s_int..=s_int {
                let rx = ox as f32 * cx - oy as f32 * sy;
                let ry = ox as f32 * sy + oy as f32 * cx;
                let d = (rx / size).powi(2) + (ry / (size * 0.52)).powi(2);
                if d <= 1.0 {
                    blend_px(
                        buf,
                        w,
                        h,
                        x.round() as i32 + ox,
                        y.round() as i32 + oy,
                        pr,
                        pg,
                        pb,
                        alpha * (1.0 - d * 0.45),
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 9: Autumn Wind
// ---------------------------------------------------------------------------

fn bake_autumn_wind_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp4(
            t,
            (28.0, 32.0, 54.0),
            (78.0, 52.0, 62.0),
            (178.0, 96.0, 56.0),
            (58.0, 34.0, 28.0),
        );
        for x in 0..w {
            let xf = x as f32 / w_f;
            let c = fbm2(xf * 4.4, t * 5.2, 0x9091, 3);
            let cloud = (c - 0.38).max(0.0) * (1.0 - (t - 0.42).abs() * 2.1).clamp(0.0, 1.0);
            let glow = (-((xf - 0.34) * 2.5).powi(2) - ((t - 0.62) * 3.0).powi(2)).exp() * 64.0;
            put_dithered(
                base,
                w,
                x,
                y,
                br + cloud * 58.0 + glow,
                bg + cloud * 32.0 + glow * 0.56,
                bb + cloud * 18.0 + glow * 0.24,
            );
        }
    }
    bake_ridge_buf(base, w, h, 0.76, 0.13, 0x912, 3.6, (88.0, 46.0, 32.0), 0.36);
    bake_ridge_buf(base, w, h, 0.87, 0.08, 0x924, 5.2, (48.0, 26.0, 20.0), 0.18);
    bake_autumn_tree(base, w, h);
}

const LEAF_COLORS: [(f32, f32, f32); 4] = [(246.0, 136.0, 48.0), (216.0, 68.0, 46.0), (248.0, 182.0, 68.0), (182.0, 82.0, 42.0)];
const POST: (f32, f32) = (0.76, 0.915);

/// A big turning tree with a bench and a street lamp under it.
fn bake_autumn_tree(base: &mut [u8], w: u32, h: u32) {
    const BARK: (f32, f32, f32) = (34.0, 18.0, 18.0);
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let (tx, ty) = (w_f * 0.93, h_f * 0.93);
    let at = |dx: f32, dy: f32| (tx + dx * s, ty + dy * s);
    fill_poly(base, w, h, &[at(-17.0, 2.0), at(-7.0, -16.0), at(-5.0, -110.0), at(7.0, -112.0), at(10.0, -18.0), at(20.0, 2.0)], BARK, 1.0);
    for (dx, dy) in [(-62.0, -150.0), (-24.0, -188.0), (26.0, -172.0), (-72.0, -108.0)] {
        for i in 0..=60 {
            let u = i as f32 / 60.0;
            blend_disc(base, w, h, at(dx * u, -82.0 + (dy + 82.0) * u.sqrt()), (5.0 - u * 3.5) * s, BARK, 1.0);
        }
    }
    // Crown: loose clumps of small leaves, darker underneath and catching the low sun on top.
    for (c, &(cx, cy, r)) in [(-62.0, -146.0, 33.0), (-24.0, -188.0, 40.0), (24.0, -174.0, 42.0), (-74.0, -112.0, 23.0), (8.0, -134.0, 40.0), (-30.0, -144.0, 30.0)].iter().enumerate() {
        for i in 0..190u32 {
            let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ (c as u32 + 1).wrapping_mul(0x85EB_CA6B));
            let a = (hh & 0xFFFF) as f32 / 65535.0 * std::f32::consts::TAU;
            let d = (((hh >> 16) & 0xFF) as f32 / 255.0).sqrt() * r;
            let (dx, dy) = (a.cos() * d, a.sin() * d * 0.8);
            let light = (0.72 - dy / r * 0.38 - dx / r * 0.12).clamp(0.3, 1.05);
            let col = LEAF_COLORS[((hh >> 24) as usize + c) % 4];
            blend_disc(base, w, h, at(cx + dx, cy + dy), (2.4 + (hh >> 28) as f32 * 0.2) * s, (col.0 * light, col.1 * light, col.2 * light), 0.93);
        }
    }
    // Fallen leaves gathered under the tree.
    for i in 0..170u32 {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0x9A9A);
        let dx = ((hh & 0xFF) as f32 + ((hh >> 8) & 0xFF) as f32) / 510.0 - 0.6;
        let col = LEAF_COLORS[((hh >> 16) % 4) as usize];
        fill_poly(base, w, h, &ellipse((tx + dx * w_f * 0.42, ty + ((hh >> 20) & 0xF) as f32 * s), 3.6 * s, 1.5 * s), (col.0 * 0.62, col.1 * 0.62, col.2 * 0.62), 1.0);
    }
    let (px, py) = (w_f * POST.0, h_f * POST.1);
    let post = (24.0, 14.0, 18.0);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| [(px + x0 * s, py + y0 * s), (px + x1 * s, py + y0 * s), (px + x1 * s, py + y1 * s), (px + x0 * s, py + y1 * s)];
    soft_disc(base, w, h, (px, py - 68.0 * s), 58.0 * s, (255.0, 190.0, 96.0), 0.36, true);
    fill_poly(base, w, h, &ellipse((px, py + 2.0 * s), 40.0 * s, 7.0 * s), (255.0, 176.0, 90.0), 0.20);
    fill_poly(base, w, h, &rect(-1.8, -62.0, 1.8, 2.0), post, 1.0);
    fill_poly(base, w, h, &rect(-5.0, -75.0, 5.0, -62.0), (255.0, 224.0, 150.0), 1.0);
    fill_poly(base, w, h, &[(px - 8.0 * s, py - 74.0 * s), (px, py - 82.0 * s), (px + 8.0 * s, py - 74.0 * s)], post, 1.0);
    // Bench.
    for r in [rect(12.0, -17.0, 50.0, -13.0), rect(12.0, -10.0, 50.0, -7.0), rect(15.0, -10.0, 18.0, 2.0), rect(44.0, -10.0, 47.0, 2.0)] {
        fill_poly(base, w, h, &r, post, 1.0);
    }
}

/// One tumbling leaf.
fn draw_leaf(buf: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), size: f32, ang: f32, col: (f32, f32, f32)) {
    let (sin, cos) = ang.sin_cos();
    let r = size.ceil() as i32;
    for oy in -r..=r {
        for ox in -r..=r {
            let rx = ox as f32 * cos - oy as f32 * sin;
            let ry = ox as f32 * sin + oy as f32 * cos;
            let d = (rx / size).powi(2) + (ry / (size * 0.45)).powi(2);
            if d <= 1.0 {
                blend_px(buf, w, h, x as i32 + ox, y as i32 + oy, col.0, col.1, col.2, 0.85);
            }
        }
    }
}

fn overlay_autumn_wind(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Soft horizontal wind-gust wisps.
    for g in 0..5 {
        let gy = h_f * (0.24 + g as f32 * 0.14);
        let speed = 55.0 + g as f32 * 14.0;
        let gx = ((g as f32 * 83.0) + time * speed).rem_euclid(w_f + 120.0) - 60.0;
        for dx in 0..48 {
            let u = dx as f32 / 48.0;
            let wave = (u * 5.0 + time * 2.0 + g as f32).sin() * 3.0;
            let a = (u * std::f32::consts::PI).sin() * 0.11;
            blend_px(buf, w, h, gx as i32 + dx, gy as i32 + wave as i32, 245.0, 208.0, 172.0, a);
        }
    }
    // Tumbling amber/crimson/russet autumn leaves.
    let leaves = ((w * h) / 5200).clamp(32, 84);
    for i in 0..leaves {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0x909);
        let depth = i % 3;
        let (sx, sy, size) = match depth {
            0 => (34.0, 16.0, 1.8_f32),
            1 => (52.0, 24.0, 2.6_f32),
            _ => (74.0, 34.0, 3.5_f32),
        };
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let ph = i as f32 * 1.13;
        let x = (x0 + time * sx + (time * 1.8 + ph).sin() * 12.0).rem_euclid(w_f + 12.0) - 6.0;
        let y = (y0 + time * sy + (time * 1.3 + ph).cos() * 10.0).rem_euclid(h_f + 12.0) - 6.0;
        let ang = time * (2.2 + (i % 3) as f32) + ph;
        draw_leaf(buf, w, h, (x, y), size, ang, LEAF_COLORS[(i % 4) as usize]);
    }
    // Leaves letting go of the tree one by one and settling under it.
    let s = unit(h);
    for i in 0..11u32 {
        let t = time * 0.11 + i as f32 * 0.618;
        let u = t.fract();
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ (t as u32).wrapping_mul(0x85EB_CA6B));
        let from = (w_f * 0.93 - (hh & 0x7F) as f32 * s, h_f * 0.93 - (110.0 + ((hh >> 8) & 0x3F) as f32) * s);
        let at = (
            from.0 - u * 46.0 * s + (u * 11.0 + i as f32).sin() * 13.0 * s,
            from.1 + (h_f * 0.935 - from.1) * u,
        );
        draw_leaf(buf, w, h, at, 4.0 * s, (u * 11.0 + i as f32).cos() * 1.1, LEAF_COLORS[(hh >> 16) as usize % 4]);
    }
    let flicker = 0.10 + 0.04 * (time * 2.1).sin() * (time * 0.8).sin();
    soft_disc(buf, w, h, (w_f * POST.0, h_f * POST.1 - 68.0 * s), 20.0 * s, (255.0, 196.0, 100.0), flicker, true);
}

// ---------------------------------------------------------------------------
// 10: Blizzard
// ---------------------------------------------------------------------------

fn bake_blizzard_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (24.0, 38.0, 56.0), (54.0, 78.0, 102.0), (84.0, 112.0, 138.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            let haze = fbm2(xf * 3.0, t * 2.2, 0x1010, 3);
            put_dithered(
                base,
                w,
                x,
                y,
                br + haze * 36.0,
                bg + haze * 44.0,
                bb + haze * 52.0,
            );
        }
    }
    bake_ridge_buf(base, w, h, 0.72, 0.17, 0x1020, 2.6, (112.0, 138.0, 168.0), 0.50);
    draw_pine_line_buf(base, w, h, 0.79, 0x1030, (62.0, 84.0, 112.0));
    bake_mist(base, w, h, 0.78, 0.06, (132.0, 156.0, 184.0), 0.60, 0x1040);
    bake_ridge_buf(base, w, h, 0.86, 0.09, 0x1050, 4.0, (92.0, 116.0, 150.0), 0.28);
    bake_hut(base, w, h);
}

const HUT: (f32, f32) = (0.79, 0.915);
const HUT_SIZE: f32 = 1.5;

/// A snowed-in mountain hut with a lantern, between snow-loaded pines.
fn bake_hut(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let k = s * HUT_SIZE;
    let (x, y) = (w_f * HUT.0, h_f * HUT.1);
    let at = |dx: f32, dy: f32| (x + dx * k, y + dy * k);
    // Back pines first so the hut stands in front of them.
    for (px, py, tall) in [(0.57_f32, 0.90_f32, 56.0_f32), (0.885, 0.90, 112.0), (0.12, 0.93, 62.0)] {
        bake_snow_pine(base, w, h, (w_f * px, h_f * py), tall * s, (38.0, 58.0, 84.0));
    }
    bake_house(base, w, h, (x, y), k, (58.0, 52.0, 66.0));
    for dy in [-19.0, -14.0, -4.0] {
        fill_poly(base, w, h, &[at(-28.0, dy), at(28.0, dy), at(28.0, dy + 0.8), at(-28.0, dy + 0.8)], (24.0, 16.0, 20.0), 0.35);
    }
    // Deep snow on the roof and chimney, sagging over the eaves.
    fill_poly(base, w, h, &[at(-38.0, -22.0), at(-20.0, -37.0), at(-4.0, -48.0), at(4.0, -48.0), at(21.0, -37.0), at(38.0, -22.0), at(33.0, -21.0), at(22.0, -28.0), at(10.0, -35.0), at(0.0, -40.0), at(-12.0, -32.0), at(-24.0, -26.0), at(-33.0, -20.0)], (192.0, 208.0, 232.0), 1.0);
    fill_poly(base, w, h, &ellipse(at(16.5, -44.0), 5.5 * k, 2.2 * k), (192.0, 208.0, 232.0), 1.0);
    let drift = [(w_f * 0.45, h_f), (w_f * 0.58, h_f * 0.945), at(-44.0, -2.0), at(-20.0, 1.0), at(16.0, -1.0), at(36.0, -3.0), (w_f, h_f * 0.895), (w_f, h_f)];
    fill_poly(base, w, h, &drift, (112.0, 136.0, 170.0), 1.0);
    soft_disc(base, w, h, at(-4.0, 6.0), 34.0 * k, (255.0, 170.0, 86.0), 0.16, true);
    let (lx, ly) = (x - 52.0 * k, y - 20.0 * k);
    fill_poly(base, w, h, &[(lx - 1.2 * k, ly), (lx + 1.2 * k, ly), (lx + 1.2 * k, y + 4.0 * k), (lx - 1.2 * k, y + 4.0 * k)], (22.0, 24.0, 36.0), 1.0);
    soft_disc(base, w, h, (lx, ly), 26.0 * k, (255.0, 168.0, 78.0), 0.45, true);
    fill_poly(base, w, h, &ellipse((lx, ly), 2.6 * k, 3.6 * k), (255.0, 222.0, 146.0), 1.0);
    for (px, py, tall) in [(0.99_f32, 0.97_f32, 156.0_f32), (0.035, 0.99, 112.0)] {
        bake_snow_pine(base, w, h, (w_f * px, h_f * py), tall * s, (16.0, 30.0, 50.0));
    }
}

/// A pine in tiers, each with snow lying on its boughs.
fn bake_snow_pine(base: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), tall: f32, green: (f32, f32, f32)) {
    for tier in (0..6).rev() {
        let k = tier as f32 / 6.0;
        let top = y - tall * (1.0 - k * 0.78);
        let (half, drop) = (tall * (0.07 + k * 0.19), tall * 0.27);
        fill_poly(base, w, h, &[(x, top), (x + half, top + drop), (x - half, top + drop)], green, 1.0);
        fill_poly(base, w, h, &[(x, top), (x + half * 0.72, top + drop * 0.72), (x + half * 0.3, top + drop * 0.55), (x, top + drop * 0.70), (x - half * 0.35, top + drop * 0.52), (x - half * 0.72, top + drop * 0.72)], (150.0, 172.0, 204.0), 0.66);
    }
}

fn overlay_blizzard(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Fast horizontal snow squall streaks.
    let flakes = ((w * h) / 3400).clamp(64, 180);
    for i in 0..flakes {
        let hh = hash_u32(i.wrapping_mul(0x45D9_F3B) ^ 0xB112);
        let depth = i % 3;
        let (sx, sy, len, alpha) = match depth {
            0 => (120.0, 34.0, 5.0, 0.28),
            1 => (195.0, 58.0, 9.0, 0.45),
            _ => (285.0, 86.0, 14.0, 0.64),
        };
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let cx = (x0 + time * sx).rem_euclid(w_f + len * 2.0) - len;
        let cy = (y0 + time * sy + (time * 3.0 + i as f32).sin() * 4.0).rem_euclid(h_f + 10.0) - 5.0;
        draw_aa_streak_buf(
            buf,
            w,
            h,
            cx - len,
            cy - len * 0.28,
            cx,
            cy,
            232.0,
            244.0,
            255.0,
            alpha,
        );
    }
    // Sweeping foreground whiteout gust veil.
    let gust = (time * 0.8).sin() * 0.5 + 0.5;
    let center = 0.55 + (time * 0.4).sin() * 0.12;
    let veil: Vec<[f32; 3]> = (0..w)
        .map(|x| {
            let s = 0.75 + 0.25 * (x as f32 / w_f * 5.0 - time * 1.7).sin();
            [120.0 * s, 132.0 * s, 142.0 * s]
        })
        .collect();
    let rows = (0..h).map(|y| (-((y as f32 / h_f - center) * 3.2).powi(2)).exp() * (0.10 + gust * 0.14));
    add_light(buf, w, &veil, rows);
    let s = unit(h);
    let k = s * HUT_SIZE;
    let hut = (w_f * HUT.0, h_f * HUT.1);
    overlay_house_windows(buf, w, h, hut, k, time);
    // Loose snow skating low over the ground.
    for i in 0..14u32 {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0xD21F);
        let speed = (50.0 + ((hh >> 24) as f32) * 0.3) * s;
        let x = ((hh & 0xFFFF) as f32 / 65535.0 * w_f + time * speed).rem_euclid(w_f * 1.2) - w_f * 0.1;
        let y = h_f * (0.90 + ((hh >> 16) & 0xFF) as f32 / 255.0 * 0.095) + (time * 1.3 + i as f32).sin() * 3.0 * s;
        let len = (18.0 + (hh % 30) as f32) * s;
        draw_aa_streak_buf(buf, w, h, x - len, y - 2.0 * s, x, y, 208.0, 224.0, 246.0, 0.34);
    }
}

// ---------------------------------------------------------------------------
// 11: Starfield (Clear Night)
// ---------------------------------------------------------------------------

fn bake_starfield_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (6.0, 10.0, 28.0), (14.0, 22.0, 56.0), (24.0, 34.0, 74.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            // Diagonal Milky Way dust band across zenith.
            let dist = ((xf - 0.15) * 0.72 + (t - 0.68) * 0.70).abs();
            let band = (-dist * dist * 16.0).exp();
            let neb = fbm2(xf * 6.0 + 0.4, t * 6.0 - 0.3, 0x1111, 4);
            let mw = band * (neb - 0.22).max(0.0) * 1.45;
            put_dithered(
                base,
                w,
                x,
                y,
                br + mw * 48.0,
                bg + mw * 52.0,
                bb + mw * 92.0,
            );
        }
    }
    bake_stars_buf(base, w, h, 0x11A0, 0.86, 1500, 0.92);
    bake_ridge_buf(base, w, h, 0.89, 0.08, 0x11B0, 4.6, (8.0, 12.0, 26.0), 0.18);
    bake_camp(base, w, h);
}

const TENT: (f32, f32) = (0.84, 0.925);
const FIRE: (f32, f32) = (0.72, 0.94);

/// A lit tent and a campfire on a knoll, framed by tall pines.
fn bake_camp(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    let ground = (7.0, 10.0, 22.0);
    fill_poly(base, w, h, &ellipse((w_f * 0.82, h_f * 1.02), w_f * 0.34, h_f * 0.11), ground, 1.0);
    for (x, y, tall) in [(0.955_f32, 0.95_f32, 150.0_f32), (0.99, 0.98, 112.0), (0.915, 0.93, 78.0), (0.03, 0.96, 120.0), (0.08, 0.98, 76.0)] {
        for tier in 0..6 {
            let k = tier as f32 / 6.0;
            let (cx, top) = (w_f * x, h_f * y - tall * s * (1.0 - k * 0.78));
            let half = tall * s * (0.07 + k * 0.17);
            fill_poly(base, w, h, &[(cx, top), (cx + half, top + tall * s * 0.26), (cx - half, top + tall * s * 0.26)], (4.0, 9.0, 19.0), 1.0);
        }
    }
    bake_tent(base, w, h, (w_f * TENT.0, h_f * TENT.1), s);
    let (fx, fy) = (w_f * FIRE.0, h_f * FIRE.1);
    soft_disc(base, w, h, (fx, fy - 6.0 * s), 40.0 * s, (255.0, 128.0, 48.0), 0.34, true);
    for dir in [-1.0, 1.0] {
        fill_poly(base, w, h, &[(fx - 11.0 * s, fy - (2.0 - dir * 3.0) * s), (fx + 11.0 * s, fy - (2.0 + dir * 3.0) * s), (fx + 11.0 * s, fy + (2.0 - dir * 3.0) * s), (fx - 11.0 * s, fy + (2.0 + dir * 3.0) * s)], (46.0, 24.0, 20.0), 1.0);
    }
}

fn bake_tent(base: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), s: f32) {
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    soft_disc(base, w, h, at(-4.0, -12.0), 60.0 * s, (255.0, 150.0, 70.0), 0.24, true);
    fill_poly(base, w, h, &[at(-36.0, 0.0), at(-5.0, -40.0), at(34.0, 0.0)], (214.0, 118.0, 62.0), 1.0);
    fill_poly(base, w, h, &[at(-5.0, -40.0), at(34.0, 0.0), at(10.0, 0.0)], (128.0, 62.0, 48.0), 1.0);
    fill_poly(base, w, h, &[at(-18.0, 0.0), at(-6.0, -28.0), at(4.0, 0.0)], (255.0, 214.0, 130.0), 1.0);
    fill_poly(base, w, h, &[at(-6.0, -28.0), at(-2.0, -15.0), at(4.0, 0.0), at(0.0, 0.0)], (112.0, 54.0, 40.0), 1.0);
}

fn overlay_camp(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let s = unit(h);
    let (fx, fy) = (w as f32 * FIRE.0, h as f32 * FIRE.1 - 3.0 * s);
    for (i, &(dx, half, tall, c)) in [
        (-4.0_f32, 5.0_f32, 17.0_f32, (232.0, 84.0, 30.0)),
        (4.0, 5.0, 15.0, (240.0, 100.0, 34.0)),
        (0.0, 6.0, 24.0, (255.0, 150.0, 44.0)),
        (0.0, 3.0, 13.0, (255.0, 226.0, 130.0)),
    ].iter().enumerate() {
        let lick = fbm1(time * 2.4 + i as f32 * 7.0, 0x11C0 + i as u32, 2);
        let tip = (fx + (dx + (time * 3.1 + i as f32 * 2.0).sin() * 2.0) * s, fy - tall * (0.6 + lick) * s);
        let x = fx + dx * s;
        fill_poly(buf, w, h, &[(x - half * s, fy), (x - half * 0.7 * s, fy - 6.0 * s), tip, (x + half * 0.7 * s, fy - 6.0 * s), (x + half * s, fy), (x, fy + 2.0 * s)], c, 0.9);
    }
    let breath = 0.12 + 0.07 * fbm1(time * 3.0, 0x11C9, 2);
    soft_disc(buf, w, h, (fx, fy - 8.0 * s), 34.0 * s, (255.0, 140.0, 56.0), breath, true);
    for i in 0..5 {
        let u = (time * (0.22 + i as f32 * 0.03) + i as f32 * 0.37).fract();
        let x = fx + (u * 9.0 + i as f32 * 2.0).sin() * 9.0 * u * s;
        add_px(buf, w, h, x as i32, (fy - (14.0 + u * 52.0) * s) as i32, 255.0, 170.0, 70.0, (1.0 - u) * 0.9);
    }
    fireflies(buf, w, h, time, 7, (0.62, 0.90), (0.12, 0.05));
}

fn overlay_starfield(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    overlay_camp(buf, w, h, time);
    // Soft twinkling hero stars.
    let count = ((w * h) / 7200).clamp(18, 48);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ 0x11FF);
        let x = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * (h_f * 0.80);
        let tw = (time * (1.2 + (i % 5) as f32 * 0.4) + i as f32 * 1.7).sin() * 0.5 + 0.5;
        let a = tw * tw * 0.85;
        let (r, g, b) = if (i % 3) == 0 {
            (210.0, 224.0, 255.0)
        } else if (i % 3) == 1 {
            (255.0, 238.0, 212.0)
        } else {
            (216.0, 198.0, 255.0)
        };
        let ix = x as i32;
        let iy = y as i32;
        add_px(buf, w, h, ix, iy, r, g, b, a);
        add_px(buf, w, h, ix - 1, iy, r, g, b, a * 0.35);
        add_px(buf, w, h, ix + 1, iy, r, g, b, a * 0.35);
        add_px(buf, w, h, ix, iy - 1, r, g, b, a * 0.35);
        add_px(buf, w, h, ix, iy + 1, r, g, b, a * 0.35);
    }
    // Periodic diagonal shooting star.
    let cycle = time.rem_euclid(5.4);
    if cycle < 0.72 {
        let u = cycle / 0.72;
        let hx = w_f * (0.28 + u * 0.48);
        let hy = h_f * (0.12 + u * 0.34);
        let tail = 44.0 * (1.0 - (u - 0.5).abs() * 1.8).max(0.2);
        let fade = (u * std::f32::consts::PI).sin();
        draw_aa_streak_buf(
            buf,
            w,
            h,
            hx - tail,
            hy - tail * 0.65,
            hx,
            hy,
            232.0,
            240.0,
            255.0,
            fade * 0.92,
        );
        add_px(buf, w, h, hx as i32, hy as i32, 255.0, 255.0, 255.0, fade);
    }
}

// ---------------------------------------------------------------------------
// 12: Desert Dusk
// ---------------------------------------------------------------------------

fn bake_desert_dusk_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let sun_x = 0.46_f32;
    let sun_y = 0.56_f32;
    let aspect = w_f / h_f;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp4(
            t,
            (28.0, 22.0, 54.0),
            (108.0, 46.0, 74.0),
            (218.0, 108.0, 62.0),
            (248.0, 168.0, 94.0),
        );
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - sun_x) * aspect;
            let dy = t - sun_y;
            let d2 = dx * dx + dy * dy;
            let glow = (-d2 * 4.2).exp() * 78.0;
            let disc = (1.0 - (d2.sqrt() / 0.068)).clamp(0.0, 1.0);
            put_dithered(
                base,
                w,
                x,
                y,
                br + glow * 1.0 + disc * 90.0,
                bg + glow * 0.60 + disc * 72.0,
                bb + glow * 0.25 + disc * 38.0,
            );
        }
    }
    bake_stars_buf(base, w, h, 0x12D0, 0.28, 4800, 0.64);
    // Smooth sculpted sweeping desert dunes with lit crest edges.
    for &(y_base, amp, freq, phase, col_lit, col_shd) in &[
        (0.64_f32, 0.08_f32, 4.2_f32, 0.4_f32, (168.0, 86.0, 52.0), (112.0, 50.0, 40.0)),
        (0.75, 0.09, 3.3, 1.9, (124.0, 58.0, 40.0), (74.0, 32.0, 30.0)),
        (0.86, 0.08, 2.7, 3.1, (76.0, 34.0, 28.0), (42.0, 18.0, 20.0)),
    ] {
        for x in 0..w {
            let xf = x as f32 / w_f;
            let slope = (xf * freq + phase).cos();
            let crest_y = (y_base - (xf * freq + phase).sin() * amp) * h_f;
            // The side facing the sun is lit, and rolls smoothly into shade over the top.
            let lit = 1.0 / (1.0 + (-slope * 3.2).exp());
            let mix = |a: f32, b: f32| b + (a - b) * lit;
            let c = (mix(col_lit.0, col_shd.0), mix(col_lit.1, col_shd.1), mix(col_lit.2, col_shd.2));
            let start = crest_y.floor().max(0.0) as u32;
            for y in start..h {
                let below = y as f32 - crest_y;
                let d = (below / (h_f * 0.18)).clamp(0.0, 1.0);
                let rim = (1.0 - (below / 2.6).clamp(0.0, 1.0)) * (14.0 + lit * 34.0);
                let ripple = (below * 0.95 + (xf * 21.0 + phase).sin() * 2.2 + xf * 34.0).sin() * 3.2 * (1.0 - d * 0.6);
                let shade = 1.0 - d * 0.34;
                put_dithered(base, w, x, y, c.0 * shade + rim + ripple, c.1 * shade + rim * 0.65 + ripple * 0.6, c.2 * shade + rim * 0.35 + ripple * 0.4);
            }
        }
        // The caravan walks the middle crest, behind the near dune.
        if y_base == 0.75 {
            for (i, xf) in [0.60_f32, 0.665, 0.73].into_iter().enumerate() {
                let crest = (y_base - (xf * freq + phase).sin() * amp) * h_f;
                bake_camel(base, w, h, (xf * w_f, crest + unit(h)), unit(h) * (1.0 - i as f32 * 0.08));
            }
        }
    }
    bake_oasis(base, w, h);
}

/// A camel and its load in silhouette, heading left, feet at `(x, y)`.
fn bake_camel(base: &mut [u8], w: u32, h: u32, (x, y): (f32, f32), s: f32) {
    const C: (f32, f32, f32) = (42.0, 18.0, 24.0);
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    fill_poly(base, w, h, &ellipse(at(1.0, -16.0), 11.0 * s, 5.5 * s), C, 1.0);
    fill_poly(base, w, h, &ellipse(at(2.0, -21.0), 6.0 * s, 5.0 * s), C, 1.0);
    fill_poly(base, w, h, &[at(-7.0, -18.0), at(-14.0, -27.0), at(-20.0, -27.0), at(-20.0, -24.0), at(-15.0, -23.0), at(-9.0, -13.0)], C, 1.0);
    for (dx, lean) in [(-7.0, -2.0), (-3.0, 1.0), (6.0, -1.0), (10.0, 2.0)] {
        fill_poly(base, w, h, &[at(dx - 1.1, -15.0), at(dx + 1.1, -15.0), at(dx + lean + 1.0, 0.0), at(dx + lean - 0.6, 0.0)], C, 1.0);
    }
}

const CAMP_TENT: (f32, f32) = (0.83, 0.955);
const LANTERNS: [(f32, f32); 2] = [(0.715, 0.965), (0.915, 0.945)];

/// A lit tent and two lanterns under palms at the right edge.
fn bake_oasis(base: &mut [u8], w: u32, h: u32) {
    let s = unit(h);
    let (w_f, h_f) = (w as f32, h as f32);
    bake_palm(base, w, h, (w_f * 0.945, h_f * 0.965), (-24.0 * s, -130.0 * s), 3);
    bake_palm(base, w, h, (w_f * 0.99, h_f * 0.98), (6.0 * s, -88.0 * s), 11);
    fill_poly(base, w, h, &ellipse((w_f * 0.85, h_f * 1.02), w_f * 0.24, h_f * 0.075), (34.0, 15.0, 19.0), 1.0);
    bake_tent(base, w, h, (w_f * CAMP_TENT.0, h_f * CAMP_TENT.1), s * 1.15);
    for (x, y) in LANTERNS {
        let (x, y) = (w_f * x, h_f * y);
        fill_poly(base, w, h, &[(x - s, y - 18.0 * s), (x + s, y - 18.0 * s), (x + s, y), (x - s, y)], (30.0, 14.0, 16.0), 1.0);
        soft_disc(base, w, h, (x, y - 20.0 * s), 22.0 * s, (255.0, 170.0, 74.0), 0.50, true);
        soft_disc(base, w, h, (x, y - 20.0 * s), 4.0 * s, (255.0, 232.0, 160.0), 1.0, true);
    }
}

fn overlay_desert_dusk(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Slow shimmering heat haze near the horizon.
    let haze = vec![[255.0, 198.0, 128.0]; w as usize];
    let rows = (0..h).map(|y| {
        let band = (-((y as f32 / h_f - 0.60) * 15.0).powi(2)).exp();
        band * (0.05 + 0.03 * (time * 1.9 + y as f32 * 0.22).sin())
    });
    add_light(buf, w, &haze, rows);
    // Sparse rising warm desert dust/ember motes.
    let count = ((w * h) / 6800).clamp(18, 52);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x85EB_CA6B) ^ 0x12DD);
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let x = (x0 + time * 14.0 + (time * 0.9 + i as f32).sin() * 8.0).rem_euclid(w_f);
        let y = (y0 - time * (6.0 + (i % 4) as f32 * 2.5)).rem_euclid(h_f);
        let a = 0.35 + 0.45 * (time * 1.6 + i as f32).sin().abs();
        add_px(buf, w, h, x as i32, y as i32, 255.0, 196.0, 118.0, a);
    }
    let s = unit(h);
    for (i, (x, y)) in LANTERNS.into_iter().enumerate() {
        let k = 0.12 + 0.12 * fbm1(time * 1.7, 0x12E0 + i as u32, 2);
        soft_disc(buf, w, h, (x * w_f, y * h_f - 20.0 * s), 14.0 * s, (255.0, 170.0, 74.0), k, true);
    }
    // The first stars of the evening.
    for (i, (x, y)) in [(0.93_f32, 0.07_f32), (0.78, 0.15), (0.64, 0.06), (0.30, 0.11)].into_iter().enumerate() {
        let a = 0.65 + 0.3 * fbm1(time * 0.8, 0x12F0 + i as u32, 2);
        let (ix, iy) = ((x * w_f) as i32, (y * h_f) as i32);
        add_px(buf, w, h, ix, iy, 255.0, 236.0, 214.0, a);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            add_px(buf, w, h, ix + dx, iy + dy, 255.0, 220.0, 200.0, a * 0.35);
        }
    }
}

// ---------------------------------------------------------------------------
// 19: Cyber Neon (Ambient)
// ---------------------------------------------------------------------------

fn bake_cyber_neon_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        for x in 0..w {
            let xf = x as f32 / w_f;
            let fog = fbm2(xf * 3.8, t * 2.8, 0x1919, 4);
            let mag = (-((xf - 0.24) * 2.1).powi(2) - ((t - 0.48) * 2.0).powi(2)).exp();
            let cyn = (-((xf - 0.78) * 2.1).powi(2) - ((t - 0.56) * 2.1).powi(2)).exp();
            let r = 10.0 + fog * 18.0 + mag * 145.0 + cyn * 16.0;
            let g = 12.0 + fog * 18.0 + mag * 28.0 + cyn * 138.0;
            let b = 26.0 + fog * 28.0 + mag * 132.0 + cyn * 172.0;
            put_dithered(base, w, x, y, r, g, b);
        }
    }
    bake_neon_row(base, w, h, 0x4E30, (0.16, 0.30), (30.0, 22.0, 58.0), false);
    bake_neon_row(base, w, h, 0x4E31, (0.08, 0.34), (11.0, 10.0, 26.0), true);
    bake_water(base, w, h, STREET_Y, (8.0, 8.0, 20.0), 0.74);
}

const STREET_Y: f32 = 0.80;

/// One row of tower blocks standing on the street; the front row has windows and neon signs.
fn bake_neon_row(base: &mut [u8], w: u32, h: u32, seed: u32, (low, high): (f32, f32), c: (f32, f32, f32), front: bool) {
    let street = (h as f32 * STREET_Y) as i32;
    let unit = (h as f32 / 370.0).max(0.4);
    let mut x0 = -(4.0 * unit) as i32;
    for n in 0u32.. {
        if x0 >= w as i32 {
            break;
        }
        let hh = hash_u32(n.wrapping_mul(0x9E37_79B9) ^ seed);
        let bw = ((20 + hh % 26) as f32 * unit) as i32;
        let top = street - (h as f32 * (low + ((hh >> 8) & 0xFF) as f32 / 255.0 * (high - low))) as i32;
        for y in top.max(0)..street {
            for x in x0..x0 + bw {
                blend_px(base, w, h, x, y, c.0, c.1, c.2, 0.94);
            }
        }
        if front {
            let gap = (5.0 * unit).max(3.0) as usize;
            for wy in (top + gap as i32..street - gap as i32).step_by(gap) {
                for wx in (x0 + gap as i32..x0 + bw - 2).step_by(gap) {
                    let lit = hash_u32((wx as u32).wrapping_mul(73) ^ (wy as u32).wrapping_mul(131) ^ seed);
                    if lit % 4 == 0 {
                        let warm = if lit & 16 == 0 { (255.0, 196.0, 140.0) } else { (150.0, 200.0, 255.0) };
                        for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            blend_px(base, w, h, wx + ox, wy + oy, warm.0, warm.1, warm.2, 0.42);
                        }
                    }
                }
            }
            if n % 2 == 0 {
                let color = if n % 4 == 0 { (255.0, 70.0, 190.0) } else { (50.0, 224.0, 255.0) };
                let sx = x0 as f32 + bw as f32 * 0.78;
                let len = ((26 + (hh >> 20) % 34) as f32 * unit) as i32;
                for y in top + (8.0 * unit) as i32..top + (8.0 * unit) as i32 + len {
                    for ox in -9..=9 {
                        let glow = (-(ox * ox) as f32 / (14.0 * unit * unit)).exp() * 0.30;
                        add_px(base, w, h, sx as i32 + ox, y, color.0, color.1, color.2, glow);
                    }
                    blend_disc(base, w, h, (sx, y as f32), 0.8 * unit, (255.0, 236.0, 250.0), 0.55);
                }
            }
        }
        x0 += bw + if front { ((hh >> 16) % 9) as i32 } else { 0 };
    }
}

fn overlay_cyber_neon(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let pulse_m = 0.72 + 0.28 * (time * 0.9).sin();
    let pulse_c = 0.72 + 0.28 * (time * 0.75 + 2.1).sin();
    // Soft sweeping neon haze.
    let haze: Vec<[f32; 3]> = (0..w)
        .map(|x| {
            let xf = x as f32 / w_f;
            let s1 = (-((xf - 0.24 - (time * 0.25).sin() * 0.06) * 4.2).powi(2)).exp() * pulse_m * 0.16;
            let s2 = (-((xf - 0.76 + (time * 0.22).cos() * 0.06) * 4.2).powi(2)).exp() * pulse_c * 0.16;
            [232.0 * s1 + 34.0 * s2, 62.0 * s1 + 211.0 * s2, 188.0 * s1 + 238.0 * s2]
        })
        .collect();
    add_light(buf, w, &haze, (0..h).map(|y| 1.0 - (y as f32 / h_f - 0.45).abs() * 1.4));
    // Floating cyan & magenta bokeh motes.
    let count = ((w * h) / 6400).clamp(20, 56);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ 0x19CC);
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let x = (x0 + (time * 0.6 + i as f32).sin() * 10.0).rem_euclid(w_f);
        let y = (y0 - time * (4.0 + (i % 4) as f32 * 2.0)).rem_euclid(h_f);
        let (r, g, b) = if (i & 1) == 0 {
            (244.0, 114.0, 182.0)
        } else {
            (34.0, 211.0, 238.0)
        };
        let a = 0.45 * (0.5 + 0.5 * (time * 1.5 + i as f32).sin());
        for oy in -1..=1 {
            for ox in -1..=1 {
                let fall = if ox == 0 && oy == 0 { 1.0 } else { 0.35 };
                add_px(buf, w, h, x as i32 + ox, y as i32 + oy, r, g, b, a * fall);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 20: Warm Hearth (Lo-fi Hearth, Ambient)
// ---------------------------------------------------------------------------

/// Fireplace opening as fractions of the picture: left, right, top, bottom.
const HEARTH: (f32, f32, f32, f32) = (0.27, 0.73, 0.50, 0.89);

fn bake_lofi_hearth_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let aspect = w_f / h_f;
    let (left, right, top, bottom) = HEARTH;
    for y in 0..h {
        let t = y as f32 / h_f;
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - 0.5) * aspect;
            let light = (-(dx * dx + (t - 0.80).powi(2)) * 3.4).exp();
            // The opening has a low arch along the top.
            let arch = top + ((xf - 0.5) / (right - left) * 2.0).powi(2) * 0.055;
            let c = if t > bottom {
                // Floor boards that catch the glow.
                let seam = if ((xf - 0.5) / (0.35 + (t - bottom) * 2.2) * 9.0).rem_euclid(1.0) < 0.04 { 0.62 } else { 1.0 };
                let glow = light * (1.0 - (t - bottom) * 3.4).max(0.25);
                ((26.0 + glow * 168.0) * seam, (15.0 + glow * 82.0) * seam, (11.0 + glow * 28.0) * seam)
            } else if xf > left && xf < right && t > arch {
                let inner = (-(dx * dx * 5.0 + (t - bottom).powi(2) * 9.0)).exp();
                (12.0 + inner * 84.0, 6.0 + inner * 25.0, 5.0 + inner * 7.0)
            } else {
                let mantel = (t - 0.405).abs() < 0.020 && (xf - 0.5).abs() < 0.32;
                if mantel {
                    let edge = ((t - 0.385) / 0.04).clamp(0.0, 1.0);
                    (92.0 - edge * 44.0 + light * 60.0, 56.0 - edge * 28.0 + light * 26.0, 36.0 - edge * 18.0)
                } else {
                    // Bricks, each a slightly different shade, with mortar between them.
                    let row = (t * 27.0).floor();
                    let col = xf * 13.0 + if row as i32 % 2 == 0 { 0.5 } else { 0.0 };
                    let mortar = (t * 27.0).fract() < 0.10 || col.fract() < 0.045;
                    let tone = (hash_u32((row as u32).wrapping_mul(131) ^ (col as u32).wrapping_mul(73)) & 0xFF) as f32 / 255.0;
                    let k = if mortar { 0.45 } else { 0.78 + tone * 0.34 };
                    let grain = fbm2(xf * 30.0, t * 30.0, 0x2020, 2) * 6.0;
                    ((30.0 + light * 122.0 + grain) * k, (19.0 + light * 56.0 + grain * 0.6) * k, (16.0 + light * 22.0 + grain * 0.4) * k)
                }
            };
            put_dithered(base, w, x, y, c.0, c.1, c.2);
        }
    }
    bake_cat(base, w, h);
}

const CAT: (f32, f32) = (0.845, 0.945);

/// A cat curled up on a rug, lit from the fire side.
fn bake_cat(base: &mut [u8], w: u32, h: u32) {
    const FUR: (f32, f32, f32) = (40.0, 24.0, 22.0);
    const RIM: (f32, f32, f32) = (226.0, 128.0, 56.0);
    let s = unit(h);
    let (x, y) = (w as f32 * CAT.0, h as f32 * CAT.1);
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    fill_poly(base, w, h, &ellipse(at(0.0, 7.0), 56.0 * s, 13.0 * s), (108.0, 38.0, 32.0), 1.0);
    fill_poly(base, w, h, &ellipse(at(0.0, 7.0), 46.0 * s, 9.5 * s), (138.0, 56.0, 40.0), 1.0);
    // Each part is drawn lit first, then dark and nudged away from the fire.
    for (dx, dy, c) in [(0.0, 0.0, RIM), (2.0, 1.6, FUR)] {
        fill_poly(base, w, h, &ellipse(at(3.0 + dx, -8.0 + dy), 29.0 * s, 16.0 * s), c, 1.0);
        fill_poly(base, w, h, &ellipse(at(-23.0 + dx, -8.0 + dy), 13.0 * s, 11.5 * s), c, 1.0);
        for (ear, tip) in [(-31.0, -34.0), (-19.0, -15.0)] {
            fill_poly(base, w, h, &[at(ear - 5.0 + dx, -15.0 + dy), at(tip + dx, -27.0 + dy), at(ear + 6.0 + dx, -17.0 + dy)], c, 1.0);
        }
    }
    // Closed eyes.
    for ex in [-29.0, -19.0] {
        for i in 0..6 {
            let u = i as f32 / 5.0 - 0.5;
            blend_disc(base, w, h, at(ex + u * 6.0, -8.0 - u * u * 6.0), 0.7 * s, RIM, 0.8);
        }
    }
}

/// Only the tail tip moves: a slow lazy flick.
fn overlay_cat_tail(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let s = unit(h);
    let (x, y) = (w as f32 * CAT.0, h as f32 * CAT.1);
    let flick = ((time * 0.9).sin() * (time * 0.37).sin()).max(0.0) * 9.0;
    for i in 0..22 {
        let u = i as f32 / 21.0;
        let at = (x + (28.0 - u * 44.0) * s, y + ((u * std::f32::consts::PI).sin() * 6.0 - u * u * flick - 2.0) * s);
        blend_disc(buf, w, h, at, (5.0 - u * 2.0) * s, (78.0, 42.0, 30.0), 1.0);
    }
}

/// Two crossed logs, drawn over the flames so the wood stays visible.
fn draw_logs(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let (w_f, h_f) = (w as f32, h as f32);
    let r = 8.5 * unit(h);
    let ember = 0.82 + 0.18 * (time * 3.1).sin() * (time * 1.3).sin();
    for &(x0, y0, x1, y1) in &[(0.37_f32, 0.880_f32, 0.62_f32, 0.838_f32), (0.39, 0.838, 0.64, 0.882)] {
        let (ax, bx) = (w_f * x0, w_f * x1);
        for x in ax as i32..bx as i32 {
            let yc = h_f * (y0 + (y1 - y0) * (x as f32 - ax) / (bx - ax));
            let bark = 0.82 + (hash_u32(x as u32 / 3 ^ 0x106) & 0xFF) as f32 / 1000.0;
            for y in (yc - r) as i32..=(yc + r) as i32 {
                let v = (y as f32 - yc) / r;
                let lit = (-v - 0.35).max(0.0) * 1.5 * ember;
                let dark = (1.0 - v.max(0.0) * 0.5) * bark;
                blend_px(buf, w, h, x, y, 62.0 * dark + 180.0 * lit, 31.0 * dark + 78.0 * lit, 20.0 * dark + 20.0 * lit, (r + 0.5 - (y as f32 - yc).abs()).clamp(0.0, 1.0));
            }
        }
        // Sawn end with a growth ring.
        let end = (bx, h_f * y1);
        blend_disc(buf, w, h, end, r, (176.0 * ember, 108.0, 58.0), 1.0);
        blend_disc(buf, w, h, end, r * 0.55, (112.0, 62.0, 36.0), 1.0);
        blend_disc(buf, w, h, end, r * 0.25, (170.0, 104.0, 56.0), 1.0);
    }
}

fn overlay_lofi_hearth(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let aspect = w_f / h_f;
    // Soft flickering light on the room.
    let breath = 0.55 + 0.25 * (time * 2.2).sin() + 0.12 * (time * 5.7).cos();
    let glow: Vec<[f32; 3]> = (0..w)
        .map(|x| {
            let dx = (x as f32 / w_f - 0.5) * aspect;
            let s = (-dx * dx * 5.0).exp() * breath * 0.17;
            [255.0 * s, 148.0 * s, 56.0 * s]
        })
        .collect();
    add_light(buf, w, &glow, (0..h).map(|y| (-(y as f32 / h_f - 0.82).powi(2) * 5.0).exp()));

    // Flames: layered tongues, from a wide red one to a small bright core.
    let floor = h_f * 0.875;
    // Fade from base to tip as a table, since a power per pixel was most of this scene's cost.
    let fade: [u32; 65] = std::array::from_fn(|i| ((1.0 - i as f32 / 64.0).powf(0.7) * 256.0) as u32);
    for (layer, &(reach, half, c)) in [
        (0.30_f32, 0.155_f32, [226_u32, 62, 18]),
        (0.235, 0.125, [255, 128, 30]),
        (0.155, 0.090, [255, 206, 96]),
    ].iter().enumerate() {
        let seed = 0x20F0 + layer as u32;
        for x in (w_f * (0.5 - half)) as u32..(w_f * (0.5 + half)) as u32 {
            let u = (x as f32 / w_f - 0.5) / half;
            let lick = fbm1(u * 2.6 + time * 1.3, seed, 3) * fbm1(u * 3.4 - time * 1.9 + 40.0, seed ^ 7, 2) * 2.6;
            let tall = h_f * reach * (1.0 - u * u).max(0.0).powf(0.45) * (0.30 + lick);
            let tall = tall.min(h_f * 0.33).max(1.0);
            let side = ((1.0 - u.abs().powi(3)).max(0.0) * 0.92 * 256.0) as u32;
            let step = 64.0 / tall;
            for y in (floor - tall).max(0.0) as u32..floor as u32 {
                let a = fade[(((floor - y as f32) * step) as usize).min(64)] * side >> 8;
                let px = &mut buf[((y * w + x) * 4) as usize..][..3];
                for i in 0..3 {
                    px[i] = ((px[i] as u32 * (256 - a) + c[i] * a) >> 8) as u8;
                }
            }
        }
    }
    draw_logs(buf, w, h, time);
    overlay_cat_tail(buf, w, h, time);
    // Slow-rising warm embers.
    let embers = ((w * h) / 5200).clamp(14, 32);
    for i in 0..embers {
        let hh = hash_u32(i.wrapping_mul(0x45D9_F3B) ^ 0x20EE);
        let speed = 14.0 + (hh % 26) as f32;
        let life = (time * speed + (hh >> 8) as f32).rem_euclid(h_f * 0.80);
        let u = life / (h_f * 0.80);
        let y = h_f * 0.86 - life;
        let spread = (hh & 0xFF) as f32 / 255.0 - 0.5;
        let x = w_f * (0.5 + spread * (0.18 + u * 0.50))
            + (time * 2.2 + i as f32 * 0.9).sin() * (4.0 + u * 12.0);
        let fade = (1.0 - u).powf(0.8);
        let g = 196.0 * (1.0 - u * 0.45);
        let ix = x as i32;
        let iy = y as i32;
        add_px(buf, w, h, ix, iy, 255.0, g, 52.0, fade * 0.85);
        add_px(buf, w, h, ix, iy + 1, 255.0, g * 0.7, 28.0, fade * 0.42);
    }
}

// ---------------------------------------------------------------------------
// 21: Abyssal Deep (Ambient)
// ---------------------------------------------------------------------------

fn bake_abyssal_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    for y in 0..h {
        let t = y as f32 / h_f;
        let (br, bg, bb) = lerp3(t, (10.0, 52.0, 74.0), (8.0, 28.0, 50.0), (4.0, 12.0, 28.0));
        for x in 0..w {
            let xf = x as f32 / w_f;
            let bio = (-((xf - 0.35) * 3.2).powi(2) - ((t - 0.62) * 3.4).powi(2)).exp()
                + (-((xf - 0.72) * 3.6).powi(2) - ((t - 0.74) * 3.8).powi(2)).exp() * 0.8;
            put_dithered(
                base,
                w,
                x,
                y,
                br + bio * 10.0,
                bg + bio * 42.0,
                bb + bio * 46.0,
            );
        }
    }
    bake_ridge_buf(base, w, h, 0.86, 0.12, 0x2101, 3.1, (6.0, 30.0, 46.0), 0.52);
    bake_ridge_buf(base, w, h, 0.95, 0.09, 0x2102, 4.4, (3.0, 13.0, 24.0), 0.16);
    // Kelp swaying up from the sea floor on both sides.
    let unit = h_f / 370.0;
    for n in 0..15u32 {
        let hh = hash_u32(n.wrapping_mul(0x9E37_79B9) ^ 0x21CE);
        let side = (hh & 0xFF) as f32 / 255.0 * 0.21;
        let x0 = if n % 2 == 0 { side } else { 1.0 - side } * w_f;
        let tall = h_f * (0.20 + ((hh >> 8) & 0xFF) as f32 / 255.0 * 0.34);
        let steps = tall as i32;
        for i in 0..steps {
            let v = i as f32 / tall;
            let x = x0 + (v * 5.0 + n as f32).sin() * 9.0 * unit * v.sqrt();
            let y = h_f * 0.97 - i as f32;
            blend_disc(base, w, h, (x, y), (1.7 - v * 1.1) * unit, (4.0, 22.0, 32.0), 0.9);
            if i % (9.0 * unit).max(3.0) as i32 == 0 {
                let dir = if (i / 7) % 2 == 0 { 1.0 } else { -1.0 };
                for k in 0..8 {
                    let k = k as f32;
                    blend_disc(base, w, h, (x + dir * k * unit, y - k * 0.8 * unit), (1.9 - k * 0.2) * unit, (5.0, 28.0, 38.0), 0.85);
                }
            }
        }
    }
}

fn overlay_abyssal(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Light rays from the surface.
    let rays: Vec<[f32; 3]> = (0..w)
        .map(|x| {
            let xf = x as f32 / w_f;
            let r1 = ((xf * 9.0 + time * 0.35).sin() * 0.5 + 0.5).powi(4);
            let r2 = ((xf * 15.0 - time * 0.24).cos() * 0.5 + 0.5).powi(4);
            let s = (r1 * 0.65 + r2 * 0.45) * 0.22;
            [45.0 * s, 212.0 * s, 198.0 * s]
        })
        .collect();
    add_light(buf, w, &rays, (0..h).map(|y| (1.0 - y as f32 / h_f / 0.80).max(0.0).powf(1.4)));
    for (i, &(x, y, size)) in [(0.26_f32, 0.40_f32, 17.0_f32), (0.70, 0.27, 12.0), (0.57, 0.60, 9.0)].iter().enumerate() {
        let ph = i as f32 * 2.1;
        let at = (
            w_f * (x + (time * 0.11 + ph).sin() * 0.05),
            h_f * (y + (time * 0.23 + ph).sin() * 0.05),
        );
        draw_jellyfish(buf, w, h, at, size * h_f / 370.0, time * 1.7 + ph);
    }
    // Slow-rising bioluminescent specks & micro-bubbles.
    let count = ((w * h) / 4800).clamp(32, 86);
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0x21AB);
        let x0 = (hh & 0xFFFF) as f32 / 65535.0 * w_f;
        let y0 = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * h_f;
        let speed = 8.0 + (i % 5) as f32 * 4.5;
        let y = (y0 - time * speed).rem_euclid(h_f);
        let x = (x0 + (time * 0.9 + i as f32 * 0.8).sin() * 7.0).rem_euclid(w_f);
        let ix = x as i32;
        let iy = y as i32;
        if (i % 3) == 0 {
            // Tiny hollow-feeling specular micro-bubble.
            add_px(buf, w, h, ix, iy, 178.0, 248.0, 244.0, 0.55);
            add_px(buf, w, h, ix + 1, iy + 1, 76.0, 200.0, 212.0, 0.28);
            add_px(buf, w, h, ix - 1, iy + 1, 76.0, 200.0, 212.0, 0.22);
        } else {
            let tw = 0.4 + 0.6 * (time * 1.4 + i as f32).sin().abs();
            add_px(buf, w, h, ix, iy, 45.0, 224.0, 206.0, 0.62 * tw);
        }
    }
}

fn draw_jellyfish(buf: &mut [u8], w: u32, h: u32, (cx, cy): (f32, f32), size: f32, beat: f32) {
    let pulse = beat.sin() * 0.10;
    let (rx, ry) = (size * (1.0 + pulse), size * (0.86 - pulse));
    let reach = (size * 1.8) as i32;
    for oy in -reach..=reach {
        for ox in -reach..=reach {
            let (dx, dy) = (ox as f32 / rx, oy as f32 / ry);
            let d = (dx * dx + dy * dy).sqrt();
            let halo = (-(d * d) * 1.3).exp() * 0.14;
            // A dome: bright at the edge, see-through inside, open at the bottom.
            let bell = if d < 1.0 && dy < 0.25 { 0.16 + d.powi(5) * 0.42 } else { 0.0 };
            add_px(buf, w, h, cx as i32 + ox, cy as i32 + oy, 92.0, 226.0, 232.0, halo + bell);
        }
    }
    for k in 0..6 {
        let x0 = (k as f32 / 5.0 - 0.5) * 1.5 * rx;
        let len = (size * (1.9 + (k % 3) as f32 * 0.5)) as i32;
        for i in 0..len {
            let v = i as f32 / len as f32;
            let x = cx + x0 * (1.0 - v * 0.35) + (v * 6.0 - beat + k as f32).sin() * size * 0.16 * v;
            add_px(buf, w, h, x as i32, (cy + ry * 0.2) as i32 + i, 120.0, 214.0, 236.0, (1.0 - v) * 0.42);
        }
    }
}
