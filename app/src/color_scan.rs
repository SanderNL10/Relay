//! Fast Win32 RGB pixel sampling and region color scanning via CreateDIBSection + BitBlt.
//! Zero extra crate dependencies; works in the same physical virtual-screen coordinate space
//! as `GetCursorPos`, `PickOverlay`, and `move_mouse_abs`.

use std::ptr;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[inline]
pub fn unpack_rgb(px: u32) -> (u8, u8, u8) {
    (
        ((px >> 16) & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        (px & 0xFF) as u8,
    )
}

#[cfg(test)]
#[inline]
pub fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn colors_match(a: (u8, u8, u8), b: (u8, u8, u8), tol: u8) -> bool {
    a.0.abs_diff(b.0) <= tol && a.1.abs_diff(b.1) <= tol && a.2.abs_diff(b.2) <= tol
}

#[cfg(test)]
pub fn format_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

pub fn virtual_screen_bounds() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    }
}

pub struct PixelScanner {
    screen_dc: HDC,
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl PixelScanner {
    pub fn new() -> Option<Self> {
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(ptr::null_mut(), screen_dc);
                return None;
            }
            Some(Self {
                screen_dc,
                mem_dc,
                bmp: ptr::null_mut(),
                old_bmp: ptr::null_mut(),
                bits: ptr::null_mut(),
                w: 0,
                h: 0,
            })
        }
    }

    fn ensure_surface(&mut self, w: i32, h: i32) -> bool {
        if self.w == w && self.h == h && !self.bmp.is_null() && !self.bits.is_null() {
            return true;
        }
        unsafe {
            if !self.old_bmp.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
                self.old_bmp = ptr::null_mut();
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp as _);
                self.bmp = ptr::null_mut();
                self.bits = ptr::null_mut();
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut std::ffi::c_void = ptr::null_mut();
            let bmp = CreateDIBSection(
                self.mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                self.w = 0;
                self.h = 0;
                return false;
            }
            self.old_bmp = SelectObject(self.mem_dc, bmp as _);
            self.bmp = bmp;
            self.bits = bits as *mut u32;
            self.w = w;
            self.h = h;
            true
        }
    }

    /// Captures a rectangle into the internal DIB and returns the pixel slice (`0xXXRRGGBB`).
    fn capture(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<&[u32]> {
        if w <= 0 || h <= 0 || !self.ensure_surface(w, h) {
            return None;
        }
        unsafe {
            let ok = BitBlt(self.mem_dc, 0, 0, w, h, self.screen_dc, x, y, SRCCOPY);
            if ok == 0 {
                return None;
            }
            GdiFlush();
            Some(std::slice::from_raw_parts(self.bits, (w * h) as usize))
        }
    }

    /// Scans `(x, y, w, h)` for `tmpl` using sparse high-contrast anchor matching,
    /// skipping any candidate overlapping Relay's own window. Returns screen center `(cx, cy)`.
    pub fn find_template(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        tmpl: &ImageTemplate,
        tol: u8,
    ) -> Option<(i32, i32)> {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let x0 = x.clamp(vx, vx + vw - 1);
        let y0 = y.clamp(vy, vy + vh - 1);
        let x1 = (x + w).clamp(x0 + 1, vx + vw);
        let y1 = (y + h).clamp(y0 + 1, vy + vh);
        let cw = (x1 - x0).min(3840);
        let ch = (y1 - y0).min(2160);
        let buf = self.capture(x0, y0, cw, ch)?;
        let tw = tmpl.w as i32;
        let th = tmpl.h as i32;
        let is_self = |rx: i32, ry: i32| {
            let cx = rx + tw / 2;
            let cy = ry + th / 2;
            crate::win32_input::is_point_in_own_window(cx, cy)
                || crate::win32_input::is_point_in_own_window(rx, ry)
                || crate::win32_input::is_point_in_own_window(rx + tw - 1, ry + th - 1)
        };
        find_template_in_buffer(buf, cw as usize, ch as usize, x0, y0, tmpl, tol, is_self)
    }
}

