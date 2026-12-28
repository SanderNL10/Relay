//! Crisp integer-grid pixel-art backdrops (`effect_id` 13..=18).
//!
//! Renders natively into a low-res integer pixel buffer (`160x135` live, `80x48` thumb)
//! with 4x4 Bayer ordered dithering. Display with Slint `image-rendering: pixelated`
//! (or nearest-neighbor upscaling when rendering into a larger target buffer).

use crate::render::{fbm2, hash_u32};

const BAYER_4X4: [[u8; 4]; 4] = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
];

struct PxCanvas<'a> {
    buf: &'a mut [u8],
    w: i32,
    h: i32,
}

impl<'a> PxCanvas<'a> {
    #[inline]
    fn set(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        self.buf[i] = r;
        self.buf[i + 1] = g;
        self.buf[i + 2] = b;
        self.buf[i + 3] = 255;
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.01 {
            return;
        }
        let a = a.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        let i = ((y * self.w + x) * 4) as usize;
        self.buf[i] = (self.buf[i] as f32 * inv + r as f32 * a).round().clamp(0.0, 255.0) as u8;
        self.buf[i + 1] =
            (self.buf[i + 1] as f32 * inv + g as f32 * a).round().clamp(0.0, 255.0) as u8;
        self.buf[i + 2] =
            (self.buf[i + 2] as f32 * inv + b as f32 * a).round().clamp(0.0, 255.0) as u8;
        self.buf[i + 3] = 255;
    }

    fn fill_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: (u8, u8, u8)) {
        let sx = x0.max(0);
        let sy = y0.max(0);
        let ex = x1.min(self.w);
        let ey = y1.min(self.h);
        for y in sy..ey {
            for x in sx..ex {
                self.set(x, y, c.0, c.1, c.2);
            }
        }
    }

    fn bayer_sky(&mut self, y0: i32, y1: i32, stops: &[(u8, u8, u8)]) {
        if stops.is_empty() || y1 <= y0 {
            return;
        }
        let segs = (stops.len().saturating_sub(1)).max(1);
        let span = (y1 - y0).max(1) as f32;
        for y in y0.max(0)..y1.min(self.h) {
            let t = ((y - y0) as f32 / span).clamp(0.0, 1.0);
            let pos = t * segs as f32;
            let idx = (pos.floor() as usize).min(segs - 1);
            let frac = (pos - idx as f32).clamp(0.0, 1.0);
            let c0 = stops[idx];
            let c1 = stops[(idx + 1).min(stops.len() - 1)];
            for x in 0..self.w {
                let threshold = (BAYER_4X4[(y as usize) & 3][(x as usize) & 3] as f32 + 0.5) / 16.0;
                let c = if frac > threshold { c1 } else { c0 };
                self.set(x, y, c.0, c.1, c.2);
            }
        }
    }

    fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, c: (u8, u8, u8)) {
        let r2 = r * r;
        for oy in -r..=r {
            for ox in -r..=r {
                if ox * ox + oy * oy <= r2 {
                    self.set(cx + ox, cy + oy, c.0, c.1, c.2);
                }
            }
        }
    }

    fn draw_line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: (u8, u8, u8)) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.set(x0, y0, c.0, c.1, c.2);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    fn draw_stars(&mut self, max_y: i32, count: u32, seed: u32, time: f32) {
        for i in 0..count {
            let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ seed);
            let x = (hh % self.w.max(1) as u32) as i32;
            let y = ((hh >> 16) % max_y.max(1) as u32) as i32;
            let phase = (time * 1.4 + i as f32 * 1.9).sin();
            if phase > 0.72 {
                self.set(x, y, 255, 255, 245);
            } else if phase > -0.3 {
                let c = if (i % 4) == 0 {
                    (255, 224, 180)
                } else {
                    (198, 214, 255)
                };
                self.set(x, y, c.0, c.1, c.2);
            }
        }
    }
}

