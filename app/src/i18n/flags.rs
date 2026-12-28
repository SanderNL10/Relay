//! Pure-Rust 40x28 RGBA flag rasterizer for all 29 supported languages.
//! Windows Segoe UI Emoji omits country flag glyphs, so rendering crisp vector-style
//! flag bitmaps ensures every language row shows a recognizable color flag.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;

const W: usize = 40;
const H: usize = 28;

thread_local! {
    static CACHE: RefCell<HashMap<&'static str, Image>> = RefCell::new(HashMap::new());
}

#[inline]
fn rgb(hex: u32) -> [u8; 3] {
    [
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    ]
}

#[inline]
fn set_px(buf: &mut [u8], x: usize, y: usize, c: [u8; 3]) {
    if x < W && y < H {
        let i = (y * W + x) * 4;
        buf[i] = c[0];
        buf[i + 1] = c[1];
        buf[i + 2] = c[2];
        buf[i + 3] = 255;
    }
}

fn fill_rect(buf: &mut [u8], x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3]) {
    let x1 = x1.min(W);
    let y1 = y1.min(H);
    for y in y0..y1 {
        for x in x0..x1 {
            set_px(buf, x, y, c);
        }
    }
}

fn fill_h_stripes(buf: &mut [u8], colors: &[u32]) {
    let n = colors.len();
    for y in 0..H {
        let idx = (y * n) / H;
        let c = rgb(colors[idx.min(n - 1)]);
        for x in 0..W {
            set_px(buf, x, y, c);
        }
    }
}

fn fill_v_stripes(buf: &mut [u8], colors: &[u32]) {
    let n = colors.len();
    for x in 0..W {
        let idx = (x * n) / W;
        let c = rgb(colors[idx.min(n - 1)]);
        for y in 0..H {
            set_px(buf, x, y, c);
        }
    }
}

fn fill_circle(buf: &mut [u8], cx: f32, cy: f32, r: f32, c: [u8; 3]) {
    let r2 = r * r;
    for y in 0..H {
        let dy = y as f32 + 0.5 - cy;
        for x in 0..W {
            let dx = x as f32 + 0.5 - cx;
            if dx * dx + dy * dy <= r2 {
                set_px(buf, x, y, c);
            }
        }
    }
}

fn draw_line(buf: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, half_w: f32, c: [u8; 3]) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len2 = dx * dx + dy * dy;
    let hw2 = half_w * half_w;
    for y in 0..H {
        let py = y as f32 + 0.5;
        for x in 0..W {
            let px = x as f32 + 0.5;
            let t = if len2 > 0.0 {
                (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let nx = x0 + t * dx;
            let ny = y0 + t * dy;
            let ddx = px - nx;
            let ddy = py - ny;
            if ddx * ddx + ddy * ddy <= hw2 {
                set_px(buf, x, y, c);
            }
        }
    }
}

fn draw_star(buf: &mut [u8], cx: f32, cy: f32, outer_r: f32, inner_r: f32, c: [u8; 3]) {
    let mut pts = [(0.0f32, 0.0f32); 10];
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        pts[i] = (cx + r * angle.cos(), cy + r * angle.sin());
    }
    let min_y = ((cy - outer_r - 1.0).max(0.0)) as usize;
    let max_y = ((cy + outer_r + 1.0).min(H as f32)) as usize;
    let min_x = ((cx - outer_r - 1.0).max(0.0)) as usize;
    let max_x = ((cx + outer_r + 1.0).min(W as f32)) as usize;
    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let mut inside = false;
            let mut j = 9;
            for i in 0..10 {
                let (xi, yi) = pts[i];
                let (xj, yj) = pts[j];
                if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
                    inside = !inside;
                }
                j = i;
            }
            if inside {
                set_px(buf, x, y, c);
            }
        }
    }
}