impl Drop for PixelScanner {
    fn drop(&mut self) {
        unsafe {
            if !self.old_bmp.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp as _);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.is_null() {
                ReleaseDC(ptr::null_mut(), self.screen_dc);
            }
        }
    }
}

/// One-shot clean virtual-screen capture taken BEFORE showing `PickOverlay` so overlay chrome
/// never contaminates eyedropper RGB samples.
pub struct ScreenSnapshot {
    pub vx: i32,
    pub vy: i32,
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u32>,
}

impl ScreenSnapshot {
    pub fn capture() -> Option<Self> {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let mut scanner = PixelScanner::new()?;
        let slice = scanner.capture(vx, vy, vw, vh)?;
        Some(Self {
            vx,
            vy,
            w: vw,
            h: vh,
            pixels: slice.to_vec(),
        })
    }

    /// Crops a dragged rectangle and smartly auto-trims uniform outer margin around the
    /// foreground button/popup so slightly loose drags still snap tightly onto the object.
    pub fn crop_template_auto_trim(
        &self,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
    ) -> Option<(ImageTemplate, bool)> {
        const MAX_RAW_DIM: usize = 512;
        let x0 = (sx - self.vx).clamp(0, self.w - 1);
        let y0 = (sy - self.vy).clamp(0, self.h - 1);
        let x1 = (sx + sw - self.vx).clamp(x0, self.w);
        let y1 = (sy + sh - self.vy).clamp(y0, self.h);
        let rw = ((x1 - x0) as usize).min(MAX_RAW_DIM);
        let rh = ((y1 - y0) as usize).min(MAX_RAW_DIM);
        if rw < MIN_TEMPLATE_DIM || rh < MIN_TEMPLATE_DIM {
            return None;
        }
        let mut raw = Vec::with_capacity(rw * rh);
        let stride = self.w as usize;
        for yy in 0..rh {
            let row = (y0 as usize + yy) * stride + x0 as usize;
            raw.extend_from_slice(&self.pixels[row..row + rw]);
        }
        let (tx0, ty0, tw, th, trimmed) = auto_trim_bounds(&raw, rw, rh);
        // Center-clamp to MAX_TEMPLATE_DIM if still larger
        let fw = tw.min(MAX_TEMPLATE_DIM);
        let fh = th.min(MAX_TEMPLATE_DIM);
        let fx0 = tx0 + (tw - fw) / 2;
        let fy0 = ty0 + (th - fh) / 2;
        let mut out = Vec::with_capacity(fw * fh);
        for yy in 0..fh {
            let row = (fy0 + yy) * rw + fx0;
            out.extend_from_slice(&raw[row..row + fw]);
        }
        ImageTemplate::from_pixels(fw, fh, out).map(|t| (t, trimmed))
    }
}

