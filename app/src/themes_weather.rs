//! Weather (`effect_id` 6..=12) and Ambient (`effect_id` 19..=21) procedural backdrops.

use super::{
    add_px, bake_ridge_buf, bake_stars_buf, blend_px, draw_aa_streak_buf, draw_pine_line_buf,
    fbm1, fbm2, hash_u32, lerp3, lerp4, put_dithered,
};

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
    let mist_y0 = (h_f * 0.72) as u32;
    for y in (mist_y0..h).step_by(2) {
        let mt = (y - mist_y0) as f32 / (h - mist_y0).max(1) as f32;
        let env = (mt * std::f32::consts::PI).sin() * 0.16;
        for x in (0..w).step_by(2) {
            let n = fbm1(x as f32 / w_f * 4.0 + time * 0.18 + mt * 1.4, 0x660, 2);
            if n > 0.35 {
                let s = (n - 0.35) * env * 2.2;
                blend_px(buf, w, h, x as i32, y as i32, 130.0, 198.0, 210.0, s);
                blend_px(buf, w, h, x as i32 + 1, y as i32, 130.0, 198.0, 210.0, s);
            }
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
    bake_ridge_buf(base, w, h, 0.70, 0.14, 0x711, 3.0, (112.0, 82.0, 50.0), 0.56);
    bake_ridge_buf(base, w, h, 0.80, 0.11, 0x722, 4.2, (74.0, 54.0, 36.0), 0.42);
    bake_ridge_buf(base, w, h, 0.90, 0.08, 0x733, 5.5, (42.0, 32.0, 24.0), 0.24);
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
                let s = fall * fall * 0.14;
                blend_px(buf, w, h, x as i32, cy as i32 + dy, 244.0, 198.0, 124.0, s);
                blend_px(buf, w, h, x as i32 + 1, cy as i32 + dy, 244.0, 198.0, 124.0, s);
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

    // Foreground branch silhouette curving in from top-left.
    let bx_max = (w_f * 0.38) as i32;
    for x in 0..bx_max {
        let u = x as f32 / bx_max.max(1) as f32;
        let by = (h_f * (0.08 + u * 0.19 - (u * 3.1).sin() * 0.04)) as i32;
        let thick = ((1.0 - u * 0.68) * 3.2).max(1.0) as i32;
        for dy in -thick..=thick {
            blend_px(base, w, h, x, by + dy, 28.0, 16.0, 32.0, 0.82);
        }
        if x % 11 == 0 {
            for oy in -4..=4 {
                for ox in -4..=4 {
                    if ox * ox + oy * oy <= 12 {
                        blend_px(base, w, h, x + ox, by + oy, 248.0, 176.0, 208.0, 0.55);
                    }
                }
            }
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
        let col = match i % 4 {
            0 => (246.0, 136.0, 48.0),
            1 => (216.0, 68.0, 46.0),
            2 => (248.0, 182.0, 68.0),
            _ => (182.0, 82.0, 42.0),
        };
        let ang = time * (2.2 + (i % 3) as f32) + ph;
        let cx = ang.cos();
        let sy_r = ang.sin();
        let r = size.ceil() as i32;
        for oy in -r..=r {
            for ox in -r..=r {
                let rx = ox as f32 * cx - oy as f32 * sy_r;
                let ry = ox as f32 * sy_r + oy as f32 * cx;
                let d = (rx / size).powi(2) + (ry / (size * 0.45)).powi(2);
                if d <= 1.0 {
                    blend_px(buf, w, h, x as i32 + ox, y as i32 + oy, col.0, col.1, col.2, 0.78);
                }
            }
        }
    }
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
    bake_ridge_buf(base, w, h, 0.78, 0.14, 0x1020, 3.4, (74.0, 98.0, 122.0), 0.54);
    draw_pine_line_buf(base, w, h, 0.86, 0x1030, (32.0, 48.0, 68.0));

    // Tiny distant shelter cabin with warm beacon window.
    let cx = (w_f * 0.66) as i32;
    let cy = (h_f * 0.84) as i32;
    for oy in 0..10 {
        for ox in -7..=7 {
            blend_px(base, w, h, cx + ox, cy + oy, 22.0, 32.0, 48.0, 0.92);
        }
    }
    for oy in -5..0 {
        let hw = (5 + oy).max(1) * 2;
        for ox in -hw..=hw {
            blend_px(base, w, h, cx + ox, cy + oy, 36.0, 50.0, 70.0, 0.92);
        }
    }
    for oy in -10..=14 {
        for ox in -14..=14 {
            let d2 = (ox * ox + oy * oy) as f32;
            if d2 <= 196.0 {
                let s = (-d2 * 0.032).exp() * 0.42;
                add_px(base, w, h, cx + ox, cy + 4 + oy, 255.0, 190.0, 110.0, s);
            }
        }
    }
    for oy in 3..7 {
        for ox in -2..=2 {
            add_px(base, w, h, cx + ox, cy + oy, 255.0, 214.0, 140.0, 0.95);
        }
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
    let max_y = h;
    for y in (0..max_y).step_by(3) {
        let fy = y as f32 / h_f;
        let band = (-((fy - 0.55 - (time * 0.4).sin() * 0.12) * 3.2).powi(2)).exp();
        let a = band * (0.06 + gust * 0.08);
        if a > 0.01 {
            for x in (0..w).step_by(2) {
                blend_px(buf, w, h, x as i32, y as i32, 214.0, 234.0, 250.0, a);
                blend_px(buf, w, h, x as i32 + 1, y as i32, 214.0, 234.0, 250.0, a);
            }
        }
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
}

fn overlay_starfield(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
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
            let c = if slope > 0.0 { col_lit } else { col_shd };
            let start = crest_y.floor().max(0.0) as u32;
            for y in start..h {
                let d = ((y as f32 - crest_y) / (h_f * 0.16)).clamp(0.0, 1.0);
                let rim = (1.0 - ((y as f32 - crest_y) / 2.2).clamp(0.0, 1.0)) * 34.0;
                put_dithered(
                    base,
                    w,
                    x,
                    y,
                    c.0 * (1.0 - d * 0.25) + rim,
                    c.1 * (1.0 - d * 0.25) + rim * 0.65,
                    c.2 * (1.0 - d * 0.20) + rim * 0.35,
                );
            }
        }
    }
}

fn overlay_desert_dusk(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Slow shimmering heat haze strips near horizon.
    let y0 = (h_f * 0.56) as u32;
    let y1 = (h_f * 0.68) as u32;
    for y in (y0..y1).step_by(2) {
        let wave = (time * 1.9 + y as f32 * 0.35).sin() * 0.5 + 0.5;
        let a = wave * 0.08;
        for x in (0..w).step_by(2) {
            add_px(buf, w, h, x as i32, y as i32, 255.0, 198.0, 128.0, a);
        }
    }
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
    bake_ridge_buf(base, w, h, 0.88, 0.08, 0x199, 6.0, (8.0, 10.0, 22.0), 0.22);
}

fn overlay_cyber_neon(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let pulse_m = 0.72 + 0.28 * (time * 0.9).sin();
    let pulse_c = 0.72 + 0.28 * (time * 0.75 + 2.1).sin();
    // Soft sweeping volumetric neon haze shafts.
    for x in (0..w).step_by(2) {
        let xf = x as f32 / w_f;
        let s1 = (-((xf - 0.24 - (time * 0.25).sin() * 0.06) * 5.2).powi(2)).exp() * pulse_m * 0.20;
        let s2 = (-((xf - 0.76 + (time * 0.22).cos() * 0.06) * 5.2).powi(2)).exp() * pulse_c * 0.20;
        if s1 > 0.01 || s2 > 0.01 {
            for y in (0..h).step_by(3) {
                let fy = 1.0 - (y as f32 / h_f - 0.45).abs() * 1.4;
                if fy > 0.0 {
                    add_px(buf, w, h, x as i32, y as i32, 232.0, 62.0, 188.0, s1 * fy);
                    add_px(buf, w, h, x as i32, y as i32, 34.0, 211.0, 238.0, s2 * fy);
                }
            }
        }
    }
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

fn bake_lofi_hearth_base(base: &mut [u8], w: u32, h: u32) {
    let w_f = w.max(1) as f32;
    let h_f = (h - 1).max(1) as f32;
    let aspect = w_f / h_f;
    for y in 0..h {
        let t = y as f32 / h_f;
        for x in 0..w {
            let xf = x as f32 / w_f;
            let dx = (xf - 0.5) * aspect;
            let dy = t - 0.86;
            let d2 = dx * dx + dy * dy;
            let fire = (-d2 * 2.6).exp();
            let core = (-d2 * 14.0).exp();
            let grain = fbm2(xf * 8.0, t * 4.0, 0x2020, 2) * 8.0;
            let r = 18.0 + fire * 138.0 + core * 112.0 + grain;
            let g = 12.0 + fire * 62.0 + core * 84.0 + grain * 0.6;
            let b = 10.0 + fire * 22.0 + core * 28.0 + grain * 0.3;
            put_dithered(base, w, x, y, r, g, b);
        }
    }
}

fn overlay_lofi_hearth(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    let aspect = w_f / h_f;
    // Soft breathing warmth pulse near hearth center.
    let breath = 0.5 + 0.5 * (time * 2.2).sin() * 0.65 + 0.25 * (time * 5.7).cos();
    let max_y_start = (h_f * 0.42) as i32;
    for y in (max_y_start..h as i32).step_by(2) {
        let t = y as f32 / h_f;
        let dy = t - 0.88;
        for x in (0..w as i32).step_by(2) {
            let dx = (x as f32 / w_f - 0.5) * aspect;
            let d2 = dx * dx + dy * dy;
            if d2 < 0.72 {
                let s = (-d2 * 5.0).exp() * breath * 0.24;
                add_px(buf, w, h, x, y, 255.0, 148.0, 56.0, s);
                add_px(buf, w, h, x + 1, y, 255.0, 148.0, 56.0, s);
            }
        }
    }
    // Slow-rising warm embers.
    let embers = ((w * h) / 5200).clamp(26, 70);
    for i in 0..embers {
        let hh = hash_u32(i.wrapping_mul(0x45D9_F3B) ^ 0x20EE);
        let speed = 14.0 + (hh % 26) as f32;
        let life = (time * speed + (hh >> 8) as f32).rem_euclid(h_f * 0.92);
        let u = life / (h_f * 0.92);
        let y = h_f - life;
        let spread = (hh & 0xFF) as f32 / 255.0 - 0.5;
        let x = w_f * (0.5 + spread * (0.28 + u * 0.48))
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
}

fn overlay_abyssal(buf: &mut [u8], w: u32, h: u32, time: f32) {
    let w_f = w as f32;
    let h_f = h as f32;
    // Undulating caustic light rays piercing down from ocean surface.
    let max_y = (h * 4 / 5) as u32;
    for x in (0..w).step_by(2) {
        let xf = x as f32 / w_f;
        let r1 = ((xf * 9.0 + time * 0.35).sin() * 0.5 + 0.5).powi(4);
        let r2 = ((xf * 15.0 - time * 0.24).cos() * 0.5 + 0.5).powi(4);
        let strength = (r1 * 0.65 + r2 * 0.45) * 0.20;
        if strength > 0.015 {
            for y in (0..max_y).step_by(2) {
                let t = y as f32 / h_f;
                let fade = (1.0 - t / 0.80).max(0.0).powf(1.4);
                add_px(buf, w, h, x as i32, y as i32, 45.0, 212.0, 198.0, strength * fade);
            }
        }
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