fn render_flag(code: &str) -> Vec<u8> {
    let mut buf = vec![0u8; W * H * 4];
    match code {
        // US flag (English)
        "en" => {
            for y in 0..H {
                let stripe = (y * 13) / H;
                let c = rgb(if stripe % 2 == 0 { 0xB22234 } else { 0xFFFFFF });
                for x in 0..W {
                    set_px(&mut buf, x, y, c);
                }
            }
            fill_rect(&mut buf, 0, 0, 17, 15, rgb(0x3C3B6E));
            let white = rgb(0xFFFFFF);
            for row in 0..5 {
                let cols = if row % 2 == 0 { 5 } else { 4 };
                let y = 2 + row * 3;
                for col in 0..cols {
                    let x = if row % 2 == 0 {
                        2 + col * 3
                    } else {
                        3 + col * 3
                    };
                    set_px(&mut buf, x, y, white);
                }
            }
        }
        // China (Simplified)
        "zh-CN" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xDE2910));
            let gold = rgb(0xFFDE00);
            draw_star(&mut buf, 7.5, 7.5, 4.2, 1.6, gold);
            draw_star(&mut buf, 13.5, 3.5, 1.4, 0.6, gold);
            draw_star(&mut buf, 16.0, 6.2, 1.4, 0.6, gold);
            draw_star(&mut buf, 15.8, 9.8, 1.4, 0.6, gold);
            draw_star(&mut buf, 13.5, 12.2, 1.4, 0.6, gold);
        }
        // Taiwan (Traditional Chinese)
        "zh-TW" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xFE0000));
            fill_rect(&mut buf, 0, 0, 20, 14, rgb(0x000095));
            let white = rgb(0xFFFFFF);
            draw_star(&mut buf, 10.0, 7.0, 4.2, 2.0, white);
            fill_circle(&mut buf, 10.0, 7.0, 2.2, white);
        }
        // Japan
        "ja" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xFFFFFF));
            fill_circle(&mut buf, 20.0, 14.0, 7.5, rgb(0xBC002D));
        }
        // South Korea
        "ko" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xFFFFFF));
            // Taegeuk circle
            let cx = 20.0f32;
            let cy = 14.0f32;
            let r = 6.5f32;
            for y in 0..H {
                let dy = y as f32 + 0.5 - cy;
                for x in 0..W {
                    let dx = x as f32 + 0.5 - cx;
                    if dx * dx + dy * dy <= r * r {
                        let c = if dy < 0.0 { 0xCD2E3A } else { 0x0047A0 };
                        set_px(&mut buf, x, y, rgb(c));
                    }
                }
            }
            fill_circle(&mut buf, cx - 3.25, cy, 3.25, rgb(0xCD2E3A));
            fill_circle(&mut buf, cx + 3.25, cy, 3.25, rgb(0x0047A0));
            let blk = rgb(0x111111);
            draw_line(&mut buf, 6.0, 9.0, 10.5, 4.5, 1.1, blk);
            draw_line(&mut buf, 29.5, 4.5, 34.0, 9.0, 1.1, blk);
            draw_line(&mut buf, 6.0, 19.0, 10.5, 23.5, 1.1, blk);
            draw_line(&mut buf, 29.5, 23.5, 34.0, 19.0, 1.1, blk);
        }
        // Russia
        "ru" => fill_h_stripes(&mut buf, &[0xFFFFFF, 0x0039A6, 0xD52B1E]),
        // Poland
        "pl" => fill_h_stripes(&mut buf, &[0xFFFFFF, 0xDC143C]),
        // Ukraine
        "uk" => fill_h_stripes(&mut buf, &[0x005BBB, 0xFFD500]),
        // Czechia
        "cs" => {
            fill_h_stripes(&mut buf, &[0xFFFFFF, 0xD7141A]);
            let blue = rgb(0x11457E);
            for y in 0..H {
                let dist = ((y as f32 + 0.5) - H as f32 * 0.5).abs();
                let max_x = ((1.0 - dist / (H as f32 * 0.5)) * 20.0) as usize;
                for x in 0..max_x.min(W) {
                    set_px(&mut buf, x, y, blue);
                }
            }
        }
        // Bulgaria
        "bg" => fill_h_stripes(&mut buf, &[0xFFFFFF, 0x00966E, 0xD62612]),
        // Germany
        "de" => fill_h_stripes(&mut buf, &[0x111111, 0xDD0000, 0xFFCE00]),
        // France
        "fr" => fill_v_stripes(&mut buf, &[0x002395, 0xFFFFFF, 0xED2939]),
        // Netherlands
        "nl" => fill_h_stripes(&mut buf, &[0xAE1C28, 0xFFFFFF, 0x21468B]),
        // Hungary
        "hu" => fill_h_stripes(&mut buf, &[0xCD2A3E, 0xFFFFFF, 0x436F4D]),
        // Greece
        "el" => {
            fill_h_stripes(
                &mut buf,
                &[
                    0x0D5EAF, 0xFFFFFF, 0x0D5EAF, 0xFFFFFF, 0x0D5EAF, 0xFFFFFF, 0x0D5EAF, 0xFFFFFF,
                    0x0D5EAF,
                ],
            );
            fill_rect(&mut buf, 0, 0, 16, 16, rgb(0x0D5EAF));
            fill_rect(&mut buf, 6, 0, 10, 16, rgb(0xFFFFFF));
            fill_rect(&mut buf, 0, 6, 16, 10, rgb(0xFFFFFF));
        }
        // Spain
        "es" => {
            fill_h_stripes(&mut buf, &[0xAA151B, 0xF1BF00, 0xF1BF00, 0xAA151B]);
            fill_rect(&mut buf, 9, 10, 15, 18, rgb(0xAA151B));
            fill_rect(&mut buf, 10, 11, 14, 17, rgb(0xF1BF00));
            fill_rect(&mut buf, 11, 12, 13, 16, rgb(0xFFFFFF));
        }
        // Italy
        "it" => fill_v_stripes(&mut buf, &[0x009246, 0xFFFFFF, 0xCE2B37]),
        // Portugal (Brazil flag)
        "pt" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0x009C3B));
            let yellow = rgb(0xFFDF00);
            for y in 0..H {
                let dy = ((y as f32 + 0.5) - 14.0).abs() / 11.0;
                if dy <= 1.0 {
                    let hw = (1.0 - dy) * 16.0;
                    let x0 = (20.0 - hw).max(0.0) as usize;
                    let x1 = (20.0 + hw).min(W as f32) as usize;
                    for x in x0..x1 {
                        set_px(&mut buf, x, y, yellow);
                    }
                }
            }
            fill_circle(&mut buf, 20.0, 14.0, 5.8, rgb(0x002776));
            draw_line(&mut buf, 14.5, 12.6, 25.5, 15.2, 0.9, rgb(0xFFFFFF));
        }
        // Romania
        "ro" => fill_v_stripes(&mut buf, &[0x002B7F, 0xFCD116, 0xCE1126]),
        // Sweden
        "sv" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0x006AA7));
            fill_rect(&mut buf, 12, 0, 17, H, rgb(0xFECC00));
            fill_rect(&mut buf, 0, 11, W, 17, rgb(0xFECC00));
        }
        // Denmark
        "da" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xC60C30));
            fill_rect(&mut buf, 12, 0, 16, H, rgb(0xFFFFFF));
            fill_rect(&mut buf, 0, 12, W, 16, rgb(0xFFFFFF));
        }
        // Norway
        "no" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xBA0C2F));
            fill_rect(&mut buf, 11, 0, 18, H, rgb(0xFFFFFF));
            fill_rect(&mut buf, 0, 10, W, 18, rgb(0xFFFFFF));
            fill_rect(&mut buf, 13, 0, 16, H, rgb(0x00205B));
            fill_rect(&mut buf, 0, 12, W, 16, rgb(0x00205B));
        }
        // Finland
        "fi" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xFFFFFF));
            fill_rect(&mut buf, 11, 0, 17, H, rgb(0x003580));
            fill_rect(&mut buf, 0, 11, W, 17, rgb(0x003580));
        }
        // Turkey
        "tr" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xE30A17));
            fill_circle(&mut buf, 16.0, 14.0, 6.8, rgb(0xFFFFFF));
            fill_circle(&mut buf, 18.0, 14.0, 5.4, rgb(0xE30A17));
            draw_star(&mut buf, 25.0, 14.0, 3.2, 1.3, rgb(0xFFFFFF));
        }
        // Saudi Arabia (Arabic)
        "ar" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0x006C35));
            let white = rgb(0xFFFFFF);
            fill_rect(&mut buf, 10, 9, 30, 12, white);
            fill_rect(&mut buf, 12, 18, 28, 20, white);
            fill_rect(&mut buf, 25, 16, 27, 22, white);
        }
        // India (Hindi)
        "hi" => {
            fill_h_stripes(&mut buf, &[0xFF9933, 0xFFFFFF, 0x138808]);
            fill_circle(&mut buf, 20.0, 14.0, 3.4, rgb(0x000080));
            fill_circle(&mut buf, 20.0, 14.0, 2.3, rgb(0xFFFFFF));
            fill_circle(&mut buf, 20.0, 14.0, 0.9, rgb(0x000080));
        }
        // Vietnam
        "vi" => {
            fill_rect(&mut buf, 0, 0, W, H, rgb(0xDA251D));
            draw_star(&mut buf, 20.0, 14.0, 7.2, 2.8, rgb(0xFFFF00));
        }
        // Thailand
        "th" => fill_h_stripes(
            &mut buf,
            &[0xA51931, 0xF4F5F8, 0x2D2A4A, 0x2D2A4A, 0xF4F5F8, 0xA51931],
        ),
        // Indonesia
        "id" => fill_h_stripes(&mut buf, &[0xCE1126, 0xFFFFFF]),
        _ => fill_rect(&mut buf, 0, 0, W, H, rgb(0x44444A)),
    }

    // Apply subtle 4px rounded corners and a 1px hairline border so flags sit cleanly on dark UI.
    let rad = 4.0f32;
    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = if fx < rad {
                rad - fx
            } else if fx > W as f32 - rad {
                fx - (W as f32 - rad)
            } else {
                0.0
            };
            let dy = if fy < rad {
                rad - fy
            } else if fy > H as f32 - rad {
                fy - (H as f32 - rad)
            } else {
                0.0
            };
            let dist = (dx * dx + dy * dy).sqrt();
            let i = (y * W + x) * 4;
            if dist > rad + 0.5 {
                buf[i + 3] = 0;
            } else if dist > rad - 0.5 {
                let cov = (rad + 0.5 - dist).clamp(0.0, 1.0);
                buf[i + 3] = (255.0 * cov) as u8;
            } else if x == 0 || x == W - 1 || y == 0 || y == H - 1 {
                // Subtle light hairline so dark/white bands stay crisp on dark backgrounds.
                buf[i] = ((buf[i] as u16 * 221 + 255 * 34) / 255) as u8;
                buf[i + 1] = ((buf[i + 1] as u16 * 221 + 255 * 34) / 255) as u8;
                buf[i + 2] = ((buf[i + 2] as u16 * 221 + 255 * 34) / 255) as u8;
            }
        }
    }
    buf
}

pub fn clear_cache() {
    CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        map.clear();
        map.shrink_to_fit();
    });
}

pub fn flag_image(code: &'static str) -> Image {
    CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(img) = map.get(code) {
            return img.clone();
        }
        let rgba = render_flag(code);
        let px = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, W as u32, H as u32);
        let img = Image::from_rgba8(px);
        map.insert(code, img.clone());
        img
    })
}

#[cfg(test)]
pub fn flag_rgba(code: &str) -> Vec<u8> {
    render_flag(code)
}