/// Detects uniform outer background from the 4 border edges and tightly snaps to the foreground
/// object inside `(w, h)`. Returns `(x0, y0, tw, th, trimmed)`.
pub fn auto_trim_bounds(pixels: &[u32], w: usize, h: usize) -> (usize, usize, usize, usize, bool) {
    if w < MIN_TEMPLATE_DIM || h < MIN_TEMPLATE_DIM || pixels.len() < w * h {
        return (0, 0, w, h, false);
    }
    let mut rs = Vec::with_capacity((w + h) * 2);
    let mut gs = Vec::with_capacity((w + h) * 2);
    let mut bs = Vec::with_capacity((w + h) * 2);
    let mut push_px = |px: u32| {
        let (r, g, b) = unpack_rgb(px);
        rs.push(r);
        gs.push(g);
        bs.push(b);
    };
    for x in 0..w {
        push_px(pixels[x]);
        push_px(pixels[(h - 1) * w + x]);
    }
    for y in 1..h.saturating_sub(1) {
        push_px(pixels[y * w]);
        push_px(pixels[y * w + (w - 1)]);
    }
    if rs.is_empty() {
        return (0, 0, w, h, false);
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    let bg = (rs[mid], gs[mid], bs[mid]);

    const BG_TOL: u8 = 22;
    const FG_TOL: u8 = 26;
    let uniform_border = rs
        .iter()
        .zip(gs.iter())
        .zip(bs.iter())
        .filter(|&((&r, &g), &b)| channel_max_diff((r, g, b), bg) <= BG_TOL)
        .count();
    if uniform_border * 100 < rs.len() * 60 {
        return (0, 0, w, h, false);
    }

    let mut row_fg = vec![0usize; h];
    let mut col_fg = vec![0usize; w];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if channel_max_diff(unpack_rgb(pixels[row + x]), bg) > FG_TOL {
                row_fg[y] += 1;
                col_fg[x] += 1;
            }
        }
    }
    let min_row = (w / 50).max(2);
    let min_col = (h / 50).max(2);
    let (Some(y0), Some(y1)) = (
        row_fg.iter().position(|&c| c >= min_row),
        row_fg.iter().rposition(|&c| c >= min_row),
    ) else {
        return (0, 0, w, h, false);
    };
    let (Some(x0), Some(x1)) = (
        col_fg.iter().position(|&c| c >= min_col),
        col_fg.iter().rposition(|&c| c >= min_col),
    ) else {
        return (0, 0, w, h, false);
    };
    let px0 = x0.saturating_sub(2);
    let py0 = y0.saturating_sub(2);
    let px1 = (x1 + 2).min(w - 1);
    let py1 = (y1 + 2).min(h - 1);
    let tw = px1 - px0 + 1;
    let th = py1 - py0 + 1;
    if tw < MIN_TEMPLATE_DIM || th < MIN_TEMPLATE_DIM {
        return (0, 0, w, h, false);
    }
    if tw * 100 >= w * 92 && th * 100 >= h * 92 {
        return (0, 0, w, h, false);
    }
    (px0, py0, tw, th, true)
}

pub const MAX_TEMPLATE_DIM: usize = 256;
pub const MIN_TEMPLATE_DIM: usize = 10;
const MAX_ANCHORS: usize = 32;
const FAST_REJECT_ANCHORS: usize = 3;
const MATCH_PCT: usize = 85;
const TEMPLATE_FILENAME: &str = "color_template.bin";
const MAX_TEMPLATE_BYTES: u64 = 8 + (MAX_TEMPLATE_DIM * MAX_TEMPLATE_DIM * 4) as u64;

#[derive(Clone, Debug)]
pub struct ImageTemplate {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
    pub anchors: Vec<(usize, usize, (u8, u8, u8))>,
}

impl ImageTemplate {
    pub fn from_pixels(w: usize, h: usize, pixels: Vec<u32>) -> Option<Self> {
        if w == 0 || h == 0 || w > MAX_TEMPLATE_DIM || h > MAX_TEMPLATE_DIM || pixels.len() != w * h
        {
            return None;
        }
        let anchors = build_anchors(w, h, &pixels);
        Some(Self {
            w,
            h,
            pixels,
            anchors,
        })
    }

    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.pixels.len() * 4);
        for &px in &self.pixels {
            let (r, g, b) = unpack_rgb(px);
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        rgba
    }
}

fn channel_max_diff(a: (u8, u8, u8), b: (u8, u8, u8)) -> u8 {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(a.2.abs_diff(b.2))
}

fn l1_diff(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    a.0.abs_diff(b.0) as u32 + a.1.abs_diff(b.1) as u32 + a.2.abs_diff(b.2) as u32
}

