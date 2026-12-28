//! Classic v2 procedural scenic backdrops (`effect_id` 1..=5).
//!
//! Uses cached dithered base layers + sparse animated overlays for low CPU.

use super::{
    add_px, bake_ridge_buf, bake_stars_buf, blend_px, draw_aa_streak_buf, draw_pine_line_buf,
    fbm1, fbm2, hash_u32, lerp3, lerp4, put_dithered,
};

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
    let start_y = (h_f * 0.74) as u32;
    let sun_x = 0.52_f32;
    for y in (start_y..h).step_by(2) {
        let wt = (y as f32 - start_y as f32) / ((h - start_y).max(1) as f32);
        let half_w = (0.04 + wt * 0.16) * w_f;
        let wave = (time * 1.45 + y as f32 * 0.28).sin() * (2.0 + wt * 9.0);
        let cx = sun_x * w_f + wave;
        let pulse = 0.85 + 0.15 * (time * 1.1 + y as f32 * 0.4).sin();
        let a = (1.0 - wt * 0.72) * 0.28 * pulse;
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
    for x in 0..w {
        let xf = x as f32 / w_f;
        let n1 = fbm1(xf * 3.1 + drift, 0x31, 3);
        let n2 = fbm1(xf * 2.4 - drift * 0.72, 0x73, 3);
        let ray1 = (xf * 24.0 + drift * 2.2).sin() * 0.22 + 0.78;
        let fold1 = (fbm1(xf * 8.6 + drift * 0.45, 0x91, 2) * 1.18 * ray1).clamp(0.14, 1.0);
        let fold2 = (fbm1(xf * 7.0 - drift * 0.36, 0xB7, 2) * 1.05).clamp(0.10, 0.90);
        let base1 = 0.20 + n1 * 0.29;
        let base2 = 0.28 + n2 * 0.27;
        let span1 = 0.26;
        let span2 = 0.22;
        let y1_start = ((base1 - 0.04) * h_f).max(0.0) as u32;
        let y1_end = ((base1 + span1) * h_f).min(lake_y as f32) as u32;
        for y in y1_start..y1_end {
            let t = y as f32 / h_f;
            let h_rel = (t - base1) / span1;
            if !(0.0..=1.0).contains(&h_rel) {
                continue;
            }
            let env = (h_rel * std::f32::consts::PI).sin().powf(0.75) * (1.0 - h_rel * 0.52);
            let s = env * fold1 * 0.56;
            let r = 34.0 + (1.0 - h_rel) * 108.0;
            let g = 236.0 * h_rel + 122.0 * (1.0 - h_rel);
            let b = 158.0 * h_rel + 242.0 * (1.0 - h_rel);
            add_px(buf, w, h, x as i32, y as i32, r, g, b, s);
        }
        let y2_start = ((base2 - 0.04) * h_f).max(0.0) as u32;
        let y2_end = ((base2 + span2) * h_f).min(lake_y as f32) as u32;
        for y in y2_start..y2_end {
            let t = y as f32 / h_f;
            let h_rel = (t - base2) / span2;
            if !(0.0..=1.0).contains(&h_rel) {
                continue;
            }
            let env = (h_rel * std::f32::consts::PI).sin().powf(0.85) * (1.0 - h_rel * 0.62);
            let s = env * fold2 * 0.36;
            add_px(buf, w, h, x as i32, y as i32, 139.0, 92.0, 246.0, s);
        }
        // Rippling fjord lake mirror reflection.
        let wave_off = ((time * 1.1 + xf * 18.0).sin() * 0.5 + 0.5) * 0.25 + 0.75;
        for y in (lake_y..h).step_by(2) {
            let lt = (y - lake_y) as f32 / (h - lake_y).max(1) as f32;
            let s = (1.0 - lt * 0.85) * fold1 * 0.20 * wave_off;
            add_px(buf, w, h, x as i32, y as i32, 46.0, 208.0, 178.0, s);
        }
    }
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

    // Distant skyline silhouettes with subtle lit windows & vertical water reflections.
    let skyline_y = (h as f32 * 0.80) as i32;
    let mut bx = 0i32;
    let mut idx = 0u32;
    while bx < w as i32 {
        let hh = hash_u32(idx.wrapping_mul(0x9E37_79B9) ^ 0x517C);
        let bw = (8 + (hh % 16) as i32).min(w as i32 - bx);
        let bh = ((h as f32) * (0.06 + ((hh >> 8) & 0xFF) as f32 / 255.0 * 0.17)) as i32;
        let top = (skyline_y - bh).max(0);
        let shade = 14.0 + ((hh >> 16) % 10) as f32;
        for y in top..skyline_y {
            for x in bx..(bx + bw) {
                let pi = ((y as u32 * w + x as u32) * 4) as usize;
                base[pi] = (shade * 0.8) as u8;
                base[pi + 1] = (shade * 1.15) as u8;
                base[pi + 2] = (shade * 1.8) as u8;
            }
        }
        // Subtle lit window dots.
        for wy in (top + 3..skyline_y - 2).step_by(4) {
            for wx in (bx + 2..bx + bw - 2).step_by(4) {
                let wh = hash_u32((wx as u32).wrapping_mul(73) ^ (wy as u32).wrapping_mul(131) ^ 0xC1);
                if (wh % 5) == 0 && wx >= 0 && wx < w as i32 && wy >= 0 && wy < h as i32 {
                    let warm = (wh & 1) == 0;
                    let (wr, wg, wb) = if warm { (255.0, 210.0, 140.0) } else { (150.0, 215.0, 255.0) };
                    let pi = ((wy as u32 * w + wx as u32) * 4) as usize;
                    base[pi] = (base[pi] as f32 * 0.35 + wr * 0.65).min(255.0) as u8;
                    base[pi + 1] = (base[pi + 1] as f32 * 0.35 + wg * 0.65).min(255.0) as u8;
                    base[pi + 2] = (base[pi + 2] as f32 * 0.35 + wb * 0.65).min(255.0) as u8;
                    // Faint vertical wet streak reflection below skyline.
                    let ref_h = ((skyline_y - wy) / 2).clamp(4, 18);
                    for ry in 0..ref_h {
                        let ty = skyline_y + ry;
                        if ty < h as i32 {
                            let ra = (1.0 - ry as f32 / ref_h as f32) * 0.20;
                            let ri = ((ty as u32 * w + wx as u32) * 4) as usize;
                            base[ri] = (base[ri] as f32 + wr * ra).min(255.0) as u8;
                            base[ri + 1] = (base[ri + 1] as f32 + wg * ra).min(255.0) as u8;
                            base[ri + 2] = (base[ri + 2] as f32 + wb * ra).min(255.0) as u8;
                        }
                    }
                }
            }
        }
        bx += bw + ((hh >> 20) % 3) as i32;
        idx += 1;
    }
    bake_ridge_buf(base, w, h, 0.85, 0.08, 0x22, 4.2, (14.0, 24.0, 42.0), 0.30);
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
    draw_pine_line_buf(base, w, h, 0.91, 0x89, (18.0, 32.0, 58.0));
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
}