pub(super) fn render_pixel_frame(effect: u8, buf: &mut [u8], w: u32, h: u32, time: f32) {
    let mut c = PxCanvas {
        buf,
        w: w as i32,
        h: h as i32,
    };
    match effect {
        13 => draw_night_city(&mut c, time),
        14 => draw_campfire(&mut c, time),
        15 => draw_rainy_window(&mut c, time),
        16 => draw_ocean_sunset(&mut c, time),
        17 => draw_space_station(&mut c, time),
        18 => draw_arcade(&mut c, time),
        _ => {}
    }
}

pub(super) fn upscale_nearest(src: &[u8], sw: u32, sh: u32, dst: &mut [u8], dw: u32, dh: u32) {
    for y in 0..dh {
        let sy = ((y * sh) / dh.max(1)).min(sh.saturating_sub(1));
        let src_row = (sy * sw * 4) as usize;
        let dst_row = (y * dw * 4) as usize;
        for x in 0..dw {
            let sx = ((x * sw) / dw.max(1)).min(sw.saturating_sub(1));
            let si = src_row + (sx * 4) as usize;
            let di = dst_row + (x * 4) as usize;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
}

// ---------------------------------------------------------------------------
// 13: Pixel Night City
// ---------------------------------------------------------------------------

fn draw_night_city(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    let street_y = (h * 4) / 5;
    c.bayer_sky(
        0,
        street_y,
        &[
            (10, 10, 26),
            (22, 16, 48),
            (46, 24, 72),
            (72, 34, 82),
        ],
    );
    c.draw_stars(street_y / 2, (w as u32 / 5).max(16), 0x1313, time);

    // Glowing moon with subtle halo band.
    let mx = (w * 3) / 4;
    let my = h / 5;
    let mr = (h / 11).max(3);
    c.fill_circle(mx, my, mr + 2, (56, 38, 86));
    c.fill_circle(mx, my, mr, (242, 232, 206));

    // Far silhouette skyline.
    let mut bx = 0;
    let mut idx = 0u32;
    while bx < w {
        let hh = hash_u32(idx.wrapping_mul(313) ^ 0x13FA);
        let bw = (8 + (hh % 10) as i32).max(5);
        let bh = (h / 5) + ((hh >> 8) % ((h / 3).max(4) as u32)) as i32;
        let top = (street_y - bh).max(4);
        c.fill_rect(bx, top, bx + bw, street_y, (26, 22, 48));
        bx += bw + 1;
        idx += 1;
    }

    // Animated drifting neon flying-car light streaks between layers.
    let lane_count = 3;
    for lane in 0..lane_count {
        let ly = street_y - (h / 6) - lane * (h / 9);
        let dir = if lane % 2 == 0 { 1 } else { -1 };
        let speed = 20.0 + lane as f32 * 8.0;
        let px = ((time * speed * dir as f32) + lane as f32 * 47.0).rem_euclid((w + 18) as f32) as i32 - 9;
        let col = if dir > 0 { (244, 114, 182) } else { (56, 226, 248) };
        c.fill_rect(px, ly, px + 3, ly + 1, col);
        if dir > 0 {
            c.set(px - 1, ly, 160, 48, 108);
            c.set(px - 2, ly, 92, 28, 72);
        } else {
            c.set(px + 3, ly, 24, 128, 152);
            c.set(px + 4, ly, 18, 72, 98);
        }
    }

    // Foreground detailed pixel towers + lit windows + blinking beacons.
    bx = -2;
    idx = 0;
    let blink = ((time * 2.0) as u32) & 1 == 0;
    while bx < w {
        let hh = hash_u32(idx.wrapping_mul(977) ^ 0x13CC);
        let bw = (10 + (hh % 14) as i32).max(7);
        let bh = (h / 4) + ((hh >> 8) % ((h / 2).max(6) as u32)) as i32;
        let top = (street_y - bh).max(6);
        let body = if (idx & 1) == 0 {
            (14, 14, 28)
        } else {
            (18, 16, 36)
        };
        c.fill_rect(bx, top, bx + bw, street_y, body);
        // Subtle rooftop cyan/pink edge highlight.
        let rim = if (idx % 3) == 0 {
            (244, 114, 182)
        } else if (idx % 3) == 1 {
            (56, 189, 248)
        } else {
            (192, 132, 252)
        };
        c.fill_rect(bx, top, bx + bw, top + 1, (rim.0 / 2, rim.1 / 2, rim.2 / 2));

        // Optional antenna + blinking red aviation beacon.
        if (hh % 3) == 0 {
            let ax = bx + bw / 2;
            c.fill_rect(ax, (top - 5).max(1), ax + 1, top, (44, 42, 68));
            let bc = if blink ^ ((idx & 1) == 1) {
                (255, 76, 102)
            } else {
                (110, 26, 44)
            };
            c.set(ax, (top - 5).max(1), bc.0, bc.1, bc.2);
        }

        // Crisp 2x2 lit windows (some slowly flickering).
        let mut wy = top + 3;
        while wy + 2 < street_y - 2 {
            let mut wx = bx + 2;
            while wx + 2 < bx + bw - 1 {
                let wh = hash_u32((wx as u32).wrapping_mul(37) ^ (wy as u32).wrapping_mul(101) ^ 0x55);
                let alive = (wh % 10) < 4;
                if alive {
                    let flicker = (wh % 13 == 0) && (((time * 1.1) as u32 + wh) % 7 == 0);
                    if !flicker {
                        let wc = match wh % 4 {
                            0 => (255, 214, 122),
                            1 => (94, 234, 212),
                            2 => (244, 114, 182),
                            _ => (186, 230, 253),
                        };
                        c.fill_rect(wx, wy, wx + 2, wy + 2, wc);
                    }
                }
                wx += 4;
            }
            wy += 4;
        }
        bx += bw + ((hh >> 20) % 3) as i32;
        idx += 1;
    }

    // Wet neon-reflecting street below.
    c.fill_rect(0, street_y, w, h, (10, 10, 22));
    for y in street_y..h {
        let dy = y - street_y;
        let mirror_y = (street_y - 1 - dy * 2).max(0);
        for x in 0..w {
            let wave = (((time * 2.5 + y as f32 * 0.8).sin()) as i32).clamp(-1, 1);
            let sx = (x + wave).clamp(0, w - 1);
            let si = ((mirror_y * w + sx) * 4) as usize;
            let mr = c.buf[si];
            let mg = c.buf[si + 1];
            let mb = c.buf[si + 2];
            if mr > 60 || mg > 60 || mb > 80 {
                let fade = 1.0 - (dy as f32 / (h - street_y).max(1) as f32);
                c.blend(x, y, mr, mg, mb, fade * 0.42);
            }
        }
    }

    // Crisp 1px slanted pixel rain streaks.
    let drops = (w as u32 / 3).max(20);
    for i in 0..drops {
        let hh = hash_u32(i.wrapping_mul(0x45D9_F3B) ^ 0x99);
        let speed = 58.0 + (hh % 36) as f32;
        let x = ((hh & 0xFF) as f32 + time * speed * 0.25).rem_euclid(w as f32) as i32;
        let y = (((hh >> 8) & 0xFF) as f32 + time * speed).rem_euclid(h as f32) as i32;
        c.blend(x, y, 168, 214, 255, 0.55);
        c.blend(x - 1, y - 2, 148, 198, 248, 0.30);
    }
}

// ---------------------------------------------------------------------------
// 14: Pixel Forest Campfire
// ---------------------------------------------------------------------------

fn draw_campfire(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    let ground_y = (h * 3) / 4;
    c.bayer_sky(0, ground_y, &[(10, 12, 30), (18, 24, 48), (30, 38, 66)]);
    c.draw_stars(ground_y / 2, (w as u32 / 4).max(18), 0x1414, time);

    // Crescent pixel moon.
    let mx = w / 5;
    let my = h / 5;
    let mr = (h / 13).max(3);
    c.fill_circle(mx, my, mr, (248, 236, 198));
    c.fill_circle(mx + mr / 2 + 1, my - 1, mr, (14, 18, 40));

    // Distant pine tree line.
    let mut tx = 2;
    let mut idx = 0u32;
    while tx < w + 8 {
        let hh = hash_u32(idx.wrapping_mul(193) ^ 0x14AA);
        let th = (h / 5) + ((hh % ((h / 5).max(3) as u32)) as i32);
        let half = (th / 2).max(3);
        let col = if (idx & 1) == 0 {
            (14, 24, 34)
        } else {
            (18, 30, 40)
        };
        for row in 0..th {
            let hw = ((row * half) / th.max(1)).max(0);
            c.fill_rect(tx - hw, ground_y - th + row, tx + hw + 1, ground_y - th + row + 1, col);
        }
        tx += half + 2;
        idx += 1;
    }

    // Forest ground.
    c.fill_rect(0, ground_y, w, h, (16, 20, 26));
    let fx = w / 2;
    let fy = ground_y + (h - ground_y) / 2;

    // Flickering warm Bayer-dithered firelight pool on the forest floor.
    let flick = (time * 8.0).sin() * 0.5 + (time * 13.7).cos() * 0.35;
    let pool_rx = (w / 4) + flick as i32;
    let pool_ry = ((h - ground_y) / 2 + 3).max(4);
    for y in ground_y..h {
        let dy = (y - fy) as f32 / pool_ry.max(1) as f32;
        for x in (fx - pool_rx - 6).max(0)..(fx + pool_rx + 6).min(w) {
            let dx = (x - fx) as f32 / pool_rx.max(1) as f32;
            let d = (dx * dx + dy * dy).sqrt();
            if d < 1.1 {
                let th = (BAYER_4X4[(y as usize) & 3][(x as usize) & 3] as f32 + 0.5) / 16.0;
                if d < 0.42 + th * 0.14 {
                    c.set(x, y, 88, 48, 28);
                } else if d < 0.72 + th * 0.22 {
                    c.set(x, y, 54, 32, 24);
                } else if d < 0.96 + th * 0.20 {
                    c.set(x, y, 32, 24, 26);
                }
            }
        }
    }

    // Cozy tiny A-frame tent to the left glowing warmly inside.
    let tent_x = (w / 4) - 4;
    let tent_h = (h / 5).max(8);
    let tent_w = (tent_h * 5) / 4;
    for row in 0..tent_h {
        let hw = (row * tent_w) / (tent_h * 2).max(1);
        let y = ground_y + 2 - tent_h + row;
        c.fill_rect(tent_x - hw, y, tent_x + hw + 1, y + 1, (48, 62, 86));
        let dw = (hw / 2).max(1);
        if row > tent_h / 3 {
            c.fill_rect(tent_x - dw, y, tent_x + dw + 1, y + 1, (222, 148, 68));
        }
    }

    // Stone ring & crossed logs.
    c.fill_rect(fx - 7, fy, fx + 7, fy + 2, (82, 50, 32));
    c.fill_rect(fx - 5, fy + 1, fx + 5, fy + 3, (60, 36, 22));
    for &sx in &[-8, -5, -2, 1, 4, 7] {
        c.fill_rect(fx + sx, fy + 2, fx + sx + 2, fy + 4, (74, 78, 92));
    }

    // Animated layered pixel campfire flames.
    let fh = (h / 8).max(6);
    let sway = (time * 9.0).sin() * 1.4;
    for row in 0..fh {
        let u = row as f32 / fh.max(1) as f32;
        let hw = (((1.0 - u) * (fh as f32 * 0.62)).round() as i32).max(0);
        let ox = (sway * u).round() as i32;
        let y = fy - row;
        let outer = if u < 0.35 {
            (226, 72, 28)
        } else if u < 0.7 {
            (248, 128, 34)
        } else {
            (255, 198, 68)
        };
        c.fill_rect(fx + ox - hw, y, fx + ox + hw + 1, y + 1, outer);
        if hw >= 2 {
            let iw = hw - 2;
            c.fill_rect(fx + ox - iw, y, fx + ox + iw + 1, y + 1, (255, 228, 120));
        }
        if hw >= 3 && u < 0.45 {
            c.set(fx + ox, y, 255, 252, 228);
        }
    }

    // Rising pixel ember sparks.
    for i in 0..10u32 {
        let speed = 12.0 + (i % 4) as f32 * 4.5;
        let life = (time * speed + i as f32 * 7.3).rem_euclid((h / 2) as f32);
        let u = life / (h / 2).max(1) as f32;
        let sx = fx + ((time * 3.0 + i as f32 * 1.7).sin() * (2.0 + u * 6.0)) as i32;
        let sy = fy - fh / 2 - life as i32;
        let col = if u < 0.4 {
            (255, 224, 108)
        } else if u < 0.75 {
            (248, 134, 42)
        } else {
            (180, 62, 32)
        };
        c.set(sx, sy, col.0, col.1, col.2);
    }
}

// ---------------------------------------------------------------------------
// 15: Pixel Rainy Window
// ---------------------------------------------------------------------------

fn draw_rainy_window(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    let frame_x = (w / 10).max(4);
    let frame_y = (h / 10).max(4);
    let sill_y = h - (h / 6).max(6);

    // Outside night sky & distant soft city bokeh lights.
    c.bayer_sky(0, sill_y, &[(10, 18, 38), (18, 30, 58), (28, 42, 74)]);
    // Outside skyline silhouettes.
    let mut bx = frame_x;
    let mut idx = 0u32;
    while bx < w - frame_x {
        let hh = hash_u32(idx.wrapping_mul(257) ^ 0x1515);
        let bw = (8 + (hh % 10) as i32).max(5);
        let bh = (h / 5) + ((hh >> 8) % ((h / 3).max(4) as u32)) as i32;
        let top = (sill_y - bh).max(frame_y + 4);
        c.fill_rect(bx, top, bx + bw, sill_y, (12, 16, 30));
        // Distant blurred warm/cyan window blocks.
        if (hh & 1) == 0 {
            let ly = top + 4;
            let col = if (idx % 3) == 0 {
                (248, 188, 108)
            } else if (idx % 3) == 1 {
                (96, 182, 248)
            } else {
                (236, 128, 178)
            };
            c.fill_rect(bx + 2, ly, bx + bw - 2, (ly + 3).min(sill_y), col);
        }
        bx += bw + 1;
        idx += 1;
    }

    // Rain droplets sliding down outside glass panes.
    let drops = (w as u32 / 3).max(18);
    for i in 0..drops {
        let hh = hash_u32(i.wrapping_mul(0x27D4_EB2D) ^ 0x15AA);
        let speed = 28.0 + (hh % 26) as f32;
        let x = frame_x + (hh % ((w - frame_x * 2).max(1) as u32)) as i32;
        let y = frame_y + (((hh >> 8) as f32 + time * speed).rem_euclid((sill_y - frame_y).max(1) as f32)) as i32;
        c.blend(x, y, 198, 226, 255, 0.72);
        c.blend(x, y - 1, 164, 204, 248, 0.45);
        c.blend(x, y - 2, 132, 178, 232, 0.25);
        c.blend(x, y - 3, 108, 154, 214, 0.14);
    }

    // Interior room wall & window mullions.
    let wall = (18, 16, 22);
    let sill_col = (44, 34, 30);
    c.fill_rect(0, 0, w, frame_y, wall);
    c.fill_rect(0, 0, frame_x, h, wall);
    c.fill_rect(w - frame_x, 0, w, h, wall);
    // Center cross mullions.
    c.fill_rect(w / 2 - 1, frame_y, w / 2 + 1, sill_y, (28, 24, 30));
    c.fill_rect(frame_x, (frame_y + sill_y) / 2 - 1, w - frame_x, (frame_y + sill_y) / 2 + 1, (28, 24, 30));
    // Windowsill.
    c.fill_rect(0, sill_y, w, h, (26, 20, 22));
    c.fill_rect(frame_x - 2, sill_y, w - frame_x + 2, sill_y + 2, sill_col);

    // Warm desk lamp on left sill casting Bayer-dithered amber cone.
    let lx = frame_x + (w / 10).max(4);
    let ly = sill_y - (h / 7).max(6);
    for y in ly..sill_y {
        let u = (y - ly) as f32 / (sill_y - ly).max(1) as f32;
        let hw = (3.0 + u * (w as f32 * 0.14)) as i32;
        for x in (lx - hw).max(frame_x)..(lx + hw).min(w - frame_x) {
            let d = (x - lx).abs() as f32 / hw.max(1) as f32;
            let th = (BAYER_4X4[(y as usize) & 3][(x as usize) & 3] as f32 + 0.5) / 16.0;
            if (1.0 - d) * 0.55 > th * 0.65 {
                c.blend(x, y, 255, 196, 108, 0.28 * (1.0 - d * 0.6));
            }
        }
    }
    // Lamp shade & base.
    c.fill_rect(lx - 3, ly - 3, lx + 4, ly, (214, 152, 74));
    c.fill_rect(lx - 2, ly, lx + 3, ly + 1, (255, 224, 148));
    c.fill_rect(lx, ly + 1, lx + 1, sill_y, (72, 58, 48));
    c.fill_rect(lx - 2, sill_y - 1, lx + 3, sill_y, (92, 72, 58));

    // Tiny cozy mug on the right side with animated rising 1px steam.
    let mx = w - frame_x - (w / 8).max(6);
    c.fill_rect(mx, sill_y - 4, mx + 4, sill_y, (218, 212, 206));
    c.set(mx + 4, sill_y - 3, 218, 212, 206);
    c.set(mx + 4, sill_y - 2, 218, 212, 206);
    for s in 0..3 {
        let phase = (time * 2.2 + s as f32 * 1.4).rem_euclid(5.0);
        let sy = sill_y - 5 - phase as i32;
        let sx = mx + 1 + s + ((time * 3.0 + s as f32).sin() * 0.8) as i32;
        c.blend(sx, sy, 232, 226, 222, (1.0 - phase / 5.0) * 0.55);
    }
}

// ---------------------------------------------------------------------------
// 16: Pixel Ocean Sunset
// ---------------------------------------------------------------------------

fn draw_ocean_sunset(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    let horiz_y = (h * 5) / 8;
    c.bayer_sky(
        0,
        horiz_y,
        &[
            (22, 14, 48),
            (72, 24, 78),
            (168, 52, 92),
            (236, 114, 74),
            (252, 186, 98),
        ],
    );
    c.draw_stars(horiz_y / 3, (w as u32 / 8).max(10), 0x1616, time);

    // Retro striped setting sun disc.
    let sx = w / 2;
    let sy = horiz_y - (h / 18);
    let sr = (h / 5).max(8);
    for oy in -sr..=sr {
        let y = sy + oy;
        if y >= horiz_y || y < 0 {
            continue;
        }
        // Horizontal synth stripes across lower sun half.
        if oy > 2 && ((oy + 1) % 3 == 0) {
            continue;
        }
        let hw = ((sr * sr - oy * oy) as f32).max(0.0).sqrt() as i32;
        let u = (oy + sr) as f32 / (sr * 2).max(1) as f32;
        let col = if u < 0.38 {
            (255, 228, 128)
        } else if u < 0.68 {
            (252, 152, 82)
        } else {
            (236, 76, 108)
        };
        c.fill_rect(sx - hw, y, sx + hw + 1, y + 1, col);
    }

    // Ocean gradient + animated golden shimmer reflection bars.
    c.bayer_sky(
        horiz_y,
        h,
        &[(58, 26, 68), (32, 20, 56), (16, 14, 38)],
    );
    for y in horiz_y..h {
        let u = (y - horiz_y) as f32 / (h - horiz_y).max(1) as f32;
        if (y - horiz_y) % 2 == 0 {
            let wave = (time * 2.2 + y as f32 * 0.7).sin() * (2.0 + u * 5.0);
            let hw = ((sr as f32 * (0.95 - u * 0.45)) + wave.abs() * 0.6).max(2.0) as i32;
            let cx = sx + wave as i32;
            let col = if u < 0.35 {
                (252, 166, 98)
            } else {
                (224, 88, 118)
            };
            c.fill_rect(cx - hw, y, cx + hw, y + 1, col);
        }
    }

    // Foreground pixel palm silhouette swaying subtly on left coast.
    let sway = (time * 1.4).sin() * 1.2;
    let base_x = (w / 7).max(8);
    let top_y = horiz_y - (h / 3);
    for i in 0..(h - top_y) {
        let u = 1.0 - (i as f32 / (h - top_y).max(1) as f32);
        let px = base_x + (u * u * 7.0 + sway * u) as i32;
        c.fill_rect(px, top_y + i, px + 2, top_y + i + 1, (16, 10, 26));
    }
    let tx = base_x + (7.0 + sway) as i32;
    for &(dx, dy) in &[
        (-12, -3),
        (-10, 4),
        (12, -4),
        (11, 3),
        (-6, -8),
        (7, -8),
    ] {
        c.draw_line(tx, top_y, tx + dx, top_y + dy, (16, 10, 26));
        c.draw_line(tx, top_y + 1, tx + dx, top_y + dy + 1, (16, 10, 26));
    }
}

// ---------------------------------------------------------------------------
// 17: Pixel Space Station
// ---------------------------------------------------------------------------

fn draw_space_station(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    c.fill_rect(0, 0, w, h, (5, 7, 16));
    c.draw_stars(h, (w as u32 / 2).max(32), 0x1717, time);

    // Curved pixel Earth limb rising from bottom right with cyan atmosphere glow.
    let ex = (w * 3) / 5;
    let ey = h + (h * 4) / 5;
    let er = (h * 5) / 4;
    let er_sq = er * er;
    let atm_sq = (er + 3) * (er + 3);
    let drift = (time * 3.2) as i32;
    for y in (h / 3)..h {
        let dy = y - ey;
        let dy2 = dy * dy;
        for x in 0..w {
            let dx = x - ex;
            let d2 = dx * dx + dy2;
            if d2 <= er_sq {
                // Longitude spreads out towards the edge, which makes it look round.
                let depth = (((er_sq - d2) as f32).sqrt() / er as f32).max(0.12);
                let (u, v) = ((dx as f32 / depth * 0.030) + drift as f32 * 0.030, dy as f32 * 0.075);
                let dither = BAYER_4X4[(y & 3) as usize][(x & 3) as usize] as f32 / 16.0 - 0.5;
                let land = fbm2(u, v, 0x17A, 3) + dither * 0.05;
                let cloud = fbm2(u * 1.5 + 9.0, v * 2.3, 0x17B, 2) + dither * 0.12;
                let mut col = if cloud > 0.66 {
                    (214, 232, 248)
                } else if land > 0.60 {
                    (118, 134, 84)
                } else if land > 0.51 {
                    (46, 128, 92)
                } else if land > 0.47 {
                    (52, 140, 196)
                } else {
                    (24, 78, 164)
                };
                // Night side on the left.
                let shade = (dx as f32 / w as f32 + 0.62 + dither * 0.16) * 1.9;
                let k = if shade > 1.0 { 1.0 } else if shade > 0.62 { 0.72 } else if shade > 0.3 { 0.46 } else { 0.26 };
                col = ((col.0 as f32 * k) as u8, (col.1 as f32 * k) as u8, (col.2 as f32 * k) as u8);
                c.set(x, y, col.0, col.1, col.2);
            } else if d2 <= atm_sq {
                c.set(x, y, 96, 198, 255);
            }
        }
    }

    // Tiny drifting orbital satellite silhouette with solar wings.
    let sat_x = ((time * 8.0) + 12.0).rem_euclid((w + 20) as f32) as i32 - 10;
    let sat_y = h / 4 + ((time * 0.8).sin() * 2.0) as i32;
    c.fill_rect(sat_x - 3, sat_y, sat_x - 1, sat_y + 1, (68, 134, 214));
    c.set(sat_x, sat_y, 210, 218, 228);
    c.fill_rect(sat_x + 1, sat_y, sat_x + 3, sat_y + 1, (68, 134, 214));

    // Heavy beveled station viewport frame + bottom LED console bar.
    let b = (h / 11).max(3);
    let hull = (22, 26, 38);
    let bevel = (44, 52, 72);
    c.fill_rect(0, 0, w, b, hull);
    c.fill_rect(0, 0, b, h, hull);
    c.fill_rect(w - b, 0, w, h, hull);
    c.fill_rect(0, h - b * 2, w, h, hull);
    c.fill_rect(b, b, w - b, b + 1, bevel);
    c.fill_rect(b, h - b * 2, w - b, h - b * 2 + 1, bevel);

    // Subtle blinking console status LEDs.
    for i in 0..6 {
        let lx = b + 6 + i * (w / 9).max(5);
        let ly = h - b - 1;
        let on = (((time * (1.2 + i as f32 * 0.4)) as u32 + i as u32) & 1) == 0;
        let col = if !on {
            (46, 52, 68)
        } else if i % 3 == 0 {
            (96, 165, 250)
        } else if i % 3 == 1 {
            (251, 191, 36)
        } else {
            (226, 232, 240)
        };
        c.fill_rect(lx, ly, lx + 2, ly + 1, col);
    }
}

// ---------------------------------------------------------------------------
// 18: Pixel Retro Arcade (Outrun)
// ---------------------------------------------------------------------------

fn draw_arcade(c: &mut PxCanvas, time: f32) {
    let w = c.w;
    let h = c.h;
    let horiz_y = (h * 5) / 9;
    c.bayer_sky(
        0,
        horiz_y,
        &[(14, 6, 34), (38, 12, 68), (92, 22, 112), (172, 48, 134)],
    );
    c.draw_stars(horiz_y / 2, (w as u32 / 5).max(16), 0x1818, time);

    // Glowing segmented horizon sun.
    let sx = w / 2;
    let sy = horiz_y - (h / 18);
    let sr = (h / 5).max(7);
    for oy in -sr..=sr {
        let y = sy + oy;
        if y < 0 || y >= horiz_y {
            continue;
        }
        if oy > 1 && (oy % 3 == 0) {
            continue;
        }
        let hw = ((sr * sr - oy * oy) as f32).max(0.0).sqrt() as i32;
        let u = (oy + sr) as f32 / (sr * 2).max(1) as f32;
        let col = if u < 0.45 {
            (255, 214, 92)
        } else {
            (236, 72, 184)
        };
        c.fill_rect(sx - hw, y, sx + hw + 1, y + 1, col);
    }

    // Twin wireframe mountain silhouettes along horizon.
    for x in 0..w {
        let d = (x as f32 / w.max(1) as f32 - 0.5).abs();
        let peak = ((d - 0.14).max(0.0) * 2.4).min(1.0);
        let jag = ((x as f32 * 0.23).sin().abs() * 0.35 + (x as f32 * 0.11).cos().abs() * 0.25) * peak;
        let mh = (jag * (h as f32 * 0.36)) as i32;
        let top = (horiz_y - mh).max(0);
        c.fill_rect(x, top, x + 1, horiz_y, (20, 10, 44));
        if mh > 0 {
            c.set(x, top, 232, 121, 249);
        }
    }

    // Ground grid scrolling smoothly forward.
    c.fill_rect(0, horiz_y, w, h, (14, 6, 30));
    let scroll = (time * 1.6).fract();
    for g in 0..10 {
        let u = (g as f32 + scroll) / 10.0;
        let y = horiz_y + ((u * u) * (h - horiz_y) as f32) as i32;
        if y < h {
            let col = if u > 0.5 {
                (232, 121, 249)
            } else {
                (148, 56, 178)
            };
            c.fill_rect(0, y, w, y + 1, col);
        }
    }
    let rays = 11;
    for r in -rays..=rays {
        let bx = sx + r * (w / 6).max(10);
        c.draw_line(sx, horiz_y, bx, h - 1, (192, 68, 224));
    }
    // Crisp glowing horizon seam.
    c.fill_rect(0, horiz_y, w, horiz_y + 1, (96, 228, 255));

    // Subtle CRT scanlines on alternating rows.
    for y in (1..h).step_by(2) {
        for x in 0..w {
            c.blend(x, y, 0, 0, 0, 0.14);
        }
    }
}