fn build_anchors(w: usize, h: usize, pixels: &[u32]) -> Vec<(usize, usize, (u8, u8, u8))> {
    if w * h <= MAX_ANCHORS {
        return (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y, unpack_rgb(pixels[y * w + x]))))
            .collect();
    }
    let cols = ((MAX_ANCHORS as f64 * w as f64 / h as f64).sqrt().round() as usize)
        .clamp(1, w.min(8));
    let rows = ((MAX_ANCHORS + cols - 1) / cols).clamp(1, h.min(8));

    let mut cands: Vec<(usize, usize, (u8, u8, u8), u32)> = Vec::with_capacity(cols * rows);
    for gy in 0..rows {
        let y0 = gy * h / rows;
        let y1 = ((gy + 1) * h / rows).max(y0 + 1).min(h);
        let cy = (y0 + y1) / 2;
        for gx in 0..cols {
            let x0 = gx * w / cols;
            let x1 = ((gx + 1) * w / cols).max(x0 + 1).min(w);
            let cx = (x0 + x1) / 2;
            let mut best = (cx, cy, unpack_rgb(pixels[cy * w + cx]), 0u32, usize::MAX);
            for y in y0..y1 {
                let ym = y.saturating_sub(1);
                let yp = (y + 1).min(h - 1);
                for x in x0..x1 {
                    let xm = x.saturating_sub(1);
                    let xp = (x + 1).min(w - 1);
                    let rgb = unpack_rgb(pixels[y * w + x]);
                    let score = l1_diff(rgb, unpack_rgb(pixels[y * w + xm]))
                        + l1_diff(rgb, unpack_rgb(pixels[y * w + xp]))
                        + l1_diff(rgb, unpack_rgb(pixels[ym * w + x]))
                        + l1_diff(rgb, unpack_rgb(pixels[yp * w + x]));
                    let dist = x.abs_diff(cx) + y.abs_diff(cy);
                    if score > best.3 || (score == best.3 && dist < best.4) {
                        best = (x, y, rgb, score, dist);
                    }
                }
            }
            cands.push((best.0, best.1, best.2, best.3));
        }
    }

    // Sort by contrast descending, then promote 3 maximally distinct anchors to front for fast reject.
    cands.sort_by(|a, b| b.3.cmp(&a.3));
    let mut out: Vec<(usize, usize, (u8, u8, u8))> = Vec::with_capacity(MAX_ANCHORS);
    if cands.is_empty() {
        return out;
    }
    let first = cands.remove(0);
    out.push((first.0, first.1, first.2));

    for _ in 1..FAST_REJECT_ANCHORS {
        if cands.is_empty() {
            break;
        }
        let pick_idx = cands
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| {
                let distinct = out
                    .iter()
                    .all(|a| channel_max_diff(c.2, a.2) >= 24) as u32;
                let min_d2 = out
                    .iter()
                    .map(|a| {
                        let dx = c.0 as isize - a.0 as isize;
                        let dy = c.1 as isize - a.1 as isize;
                        (dx * dx + dy * dy) as usize
                    })
                    .min()
                    .unwrap_or(0);
                (distinct, c.3, min_d2)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        let chosen = cands.remove(pick_idx);
        out.push((chosen.0, chosen.1, chosen.2));
    }
    for c in cands.into_iter().take(MAX_ANCHORS - out.len()) {
        out.push((c.0, c.1, c.2));
    }
    out
}

pub fn find_template_in_buffer<F>(
    buf: &[u32],
    bw: usize,
    bh: usize,
    origin_x: i32,
    origin_y: i32,
    tmpl: &ImageTemplate,
    tol: u8,
    mut is_excluded: F,
) -> Option<(i32, i32)>
where
    F: FnMut(i32, i32) -> bool,
{
    if tmpl.w == 0
        || tmpl.h == 0
        || tmpl.anchors.is_empty()
        || bw < tmpl.w
        || bh < tmpl.h
        || buf.len() < bw * bh
    {
        return None;
    }
    let n = tmpl.anchors.len().min(MAX_ANCHORS);
    let mut off = [(0usize, (0u8, 0u8, 0u8)); MAX_ANCHORS];
    for (i, &(dx, dy, rgb)) in tmpl.anchors.iter().take(n).enumerate() {
        off[i] = (dy * bw + dx, rgb);
    }
    let fast = n.min(FAST_REJECT_ANCHORS);
    let min_matches = (n * MATCH_PCT + 99) / 100;
    let max_misses = n - min_matches;
    let max_x = bw - tmpl.w;
    let max_y = bh - tmpl.h;
    let half_w = (tmpl.w / 2) as i32;
    let half_h = (tmpl.h / 2) as i32;

    let mut y = 0;
    while y <= max_y {
        let row = y * bw;
        let mut x = 0;
        while x <= max_x {
            let base = row + x;
            let mut fast_ok = true;
            for &(o, rgb) in &off[..fast] {
                if !colors_match(unpack_rgb(buf[base + o]), rgb, tol) {
                    fast_ok = false;
                    break;
                }
            }
            if fast_ok {
                let mut misses = 0usize;
                for &(o, rgb) in &off[fast..n] {
                    if !colors_match(unpack_rgb(buf[base + o]), rgb, tol) {
                        misses += 1;
                        if misses > max_misses {
                            break;
                        }
                    }
                }
                if misses <= max_misses {
                    let rx = origin_x + x as i32;
                    let ry = origin_y + y as i32;
                    if !is_excluded(rx, ry) {
                        return Some((rx + half_w, ry + half_h));
                    }
                }
            }
            x += 1;
        }
        y += 1;
    }
    None
}

pub fn template_path() -> std::path::PathBuf {
    crate::storage::data_dir().join(TEMPLATE_FILENAME)
}

pub fn save_template_to(path: &std::path::Path, tmpl: &ImageTemplate) -> Result<(), String> {
    let mut out = Vec::with_capacity(8 + tmpl.pixels.len() * 4);
    out.extend_from_slice(&(tmpl.w as u32).to_le_bytes());
    out.extend_from_slice(&(tmpl.h as u32).to_le_bytes());
    for &px in &tmpl.pixels {
        out.extend_from_slice(&px.to_le_bytes());
    }
    std::fs::write(path, out).map_err(|e| format!("Couldn't save template: {e}"))
}

pub fn save_template(tmpl: &ImageTemplate) -> Result<(), String> {
    save_template_to(&template_path(), tmpl)
}

pub fn load_template_from(path: &std::path::Path) -> Option<ImageTemplate> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() < 8 || meta.len() > MAX_TEMPLATE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let w = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let h = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    if !(1..=MAX_TEMPLATE_DIM).contains(&w) || !(1..=MAX_TEMPLATE_DIM).contains(&h) {
        return None;
    }
    let count = w.checked_mul(h)?;
    let expected = 8usize.checked_add(count.checked_mul(4)?)?;
    if bytes.len() != expected {
        return None;
    }
    let pixels: Vec<u32> = bytes[8..]
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    ImageTemplate::from_pixels(w, h, pixels)
}

pub fn load_template() -> Option<ImageTemplate> {
    load_template_from(&template_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chebyshev_color_match_behaves_predictably() {
        assert!(colors_match((100, 150, 200), (100, 150, 200), 0));
        assert!(!colors_match((100, 150, 200), (101, 150, 200), 0));
        assert!(colors_match((100, 150, 200), (118, 132, 210), 18));
        assert!(!colors_match((100, 150, 200), (119, 150, 200), 18));
        assert_eq!(format_hex(52, 211, 153), "#34D399");
        assert_eq!(unpack_rgb(pack_rgb(12, 34, 56)), (12, 34, 56));
    }

    #[test]
    fn find_template_matches_center_skips_excluded_and_respects_tolerance() {
        let tw = 40usize;
        let th = 24usize;
        let mut tpx = vec![pack_rgb(30, 30, 35); tw * th];
        for y in 4..20 {
            for x in 6..34 {
                tpx[y * tw + x] = pack_rgb(
                    (50 + (x * 5) as u8).min(240),
                    (200 - (y * 6) as u8).max(20),
                    90,
                );
            }
        }
        let tmpl = ImageTemplate::from_pixels(tw, th, tpx.clone()).unwrap();
        assert_eq!(tmpl.anchors.len(), 32);

        let bw = 200usize;
        let bh = 120usize;
        let mut buf = vec![pack_rgb(15, 15, 18); bw * bh];
        // Copy #1 at (20, 20) — will be excluded (simulating Relay's own preview)
        // Copy #2 at (100, 60) with +12 color shift — should be found!
        for y in 0..th {
            for x in 0..tw {
                buf[(20 + y) * bw + (20 + x)] = tpx[y * tw + x];
                let (r, g, b) = unpack_rgb(tpx[y * tw + x]);
                buf[(60 + y) * bw + (100 + x)] =
                    pack_rgb(r.saturating_add(12), g.saturating_add(12), b.saturating_add(12));
            }
        }
        let hit = find_template_in_buffer(&buf, bw, bh, 0, 0, &tmpl, 20, |rx, ry| {
            rx < 70 && ry < 50
        });
        assert_eq!(hit, Some((100 + 20, 60 + 12)));

        // Exact tolerance (6) should reject the +12 shifted copy
        let miss = find_template_in_buffer(&buf, bw, bh, 0, 0, &tmpl, 6, |rx, ry| {
            rx < 70 && ry < 50
        });
        assert_eq!(miss, None);

        // Binary persistence round-trip
        let path = std::env::temp_dir().join("relay_tmpl_test.bin");
        save_template_to(&path, &tmpl).unwrap();
        let loaded = load_template_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((loaded.w, loaded.h, loaded.pixels), (tmpl.w, tmpl.h, tmpl.pixels));
    }

    #[test]
    fn find_template_finds_copies_at_odd_pixel_offsets() {
        // Regression: a stride of 2 used to miss any match at an odd x/y offset.
        let tw = 24usize;
        let th = 18usize;
        let mut tpx = vec![pack_rgb(20, 24, 30); tw * th];
        for y in 2..16 {
            for x in 2..22 {
                tpx[y * tw + x] = pack_rgb(240, 180, (30 + x * 7) as u8);
            }
        }
        let tmpl = ImageTemplate::from_pixels(tw, th, tpx.clone()).unwrap();
        let bw = 160usize;
        let bh = 100usize;
        let mut buf = vec![pack_rgb(12, 14, 18); bw * bh];
        let (ox, oy) = (101usize, 61usize); // odd offsets
        for y in 0..th {
            for x in 0..tw {
                buf[(oy + y) * bw + ox + x] = tpx[y * tw + x];
            }
        }
        let hit = find_template_in_buffer(&buf, bw, bh, 0, 0, &tmpl, 6, |_, _| false);
        assert_eq!(hit, Some((101 + 12, 61 + 9)));
    }

    #[test]
    #[ignore = "needs a live desktop; run manually"]
    fn live_screen_template_roundtrip_finds_odd_offsets() {
        let snap = ScreenSnapshot::capture().expect("screen capture");
        let (sx, sy, sw, sh) = (101i32, 61i32, 60i32, 40i32);
        let mut raw = Vec::with_capacity((sw * sh) as usize);
        for y in 0..sh {
            let row = ((sy - snap.vy + y) as usize) * snap.w as usize;
            let x0 = (sx - snap.vx) as usize;
            raw.extend_from_slice(&snap.pixels[row + x0..row + x0 + sw as usize]);
        }
        let spread = {
            let (mut lo, mut hi) = (u8::MAX, 0u8);
            for &px in &raw {
                let (r, _, _) = unpack_rgb(px);
                lo = lo.min(r);
                hi = hi.max(r);
            }
            hi.saturating_sub(lo)
        };
        if spread < 8 {
            eprintln!("desktop looks uniform (locked screen?); skipping");
            return;
        }
        let tmpl = ImageTemplate::from_pixels(sw as usize, sh as usize, raw).unwrap();
        let hit = find_template_in_buffer(
            &snap.pixels,
            snap.w as usize,
            snap.h as usize,
            snap.vx,
            snap.vy,
            &tmpl,
            20,
            |_, _| false,
        );
        let (hx, hy) = hit.expect("template from live screen should be found");
        let (cx, cy) = (sx + sw / 2, sy + sh / 2);
        assert!(
            (hx - cx).abs() <= 2 && (hy - cy).abs() <= 2,
            "found at ({hx},{hy}), expected near ({cx},{cy})"
        );
    }

    #[test]
    fn auto_trim_snaps_to_foreground_button() {
        let (w, h) = (120usize, 80usize);
        let mut buf = vec![pack_rgb(24, 26, 30); w * h];
        // Bright 40x24 popup button centered inside loose drag
        for y in 28..52 {
            for x in 40..80 {
                buf[y * w + x] = pack_rgb(230, 180, 40);
            }
        }
        let (x0, y0, tw, th, trimmed) = auto_trim_bounds(&buf, w, h);
        assert!(trimmed);
        assert_eq!((x0, y0, tw, th), (38, 26, 44, 28));
    }
}
