//! Fast Win32 RGB pixel sampling and region color scanning via CreateDIBSection + BitBlt.
//! Zero extra crate dependencies; works in the same physical virtual-screen coordinate space
//! as `GetCursorPos`, `PickOverlay`, and `move_mouse_abs`.

use std::ptr;
use std::sync::Arc;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// Camera-ready grid candidate: `(x, y, rgb, local_gradient, r2_from_center)`.
type AnchorCandidate = (usize, usize, (u8, u8, u8), u32, f32);
/// Best anchor per grid cell: `(x, y, rgb, grad, stable_flag, salience, dist)`.
type BestAnchor = (usize, usize, (u8, u8, u8), u32, bool, u8, usize);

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
            if bmp.is_null() {
                self.w = 0;
                self.h = 0;
                return false;
            }
            if bits.is_null() {
                // SetWindow/SelectObject never took ownership of a DIB without bits; free it.
                DeleteObject(bmp as _);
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
        if w <= 0 || h <= 0 {
            return None;
        }
        let len = (w as usize).checked_mul(h as usize)?;
        if !self.ensure_surface(w, h) {
            return None;
        }
        unsafe {
            let ok = BitBlt(self.mem_dc, 0, 0, w, h, self.screen_dc, x, y, SRCCOPY);
            if ok == 0 {
                return None;
            }
            GdiFlush();
            Some(std::slice::from_raw_parts(self.bits, len))
        }
    }

    /// Captures a rectangle clipped to the virtual screen bounds and returns
    /// `(pixels, origin_x, origin_y, width, height)` in `0xXXRRGGBB` format.
    pub fn capture_region(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> Option<(&[u32], i32, i32, i32, i32)> {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let (x0, y0, x1, y1) = clamp_search_region(x, y, w, h, vx, vy, vw, vh)?;
        let cw = x1 - x0;
        let ch = y1 - y0;
        let buf = self.capture(x0, y0, cw, ch)?;
        Some((buf, x0, y0, cw, ch))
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
        let (x0, y0, x1, y1) = clamp_search_region(x, y, w, h, vx, vy, vw, vh)?;
        let cw = x1 - x0;
        let ch = y1 - y0;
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

/// Intersects a requested scan rectangle with the virtual screen using saturating math.
#[allow(clippy::too_many_arguments)]
fn clamp_search_region(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
) -> Option<(i32, i32, i32, i32)> {
    if w <= 0 || h <= 0 || vw <= 0 || vh <= 0 {
        return None;
    }
    let v_right = vx.saturating_add(vw);
    let v_bottom = vy.saturating_add(vh);
    let x0 = x.max(vx);
    let y0 = y.max(vy);
    let x1 = x.saturating_add(w).min(v_right);
    let y1 = y.saturating_add(h).min(v_bottom);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1, y1))
}

/// One-shot clean virtual-screen capture taken BEFORE showing `PickOverlay` so overlay chrome
/// never contaminates eyedropper RGB samples.
pub struct ScreenSnapshot {
    pub vx: i32,
    pub vy: i32,
    pub w: i32,
    pub h: i32,
    pub pixels: Arc<[u32]>,
}

impl ScreenSnapshot {
    pub fn capture() -> Option<Self> {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let mut scanner = PixelScanner::new()?;
        let slice = scanner.capture(vx, vy, vw, vh)?;
        // Force opaque alpha once at capture so FrozenBg can share this buffer via Arc.
        let pixels: Arc<[u32]> = slice
            .iter()
            .map(|&p| (p & 0x00FF_FFFF) | 0xFF00_0000)
            .collect();
        Some(Self {
            vx,
            vy,
            w: vw,
            h: vh,
            pixels,
        })
    }

    /// Crops an exact rectangle (used after auto-select already snapped to the object)
    /// and applies post-capture foreground cutout to strip background corners.
    pub fn crop_template_exact(
        &self,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
    ) -> Option<ImageTemplate> {
        let x0 = (sx - self.vx).clamp(0, self.w.max(1) - 1);
        let y0 = (sy - self.vy).clamp(0, self.h.max(1) - 1);
        let x1 = (sx + sw - self.vx).clamp(x0, self.w);
        let y1 = (sy + sh - self.vy).clamp(y0, self.h);
        let rw = ((x1 - x0) as usize).min(MAX_TEMPLATE_DIM);
        let rh = ((y1 - y0) as usize).min(MAX_TEMPLATE_DIM);
        if rw < MIN_TEMPLATE_DIM || rh < MIN_TEMPLATE_DIM {
            return None;
        }
        let mut raw = Vec::with_capacity(rw * rh);
        let stride = self.w as usize;
        for yy in 0..rh {
            let row = (y0 as usize + yy) * stride + x0 as usize;
            raw.extend_from_slice(&self.pixels[row..row + rw]);
        }
        let (cw, ch, masked, _) = cutout_foreground(&raw, rw, rh);
        ImageTemplate::from_pixels(cw, ch, masked)
    }

    /// Automatically detects the UI button or object under screen point `(sx, sy)` on the frozen
    /// snapshot via bounded color-region flood-fill (with enclosing-button fallback when clicking
    /// an icon/label inside a button). Returns screen-space `(left, top, right, bottom)`.
    pub fn auto_select_at(&self, sx: i32, sy: i32) -> Option<(i32, i32, i32, i32)> {
        let px = sx - self.vx;
        let py = sy - self.vy;
        if px < 0 || py < 0 || px >= self.w || py >= self.h {
            return None;
        }
        let (x0, y0, x1, y1) = auto_select_in_pixels(
            &self.pixels,
            self.w as usize,
            self.h as usize,
            px as usize,
            py as usize,
        )?;
        Some((
            self.vx + x0 as i32,
            self.vy + y0 as i32,
            self.vx + x1 as i32 + 1,
            self.vy + y1 as i32 + 1,
        ))
    }

    /// Crops a dragged rectangle, then automatically cuts out the foreground object from
    /// solid or 3D backgrounds (stripping background corners into alpha=0 mask) and trims tightly.
    pub fn crop_template_auto_trim(
        &self,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
    ) -> Option<(ImageTemplate, bool)> {
        const MAX_RAW_DIM: usize = 512;
        let mut x0 = (sx - self.vx).clamp(0, self.w.max(1) - 1);
        let mut y0 = (sy - self.vy).clamp(0, self.h.max(1) - 1);
        let x1 = (sx + sw - self.vx).clamp(x0, self.w);
        let y1 = (sy + sh - self.vy).clamp(y0, self.h);
        // Oversized drags are centered on the dragged box instead of always cut from the
        // top-left, so an object in the right/bottom part of a large box is still captured.
        let full_w = (x1 - x0) as usize;
        let full_h = (y1 - y0) as usize;
        if full_w > MAX_RAW_DIM {
            x0 += ((full_w - MAX_RAW_DIM) / 2) as i32;
        }
        if full_h > MAX_RAW_DIM {
            y0 += ((full_h - MAX_RAW_DIM) / 2) as i32;
        }
        let rw = full_w.min(MAX_RAW_DIM);
        let rh = full_h.min(MAX_RAW_DIM);
        if rw < MIN_TEMPLATE_DIM || rh < MIN_TEMPLATE_DIM {
            return None;
        }
        let mut raw = Vec::with_capacity(rw * rh);
        let stride = self.w as usize;
        for yy in 0..rh {
            let row = (y0 as usize + yy) * stride + x0 as usize;
            raw.extend_from_slice(&self.pixels[row..row + rw]);
        }
        let (cw, ch, masked, did_cutout) = cutout_foreground(&raw, rw, rh);
        // Center-clamp to MAX_TEMPLATE_DIM if still larger
        let fw = cw.min(MAX_TEMPLATE_DIM);
        let fh = ch.min(MAX_TEMPLATE_DIM);
        let fx0 = (cw - fw) / 2;
        let fy0 = (ch - fh) / 2;
        let mut out = Vec::with_capacity(fw * fh);
        for yy in 0..fh {
            let row = (fy0 + yy) * cw + fx0;
            out.extend_from_slice(&masked[row..row + fw]);
        }
        ImageTemplate::from_pixels(fw, fh, out).map(|t| (t, did_cutout))
    }
}

/// Detects uniform outer background from the 4 border edges and tightly snaps to the foreground
/// object inside `(w, h)`. Returns `(x0, y0, tw, th, trimmed)`.
#[cfg(test)]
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
    for (y, row_fg_y) in row_fg.iter_mut().enumerate() {
        let row = y * w;
        for x in 0..w {
            if channel_max_diff(unpack_rgb(pixels[row + x]), bg) > FG_TOL {
                *row_fg_y += 1;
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

const AUTO_SELECT_MAX_OBJ: usize = 240;
const AUTO_SELECT_MIN_OBJ: usize = 14;

/// Reusable flood-fill workspace for hover auto-select: a generation-stamped visited map avoids
/// zero-filling ~230 KB on every probe, and the queue keeps its capacity between calls.
struct FloodScratch {
    visited: Vec<u32>,
    generation: u32,
    queue: Vec<(usize, usize)>,
}

std::thread_local! {
    static FLOOD_SCRATCH: std::cell::RefCell<FloodScratch> = const {
        std::cell::RefCell::new(FloodScratch {
            visited: Vec::new(),
            generation: 0,
            queue: Vec::new(),
        })
    };
}

fn flood_region(
    pixels: &[u32],
    w: usize,
    h: usize,
    sx: usize,
    sy: usize,
    seed_tol: u8,
    step_tol: u8,
) -> Option<(usize, usize, usize, usize)> {
    let bx0 = sx.saturating_sub(AUTO_SELECT_MAX_OBJ);
    let by0 = sy.saturating_sub(AUTO_SELECT_MAX_OBJ);
    let bx1 = (sx + AUTO_SELECT_MAX_OBJ).min(w - 1);
    let by1 = (sy + AUTO_SELECT_MAX_OBJ).min(h - 1);
    let lw = bx1 - bx0 + 1;
    let lh = by1 - by0 + 1;
    let cells = lw * lh;
    FLOOD_SCRATCH.with(|cell| {
        let mut sc = cell.borrow_mut();
        if sc.visited.len() < cells {
            sc.visited.resize(cells, 0);
        }
        if sc.generation == u32::MAX {
            sc.visited.fill(0);
            sc.generation = 1;
        } else {
            sc.generation += 1;
        }
        let gen = sc.generation;
        let FloodScratch {
            visited: vis,
            queue,
            ..
        } = &mut *sc;
        queue.clear();

        let seed = unpack_rgb(pixels[sy * w + sx]);
        vis[(sy - by0) * lw + (sx - bx0)] = gen;
        queue.push((sx, sy));

        let (mut min_x, mut max_x, mut min_y, mut max_y) = (sx, sx, sy, sy);
        let mut head = 0;
        while head < queue.len() {
            let (cx, cy) = queue[head];
            head += 1;
            let cur = unpack_rgb(pixels[cy * w + cx]);
            let dirs: [(isize, isize); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
            for (dx, dy) in dirs {
                let nx = cx as isize + dx;
                let ny = cy as isize + dy;
                if nx < bx0 as isize || ny < by0 as isize || nx > bx1 as isize || ny > by1 as isize {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                let vi = (ny - by0) * lw + (nx - bx0);
                if vis[vi] == gen {
                    continue;
                }
                let rgb = unpack_rgb(pixels[ny * w + nx]);
                if channel_max_diff(rgb, cur) <= step_tol && channel_max_diff(rgb, seed) <= seed_tol {
                    vis[vi] = gen;
                    min_x = min_x.min(nx);
                    max_x = max_x.max(nx);
                    min_y = min_y.min(ny);
                    max_y = max_y.max(ny);
                    if max_x - min_x + 1 > AUTO_SELECT_MAX_OBJ
                        || max_y - min_y + 1 > AUTO_SELECT_MAX_OBJ
                    {
                        return None;
                    }
                    queue.push((nx, ny));
                }
            }
        }
        Some((min_x, min_y, max_x, max_y))
    })
}

/// Detects a compact foreground button/object around `(px, py)` in a `w x h` pixel buffer.
/// Returns inclusive `(x0, y0, x1, y1)` in buffer coordinates.
pub fn auto_select_in_pixels(
    pixels: &[u32],
    w: usize,
    h: usize,
    px: usize,
    py: usize,
) -> Option<(usize, usize, usize, usize)> {
    const MIN_OBJ: usize = AUTO_SELECT_MIN_OBJ;
    if w < MIN_OBJ || h < MIN_OBJ || px >= w || py >= h || pixels.len() < w * h {
        return None;
    }

    let flood = |sx: usize, sy: usize, seed_tol: u8, step_tol: u8| {
        flood_region(pixels, w, h, sx, sy, seed_tol, step_tol)
    };

    // Try gradient-tolerant flood first; if it spills into a large background, retry tighter.
    let mut bbox = flood(px, py, 56, 22).or_else(|| flood(px, py, 24, 12))?;

    // If the user clicked an icon/text inside a button (e.g. yellow hand inside a purple circle),
    // check whether a uniform outer button surrounds it and snap to that enclosing button.
    let (bw, bh) = (bbox.2 - bbox.0 + 1, bbox.3 - bbox.1 + 1);
    if bw < 110 && bh < 110 {
        let seed = unpack_rgb(pixels[py * w + px]);
        let pad = 5usize;
        let ox0 = bbox.0.saturating_sub(pad);
        let oy0 = bbox.1.saturating_sub(pad);
        let ox1 = (bbox.2 + pad).min(w - 1);
        let oy1 = (bbox.3 + pad).min(h - 1);
        let mut ring = [(0usize, 0usize, (0u8, 0u8, 0u8)); 16];
        for i in 1..=4 {
            let rx = ox0 + (ox1 - ox0) * i / 5;
            let ry = oy0 + (oy1 - oy0) * i / 5;
            let base = (i - 1) * 4;
            ring[base] = (rx, oy0, unpack_rgb(pixels[oy0 * w + rx]));
            ring[base + 1] = (rx, oy1, unpack_rgb(pixels[oy1 * w + rx]));
            ring[base + 2] = (ox0, ry, unpack_rgb(pixels[ry * w + ox0]));
            ring[base + 3] = (ox1, ry, unpack_rgb(pixels[ry * w + ox1]));
        }
        if let Some((ex, ey, _)) = ring.iter().copied().find(|&(_, _, c)| {
            channel_max_diff(c, seed) > 28
                && ring
                    .iter()
                    .filter(|&&(_, _, o)| channel_max_diff(c, o) <= 40)
                    .count()
                    * 100
                    >= ring.len() * 60
        }) {
            if let Some(outer) = flood(ex, ey, 56, 22) {
                let (ow, oh) = (outer.2 - outer.0 + 1, outer.3 - outer.1 + 1);
                if ow >= bw && oh >= bh && (ow > bw + 6 || oh > bh + 6) {
                    bbox = outer;
                }
            }
        }
    }

    // Expand slightly to include button outlines/borders.
    let x0 = bbox.0.saturating_sub(4);
    let y0 = bbox.1.saturating_sub(4);
    let x1 = (bbox.2 + 4).min(w - 1);
    let y1 = (bbox.3 + 4).min(h - 1);
    let fw = x1 - x0 + 1;
    let fh = y1 - y0 + 1;
    if fw < MIN_OBJ || fh < MIN_OBJ || fw > MAX_TEMPLATE_DIM || fh > MAX_TEMPLATE_DIM {
        return None;
    }
    Some((x0, y0, x1, y1))
}

const FG_ALPHA: u32 = 0xFF00_0000;
const RGB_MASK: u32 = 0x00FF_FFFF;

#[inline]
fn is_fg_px(px: u32) -> bool {
    (px & 0xFF00_0000) == FG_ALPHA
}

#[inline]
fn has_alpha_mask(pixels: &[u32]) -> bool {
    pixels.iter().any(|&px| (px & 0xFF00_0000) == FG_ALPHA)
}

/// Post-capture object cutout: floods inward from all 4 borders (handling both solid and
/// multi-color 3D backgrounds like sky + grass), drops tiny corner specks, tightly trims
/// to the remaining foreground object, and encodes foreground as `0xFFRRGGBB` / background
/// as `0x00RRGGBB`. Falls back to keeping all pixels opaque if the cutout would over-strip.
pub fn cutout_foreground(pixels: &[u32], w: usize, h: usize) -> (usize, usize, Vec<u32>, bool) {
    let opaque_all = || -> (usize, usize, Vec<u32>, bool) {
        let out = pixels
            .iter()
            .take(w.saturating_mul(h))
            .map(|&p| FG_ALPHA | (p & RGB_MASK))
            .collect();
        (w, h, out, false)
    };
    if w < MIN_TEMPLATE_DIM || h < MIN_TEMPLATE_DIM || pixels.len() < w * h {
        return opaque_all();
    }
    let total = w * h;

    let border_flood = |step_tol: u8| -> Vec<bool> {
        let mut bg = vec![false; total];
        let mut seed_col = vec![(0u8, 0u8, 0u8); total];
        let mut queue = Vec::with_capacity((w + h) * 4);
        let seed_tol = step_tol.saturating_add(10);
        for x in 0..w {
            let top = x;
            let bot = (h - 1) * w + x;
            if !bg[top] {
                bg[top] = true;
                seed_col[top] = unpack_rgb(pixels[top]);
                queue.push(top);
            }
            if !bg[bot] {
                bg[bot] = true;
                seed_col[bot] = unpack_rgb(pixels[bot]);
                queue.push(bot);
            }
        }
        for y in 1..h.saturating_sub(1) {
            let l = y * w;
            let r = y * w + (w - 1);
            if !bg[l] {
                bg[l] = true;
                seed_col[l] = unpack_rgb(pixels[l]);
                queue.push(l);
            }
            if !bg[r] {
                bg[r] = true;
                seed_col[r] = unpack_rgb(pixels[r]);
                queue.push(r);
            }
        }
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            let cur = unpack_rgb(pixels[idx]);
            let scol = seed_col[idx];
            let mut try_push = |nidx: usize| {
                if !bg[nidx] {
                    let nrgb = unpack_rgb(pixels[nidx]);
                    if channel_max_diff(nrgb, cur) <= step_tol
                        || channel_max_diff(nrgb, scol) <= seed_tol
                    {
                        bg[nidx] = true;
                        seed_col[nidx] = scol;
                        queue.push(nidx);
                    }
                }
            };
            if x > 0 {
                try_push(idx - 1);
            }
            if x + 1 < w {
                try_push(idx + 1);
            }
            if y > 0 {
                try_push(idx - w);
            }
            if y + 1 < h {
                try_push(idx + w);
            }
        }
        bg
    };

    let mut bg = border_flood(18);
    let mut fg_count = bg.iter().filter(|&&b| !b).count();
    if fg_count * 100 < total * 12 {
        bg = border_flood(10);
        fg_count = bg.iter().filter(|&&b| !b).count();
    }
    if fg_count * 100 < total * 12 || fg_count < MIN_TEMPLATE_DIM * MIN_TEMPLATE_DIM {
        return opaque_all();
    }

    // Drop tiny disconnected corner specks (e.g. stray 3D foliage) while keeping detached glyphs.
    let mut comp_id = vec![0u32; total];
    let mut comp_sizes: Vec<usize> = vec![0];
    let mut q = Vec::with_capacity(256);
    for start in 0..total {
        if bg[start] || comp_id[start] != 0 {
            continue;
        }
        let id = comp_sizes.len() as u32;
        q.clear();
        q.push(start);
        comp_id[start] = id;
        let mut head = 0;
        while head < q.len() {
            let idx = q[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            let mut visit = |nidx: usize| {
                if !bg[nidx] && comp_id[nidx] == 0 {
                    comp_id[nidx] = id;
                    q.push(nidx);
                }
            };
            if x > 0 {
                visit(idx - 1);
            }
            if x + 1 < w {
                visit(idx + 1);
            }
            if y > 0 {
                visit(idx - w);
            }
            if y + 1 < h {
                visit(idx + w);
            }
        }
        comp_sizes.push(q.len());
    }
    let max_comp = comp_sizes.iter().copied().max().unwrap_or(0);
    let min_keep = (max_comp / 20).max(16);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0usize, 0usize);
    let mut kept = 0usize;
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let cid = comp_id[idx] as usize;
            if cid != 0 && comp_sizes[cid] >= min_keep {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                kept += 1;
            } else {
                bg[idx] = true;
            }
        }
    }
    if kept < MIN_TEMPLATE_DIM * MIN_TEMPLATE_DIM || min_x >= max_x || min_y >= max_y {
        return opaque_all();
    }

    let px0 = min_x.saturating_sub(2);
    let py0 = min_y.saturating_sub(2);
    let px1 = (max_x + 2).min(w - 1);
    let py1 = (max_y + 2).min(h - 1);
    let tw = px1 - px0 + 1;
    let th = py1 - py0 + 1;
    if tw < MIN_TEMPLATE_DIM || th < MIN_TEMPLATE_DIM {
        return opaque_all();
    }

    let mut out = Vec::with_capacity(tw * th);
    let mut bg_in_crop = 0usize;
    for y in py0..=py1 {
        let row = y * w;
        for x in px0..=px1 {
            let idx = row + x;
            let rgb = pixels[idx] & RGB_MASK;
            if bg[idx] {
                bg_in_crop += 1;
                out.push(rgb);
            } else {
                out.push(FG_ALPHA | rgb);
            }
        }
    }
    let did_cutout = tw < w || th < h || bg_in_crop > 0;
    (tw, th, out, did_cutout)
}

pub const MAX_TEMPLATE_DIM: usize = 256;
pub const MIN_TEMPLATE_DIM: usize = 10;
const MAX_ANCHORS: usize = 32;
const FAST_REJECT_ANCHORS: usize = 2;
const MATCH_PCT: usize = 78;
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
        let masked = has_alpha_mask(&self.pixels);
        let mut rgba = Vec::with_capacity(self.pixels.len() * 4);
        for &px in &self.pixels {
            let (r, g, b) = unpack_rgb(px);
            let a = if !masked || is_fg_px(px) { 255 } else { 0 };
            rgba.extend_from_slice(&[r, g, b, a]);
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

/// Selects up to `MAX_ANCHORS` low-gradient (subpixel-stable) interior foreground anchor pixels,
/// honoring cutout alpha masks (`0xFFRRGGBB`) when present or an elliptical interior mask otherwise.
fn build_anchors(w: usize, h: usize, pixels: &[u32]) -> Vec<(usize, usize, (u8, u8, u8))> {
    let masked = has_alpha_mask(pixels);
    let is_fg = |x: usize, y: usize| -> bool { !masked || is_fg_px(pixels[y * w + x]) };

    if w * h <= MAX_ANCHORS {
        let pts: Vec<_> = (0..h)
            .flat_map(|y| {
                (0..w).filter_map(move |x| {
                    let px = pixels[y * w + x];
                    (!masked || is_fg_px(px)).then_some((x, y, unpack_rgb(px)))
                })
            })
            .collect();
        if !pts.is_empty() {
            return pts;
        }
    }
    let use_ellipse = !masked && w >= 24 && h >= 24;
    let hw = (w as f32) * 0.5;
    let hh = (h as f32) * 0.5;
    let ellipse_r2 = |x: usize, y: usize| -> f32 {
        let nx = (x as f32 + 0.5 - hw) / hw;
        let ny = (y as f32 + 0.5 - hh) / hh;
        nx * nx + ny * ny
    };
    let in_interior = |x: usize, y: usize| -> bool {
        is_fg(x, y) && (!use_ellipse || ellipse_r2(x, y) <= 0.76)
    };

    let cols = ((MAX_ANCHORS as f64 * w as f64 / h as f64).sqrt().round() as usize)
        .clamp(1, w.min(8));
    let rows = MAX_ANCHORS.div_ceil(cols).clamp(1, h.min(8));

    // Estimate dominant template foreground color (channel-wise median) so each grid cell
    // prefers flat/stable pixels that stand out from the dominant color (icons/text), not sharp 1px edges.
    let dom_rgb = {
        let mut rs = Vec::with_capacity(64);
        let mut gs = Vec::with_capacity(64);
        let mut bs = Vec::with_capacity(64);
        let sy = (h / 8).max(1);
        let sx = (w / 8).max(1);
        for y in (0..h).step_by(sy) {
            for x in (0..w).step_by(sx) {
                if !is_fg(x, y) {
                    continue;
                }
                let (r, g, b) = unpack_rgb(pixels[y * w + x]);
                rs.push(r);
                gs.push(g);
                bs.push(b);
            }
        }
        if rs.is_empty() {
            unpack_rgb(pixels[(h / 2) * w + (w / 2)])
        } else {
            rs.sort_unstable();
            gs.sort_unstable();
            bs.sort_unstable();
            let m = rs.len() / 2;
            (rs[m], gs[m], bs[m])
        }
    };

    let mut cands: Vec<AnchorCandidate> = Vec::with_capacity(cols * rows);
    for gy in 0..rows {
        let y0 = gy * h / rows;
        let y1 = ((gy + 1) * h / rows).max(y0 + 1).min(h);
        let cy = (y0 + y1) / 2;
        for gx in 0..cols {
            let x0 = gx * w / cols;
            let x1 = ((gx + 1) * w / cols).max(x0 + 1).min(w);
            let cx = (x0 + x1) / 2;
            let mut best: Option<BestAnchor> = None;
            for y in y0..y1 {
                let ym = y.saturating_sub(1);
                let yp = (y + 1).min(h - 1);
                for x in x0..x1 {
                    if !in_interior(x, y) {
                        continue;
                    }
                    let xm = x.saturating_sub(1);
                    let xp = (x + 1).min(w - 1);
                    let rgb = unpack_rgb(pixels[y * w + x]);
                    // Penalize pixels directly touching a masked-out background rim.
                    let touches_bg = masked
                        && (!is_fg(xm, y) || !is_fg(xp, y) || !is_fg(x, ym) || !is_fg(x, yp));
                    let grad = l1_diff(rgb, unpack_rgb(pixels[y * w + xm]))
                        + l1_diff(rgb, unpack_rgb(pixels[y * w + xp]))
                        + l1_diff(rgb, unpack_rgb(pixels[ym * w + x]))
                        + l1_diff(rgb, unpack_rgb(pixels[yp * w + x]))
                        + if touches_bg { 400 } else { 0 };
                    let stable = !touches_bg && grad <= 36;
                    let salience = channel_max_diff(rgb, dom_rgb);
                    let dist = x.abs_diff(cx) + y.abs_diff(cy);
                    let better = match best {
                        None => true,
                        Some((_, _, _, bg, bs, bsal, bd)) => {
                            (stable, if stable { salience } else { 0 }, std::cmp::Reverse(grad), std::cmp::Reverse(dist))
                                > (bs, if bs { bsal } else { 0 }, std::cmp::Reverse(bg), std::cmp::Reverse(bd))
                        }
                    };
                    if better {
                        best = Some((x, y, rgb, grad, stable, salience, dist));
                    }
                }
            }
            if let Some((bx, by, rgb, grad, _, _, _)) = best {
                cands.push((bx, by, rgb, grad, ellipse_r2(bx, by)));
            }
        }
    }

    if cands.is_empty() {
        let mut fallback = (w / 2, h / 2, unpack_rgb(pixels[(h / 2) * w + (w / 2)]));
        let mut best_d = usize::MAX;
        for y in 0..h {
            for x in 0..w {
                if is_fg(x, y) {
                    let d = x.abs_diff(w / 2) + y.abs_diff(h / 2);
                    if d < best_d {
                        best_d = d;
                        fallback = (x, y, unpack_rgb(pixels[y * w + x]));
                    }
                }
            }
        }
        return vec![fallback];
    }

    // Prefer the most stable (lowest-gradient) anchors first, then promote color-distinct
    // deep-interior anchors (r2 <= 0.56) to the front for fast reject so outer backgrounds never reject.
    cands.sort_by_key(|c| c.3);
    let mut out: Vec<(usize, usize, (u8, u8, u8))> = Vec::with_capacity(MAX_ANCHORS);
    let first_idx = cands
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| {
            let deep = if !use_ellipse || c.4 <= 0.56 { 0u32 } else { 1u32 };
            let dx = c.0.abs_diff(w / 2);
            let dy = c.1.abs_diff(h / 2);
            (deep, c.3 / 16, dx * dx + dy * dy)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    let first = cands.remove(first_idx);
    out.push((first.0, first.1, first.2));

    for _ in 1..FAST_REJECT_ANCHORS {
        if cands.is_empty() {
            break;
        }
        let pick_idx = cands
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| {
                let deep = (!use_ellipse || c.4 <= 0.56) as u32;
                let min_color_diff = out
                    .iter()
                    .map(|a| channel_max_diff(c.2, a.2))
                    .min()
                    .unwrap_or(0);
                let distinct = (min_color_diff >= 32) as u32;
                let flat = (c.3 <= 48) as u32;
                let min_d2 = out
                    .iter()
                    .map(|a| {
                        let dx = c.0 as isize - a.0 as isize;
                        let dy = c.1 as isize - a.1 as isize;
                        (dx * dx + dy * dy) as usize
                    })
                    .min()
                    .unwrap_or(0);
                (deep, flat, distinct, min_color_diff as u32, min_d2)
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

#[allow(clippy::too_many_arguments)]
fn scan_scaled_anchors<F>(
    buf: &[u32],
    bw: usize,
    bh: usize,
    origin_x: i32,
    origin_y: i32,
    tmpl: &ImageTemplate,
    tol: u8,
    scale_pct: usize,
    step: usize,
    is_excluded: &mut F,
) -> Option<(i32, i32)>
where
    F: FnMut(i32, i32) -> bool,
{
    let sw = (tmpl.w * scale_pct + 50) / 100;
    let sh = (tmpl.h * scale_pct + 50) / 100;
    if sw < MIN_TEMPLATE_DIM || sh < MIN_TEMPLATE_DIM || bw < sw || bh < sh {
        return None;
    }
    let n = tmpl.anchors.len().min(MAX_ANCHORS);
    let mut off = [(0usize, (0u8, 0u8, 0u8)); MAX_ANCHORS];
    for (i, &(dx, dy, rgb)) in tmpl.anchors.iter().take(n).enumerate() {
        let sdx = ((dx * scale_pct + 50) / 100).min(sw - 1);
        let sdy = ((dy * scale_pct + 50) / 100).min(sh - 1);
        off[i] = (sdy * bw + sdx, rgb);
    }
    let fast = n.min(FAST_REJECT_ANCHORS);
    let min_matches = (n * MATCH_PCT).div_ceil(100);
    let max_misses = n - min_matches;
    let max_x = bw - sw;
    let max_y = bh - sh;
    let half_w = (sw / 2) as i32;
    let half_h = (sh / 2) as i32;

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
                    // Refine within a small local window so we center on the lowest-miss / lowest-error alignment.
                    let (mut best_x, mut best_y, mut best_m, mut best_err) = (x, y, usize::MAX, u32::MAX);
                    for ry in y.saturating_sub(2)..=(y + 3).min(max_y) {
                        let rrow = ry * bw;
                        for rx in x.saturating_sub(2)..=(x + 3).min(max_x) {
                            let rbase = rrow + rx;
                            let mut rm = 0usize;
                            let mut err = 0u32;
                            for &(o, rgb) in &off[..n] {
                                let p = unpack_rgb(buf[rbase + o]);
                                if !colors_match(p, rgb, tol) {
                                    rm += 1;
                                    if rm > best_m {
                                        break;
                                    }
                                }
                                err += l1_diff(p, rgb);
                            }
                            if rm < best_m || (rm == best_m && err < best_err) {
                                best_m = rm;
                                best_err = err;
                                best_x = rx;
                                best_y = ry;
                            }
                        }
                    }
                    let rx = origin_x + best_x as i32;
                    let ry = origin_y + best_y as i32;
                    if !is_excluded(rx, ry) {
                        return Some((rx + half_w, ry + half_h));
                    }
                }
            }
            x += step;
        }
        y += step;
    }
    None
}

#[allow(clippy::too_many_arguments)]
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
    // 1. Exact 1.0x full-pixel scan first (fastest path).
    if let Some(hit) = scan_scaled_anchors(
        buf, bw, bh, origin_x, origin_y, tmpl, tol, 100, 1, &mut is_excluded,
    ) {
        return Some(hit);
    }
    // 2-3. Fallback for pulsing/bouncing game buttons (scaled anchor offsets) and for
    // hover-brightened or day/night shifted buttons (uniform luminance offset). Both are
    // merged into one step-2 pass, so the captured frame is streamed once instead of up to
    // seven times when the target is absent (the common watch case).
    scan_fallbacks_merged(buf, bw, bh, origin_x, origin_y, tmpl, tol, &mut is_excluded)
}

/// Precomputed anchor offsets for one scaled fallback size.
struct ScaleScanPlan {
    off: [(usize, (u8, u8, u8)); MAX_ANCHORS],
    n: usize,
    fast: usize,
    max_misses: usize,
    max_x: usize,
    max_y: usize,
    half_w: i32,
    half_h: i32,
}

impl ScaleScanPlan {
    fn new(bw: usize, bh: usize, tmpl: &ImageTemplate, scale_pct: usize) -> Option<Self> {
        let sw = (tmpl.w * scale_pct + 50) / 100;
        let sh = (tmpl.h * scale_pct + 50) / 100;
        if sw < MIN_TEMPLATE_DIM || sh < MIN_TEMPLATE_DIM || bw < sw || bh < sh {
            return None;
        }
        let n = tmpl.anchors.len().min(MAX_ANCHORS);
        let mut off = [(0usize, (0u8, 0u8, 0u8)); MAX_ANCHORS];
        for (i, &(dx, dy, rgb)) in tmpl.anchors.iter().take(n).enumerate() {
            let sdx = ((dx * scale_pct + 50) / 100).min(sw - 1);
            let sdy = ((dy * scale_pct + 50) / 100).min(sh - 1);
            off[i] = (sdy * bw + sdx, rgb);
        }
        let fast = n.min(FAST_REJECT_ANCHORS);
        let min_matches = (n * MATCH_PCT).div_ceil(100);
        let max_misses = n - min_matches;
        Some(Self {
            off,
            n,
            fast,
            max_misses,
            max_x: bw - sw,
            max_y: bh - sh,
            half_w: (sw / 2) as i32,
            half_h: (sh / 2) as i32,
        })
    }

    #[inline]
    fn fast_ok(&self, buf: &[u32], base: usize, tol: u8) -> bool {
        for &(o, rgb) in &self.off[..self.fast] {
            if !colors_match(unpack_rgb(buf[base + o]), rgb, tol) {
                return false;
            }
        }
        true
    }

    #[inline]
    fn full_ok(&self, buf: &[u32], base: usize, tol: u8) -> bool {
        let mut misses = 0usize;
        for &(o, rgb) in &self.off[self.fast..self.n] {
            if !colors_match(unpack_rgb(buf[base + o]), rgb, tol) {
                misses += 1;
                if misses > self.max_misses {
                    return false;
                }
            }
        }
        true
    }

    /// Refines a passing candidate within a small local window so we center on the
    /// lowest-miss / lowest-error alignment.
    fn refine(&self, buf: &[u32], bw: usize, x: usize, y: usize, tol: u8) -> (usize, usize) {
        let (mut best_x, mut best_y, mut best_m, mut best_err) = (x, y, usize::MAX, u32::MAX);
        for ry in y.saturating_sub(2)..=(y + 3).min(self.max_y) {
            let rrow = ry * bw;
            for rx in x.saturating_sub(2)..=(x + 3).min(self.max_x) {
                let rbase = rrow + rx;
                let mut rm = 0usize;
                let mut err = 0u32;
                for &(o, rgb) in &self.off[..self.n] {
                    let p = unpack_rgb(buf[rbase + o]);
                    if !colors_match(p, rgb, tol) {
                        rm += 1;
                        if rm > best_m {
                            break;
                        }
                    }
                    err += l1_diff(p, rgb);
                }
                if rm < best_m || (rm == best_m && err < best_err) {
                    best_m = rm;
                    best_err = err;
                    best_x = rx;
                    best_y = ry;
                }
            }
        }
        (best_x, best_y)
    }
}

/// Precomputed anchor offsets for the brightness-adapted fallback.
struct BrightnessScanPlan {
    off: [(usize, (u8, u8, u8)); MAX_ANCHORS],
    n: usize,
    max_misses: usize,
    max_x: usize,
    max_y: usize,
    half_w: i32,
    half_h: i32,
    tol: u8,
    shift_lim: i16,
}

impl BrightnessScanPlan {
    fn new(bw: usize, bh: usize, tmpl: &ImageTemplate, tol: u8) -> Option<Self> {
        let n = tmpl.anchors.len().min(MAX_ANCHORS);
        if n < 2 || bw < tmpl.w || bh < tmpl.h {
            return None;
        }
        let mut off = [(0usize, (0u8, 0u8, 0u8)); MAX_ANCHORS];
        for (i, &(dx, dy, rgb)) in tmpl.anchors.iter().take(n).enumerate() {
            off[i] = (dy * bw + dx, rgb);
        }
        let min_matches = (n * MATCH_PCT).div_ceil(100);
        let max_misses = n - min_matches;
        let shift_lim = (tol as i16).saturating_add(30).min(64);
        Some(Self {
            off,
            n,
            max_misses,
            max_x: bw - tmpl.w,
            max_y: bh - tmpl.h,
            half_w: (tmpl.w / 2) as i32,
            half_h: (tmpl.h / 2) as i32,
            tol,
            shift_lim,
        })
    }

    fn matches(&self, buf: &[u32], base: usize) -> bool {
        let (o0, c0) = self.off[0];
        let (o1, c1) = self.off[1];
        let p0 = unpack_rgb(buf[base + o0]);
        let p1 = unpack_rgb(buf[base + o1]);
        let dr0 = p0.0 as i16 - c0.0 as i16;
        let dg0 = p0.1 as i16 - c0.1 as i16;
        let db0 = p0.2 as i16 - c0.2 as i16;
        let dr1 = p1.0 as i16 - c1.0 as i16;
        let dg1 = p1.1 as i16 - c1.1 as i16;
        let db1 = p1.2 as i16 - c1.2 as i16;
        // Average brightness shift across the first two anchors so single-pixel noise won't bias it.
        let avg0 = (dr0 + dg0 + db0) / 3;
        let avg1 = (dr1 + dg1 + db1) / 3;
        let avg = (avg0 + avg1) / 2;
        let tol = self.tol as i16;
        if avg.abs() > self.shift_lim
            || (dr0 - avg0).abs() > tol
            || (dg0 - avg0).abs() > tol
            || (db0 - avg0).abs() > tol
            || (dr1 - avg1).abs() > tol
            || (dg1 - avg1).abs() > tol
            || (db1 - avg1).abs() > tol
        {
            return false;
        }
        let adj = |c: (u8, u8, u8)| -> (u8, u8, u8) {
            (
                (c.0 as i16 + avg).clamp(0, 255) as u8,
                (c.1 as i16 + avg).clamp(0, 255) as u8,
                (c.2 as i16 + avg).clamp(0, 255) as u8,
            )
        };
        if !colors_match(p0, adj(c0), self.tol) || !colors_match(p1, adj(c1), self.tol) {
            return false;
        }
        let mut misses = 0usize;
        for &(o, rgb) in &self.off[2..self.n] {
            if !colors_match(unpack_rgb(buf[base + o]), adj(rgb), self.tol) {
                misses += 1;
                if misses > self.max_misses {
                    return false;
                }
            }
        }
        true
    }
}

/// Single-pass step-2 scan for all scaled fallbacks plus the brightness-adapted fallback.
/// Tries each scale in the original priority order at each position and returns as soon as a
/// candidate passes (with the same local refinement and exclusion checks as the separate scans).
#[allow(clippy::too_many_arguments)]
fn scan_fallbacks_merged<F>(
    buf: &[u32],
    bw: usize,
    bh: usize,
    origin_x: i32,
    origin_y: i32,
    tmpl: &ImageTemplate,
    tol: u8,
    is_excluded: &mut F,
) -> Option<(i32, i32)>
where
    F: FnMut(i32, i32) -> bool,
{
    let mut plans: [Option<ScaleScanPlan>; 6] = [None, None, None, None, None, None];
    let mut plan_count = 0usize;
    if tmpl.w >= 24 && tmpl.h >= 24 {
        for scale_pct in [92, 108, 85, 115, 78, 124] {
            if let Some(plan) = ScaleScanPlan::new(bw, bh, tmpl, scale_pct) {
                plans[plan_count] = Some(plan);
                plan_count += 1;
            }
        }
    }
    let bright = if tmpl.w >= 20 && tmpl.h >= 20 && tol >= 16 {
        BrightnessScanPlan::new(bw, bh, tmpl, tol)
    } else {
        None
    };
    if plan_count == 0 && bright.is_none() {
        return None;
    }
    let mut gx_max = 0usize;
    let mut gy_max = 0usize;
    for plan in plans[..plan_count].iter().flatten() {
        gx_max = gx_max.max(plan.max_x);
        gy_max = gy_max.max(plan.max_y);
    }
    if let Some(b) = &bright {
        gx_max = gx_max.max(b.max_x);
        gy_max = gy_max.max(b.max_y);
    }

    let mut y = 0usize;
    while y <= gy_max {
        let row = y * bw;
        let mut x = 0usize;
        while x <= gx_max {
            let base = row + x;
            for plan in plans[..plan_count].iter().flatten() {
                if x > plan.max_x || y > plan.max_y || !plan.fast_ok(buf, base, tol) {
                    continue;
                }
                if !plan.full_ok(buf, base, tol) {
                    continue;
                }
                let (bx, by) = plan.refine(buf, bw, x, y, tol);
                let rx = origin_x + bx as i32;
                let ry = origin_y + by as i32;
                if !is_excluded(rx, ry) {
                    return Some((rx + plan.half_w, ry + plan.half_h));
                }
            }
            if let Some(b) = &bright {
                if x <= b.max_x && y <= b.max_y && b.matches(buf, base) {
                    let rx = origin_x + x as i32;
                    let ry = origin_y + y as i32;
                    if !is_excluded(rx, ry) {
                        return Some((rx + b.half_w, ry + b.half_h));
                    }
                }
            }
            x += 2;
        }
        y += 2;
    }
    None
}

pub fn template_path() -> std::path::PathBuf {
    crate::storage::data_dir().join(TEMPLATE_FILENAME)
}

pub fn save_template_to(path: &std::path::Path, tmpl: &ImageTemplate) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut out = Vec::with_capacity(8 + tmpl.pixels.len() * 4);
    out.extend_from_slice(&(tmpl.w as u32).to_le_bytes());
    out.extend_from_slice(&(tmpl.h as u32).to_le_bytes());
    for &px in &tmpl.pixels {
        out.extend_from_slice(&px.to_le_bytes());
    }
    // Write to a sibling temp file and rename it into place, so a crash mid-write cannot
    // leave a truncated color_template.bin that fails to load on the next start.
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    if tmp_name.is_empty() {
        return std::fs::write(path, out).map_err(|e| format!("Couldn't save template: {e}"));
    }
    tmp_name.push(".tmp");
    let tmp_path = path.with_file_name(tmp_name);
    std::fs::write(&tmp_path, out).map_err(|e| format!("Couldn't save template: {e}"))?;
    std::fs::rename(&tmp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("Couldn't save template: {e}")
    })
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
    // Re-check after reading: the file may have shrunk or grown since metadata() ran.
    if bytes.len() < 8 || bytes.len() as u64 > MAX_TEMPLATE_BYTES {
        return None;
    }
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
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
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
        assert!(tmpl.anchors.len() >= 20 && tmpl.anchors.len() <= 32);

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
        let (hx, hy) = find_template_in_buffer(&buf, bw, bh, 0, 0, &tmpl, 20, |rx, ry| {
            rx < 70 && ry < 50
        })
        .expect("shifted copy should be found");
        assert!((hx - 120).abs() <= 1 && (hy - 72).abs() <= 1, "got ({hx},{hy})");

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

    #[test]
    fn circular_button_matches_over_different_3d_background_and_scale() {
        // Draw a purple circle button with a yellow inner icon over a blue-sky background.
        let draw_circle = |buf: &mut [u32], bw: usize, cx: isize, cy: isize, r: isize| {
            for y in (cy - r - 2).max(0)..=(cy + r + 2) {
                for x in (cx - r - 2).max(0)..=(cx + r + 2) {
                    let dx = x - cx;
                    let dy = y - cy;
                    let d2 = dx * dx + dy * dy;
                    let idx = y as usize * bw + x as usize;
                    if d2 <= (r / 3) * (r / 3) {
                        buf[idx] = pack_rgb(250, 210, 60); // yellow hand
                    } else if d2 <= (r - 3) * (r - 3) {
                        buf[idx] = pack_rgb(188, 114, 246); // purple fill
                    } else if d2 <= r * r {
                        buf[idx] = pack_rgb(20, 18, 24); // dark outline
                    }
                }
            }
        };

        // Capture template over blue sky
        let tw = 84usize;
        let th = 84usize;
        let mut tpx = vec![pack_rgb(40, 140, 240); tw * th];
        draw_circle(&mut tpx, tw, 42, 42, 38);
        let tmpl = ImageTemplate::from_pixels(tw, th, tpx).unwrap();

        // Render same circle over green grass at a new spot
        let bw = 320usize;
        let bh = 220usize;
        let mut grass = vec![pack_rgb(30, 210, 40); bw * bh];
        draw_circle(&mut grass, bw, 200, 120, 38);
        let hit = find_template_in_buffer(&grass, bw, bh, 0, 0, &tmpl, 20, |_, _| false);
        let (hx, hy) = hit.expect("circle over green grass should match template captured over sky");
        assert!((hx - 200).abs() <= 3 && (hy - 120).abs() <= 3, "got ({hx},{hy})");

        // Render slightly bounced/scaled circle (92% radius = 35) over dark ground
        let mut bounced = vec![pack_rgb(45, 35, 30); bw * bh];
        draw_circle(&mut bounced, bw, 150, 110, 35);
        let hit_s = find_template_in_buffer(&bounced, bw, bh, 0, 0, &tmpl, 24, |_, _| false);
        let (sx, sy) = hit_s.expect("slightly scaled circle should still match");
        assert!((sx - 150).abs() <= 5 && (sy - 110).abs() <= 5, "got ({sx},{sy})");
    }

    #[test]
    fn auto_select_snaps_to_button_from_fill_or_inner_icon_and_ignores_bg() {
        let (w, h) = (320usize, 320usize);
        let mut buf = vec![pack_rgb(30, 160, 240); w * h];
        // Purple 80x80 circle at (160, 160) with yellow 24x24 icon at center
        for y in 0..h {
            for x in 0..w {
                let dx = x as isize - 160;
                let dy = y as isize - 160;
                let d2 = dx * dx + dy * dy;
                if d2 <= 12 * 12 {
                    buf[y * w + x] = pack_rgb(250, 210, 60);
                } else if d2 <= 40 * 40 {
                    buf[y * w + x] = pack_rgb(188, 114, 246);
                }
            }
        }
        // Clicking purple fill selects the whole circle
        let r_fill = auto_select_in_pixels(&buf, w, h, 135, 160).expect("fill click");
        assert!(r_fill.2 - r_fill.0 >= 78 && r_fill.2 - r_fill.0 <= 92);
        // Clicking the inner yellow icon ALSO snaps to the enclosing purple circle
        let r_icon = auto_select_in_pixels(&buf, w, h, 160, 160).expect("icon click");
        assert!(r_icon.2 - r_icon.0 >= 78 && r_icon.2 - r_icon.0 <= 92);
        // Clicking giant background returns None
        assert!(auto_select_in_pixels(&buf, w, h, 10, 10).is_none());
    }

    #[test]
    fn cutout_strips_multi_color_3d_bg_keeps_button_and_masks_corners() {
        let (w, h) = (120usize, 120usize);
        let mut buf = vec![0u32; w * h];
        // Top half blue sky, bottom half green grass (multi-color 3D background)
        for y in 0..h {
            let bg = if y < h / 2 {
                pack_rgb(45, 150, 245)
            } else {
                pack_rgb(35, 205, 45)
            };
            for x in 0..w {
                buf[y * w + x] = bg;
            }
        }
        // Purple circle button with dark outline & yellow inner hand at center (60, 60), r = 38
        for y in 0..h {
            for x in 0..w {
                let dx = x as isize - 60;
                let dy = y as isize - 60;
                let d2 = dx * dx + dy * dy;
                if d2 <= 13 * 13 {
                    buf[y * w + x] = pack_rgb(250, 210, 60);
                } else if d2 <= 34 * 34 {
                    buf[y * w + x] = pack_rgb(188, 114, 246);
                } else if d2 <= 38 * 38 {
                    buf[y * w + x] = pack_rgb(20, 18, 26);
                }
            }
        }

        let (cw, ch, masked, did_cutout) = cutout_foreground(&buf, w, h);
        assert!(did_cutout, "should cut out circle from 3D sky+grass background");
        assert!(cw < w && ch < h, "should trim outer sky+grass margin: got {cw}x{ch}");
        // Corners of the cutout crop should be masked out (alpha = 0)
        assert!(!is_fg_px(masked[0]), "top-left corner should be cut out");
        assert!(!is_fg_px(masked[cw - 1]), "top-right corner should be cut out");
        assert!(is_fg_px(masked[(ch / 2) * cw + (cw / 2)]), "center should be foreground");

        let tmpl = ImageTemplate::from_pixels(cw, ch, masked).unwrap();
        let rgba = tmpl.to_rgba8();
        assert_eq!(rgba[3], 0, "cutout corner preview alpha should be 0");
        assert_eq!(rgba[((ch / 2) * cw + (cw / 2)) * 4 + 3], 255, "center preview alpha should be 255");
        for &(ax, ay, _) in &tmpl.anchors {
            assert!(is_fg_px(tmpl.pixels[ay * cw + ax]), "anchor ({ax},{ay}) must lie on foreground");
        }

        // Now match that cutout template over a completely different dark-red background + 92% scale!
        let (bw, bh) = (320usize, 240usize);
        let mut scene = vec![pack_rgb(90, 20, 30); bw * bh];
        for y in 0..bh {
            for x in 0..bw {
                let dx = x as isize - 180;
                let dy = y as isize - 130;
                let d2 = dx * dx + dy * dy;
                if d2 <= 12 * 12 {
                    scene[y * bw + x] = pack_rgb(250, 210, 60);
                } else if d2 <= 31 * 31 {
                    scene[y * bw + x] = pack_rgb(188, 114, 246);
                } else if d2 <= 35 * 35 {
                    scene[y * bw + x] = pack_rgb(20, 18, 26);
                }
            }
        }
        let (hx, hy) = find_template_in_buffer(&scene, bw, bh, 0, 0, &tmpl, 24, |_, _| false)
            .expect("cutout template should match over red bg at 92% scale");
        assert!((hx - 180).abs() <= 4 && (hy - 130).abs() <= 4, "got ({hx},{hy})");
    }

    #[test]
    fn cutout_falls_back_on_tight_flat_button_and_legacy_unmasked_works() {
        let (w, h) = (40usize, 24usize);
        let flat = vec![pack_rgb(180, 50, 60); w * h];
        let (cw, ch, out, did_cutout) = cutout_foreground(&flat, w, h);
        assert!(!did_cutout, "tight flat button should not be destroyed");
        assert_eq!((cw, ch), (w, h));
        assert!(out.iter().all(|&p| is_fg_px(p)));

        // Legacy 0x00RRGGBB template (no alpha byte) stays fully opaque in to_rgba8()
        let legacy = ImageTemplate::from_pixels(w, h, flat).unwrap();
        let rgba = legacy.to_rgba8();
        assert!(rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 255));
    }

    #[test]
    fn matcher_handles_brightness_shift_wide_scale_and_rejects_noise() {
        let draw_x2 = |buf: &mut [u32], bw: usize, cx: isize, cy: isize, r: isize, lum_delta: i16| {
            let shift = |rgb: (u8, u8, u8)| -> u32 {
                pack_rgb(
                    (rgb.0 as i16 + lum_delta).clamp(0, 255) as u8,
                    (rgb.1 as i16 + lum_delta).clamp(0, 255) as u8,
                    (rgb.2 as i16 + lum_delta).clamp(0, 255) as u8,
                )
            };
            for y in (cy - r - 2).max(0)..=(cy + r + 2) {
                for x in (cx - r - 2).max(0)..=(cx + r + 2) {
                    let dx = x - cx;
                    let dy = y - cy;
                    let d2 = dx * dx + dy * dy;
                    let idx = y as usize * bw + x as usize;
                    if d2 <= (r / 3) * (r / 3) {
                        buf[idx] = shift((245, 200, 60));
                    } else if d2 <= (r - 4) * (r - 4) {
                        buf[idx] = shift((180, 110, 230));
                    } else if d2 <= r * r {
                        buf[idx] = shift((22, 20, 28));
                    }
                }
            }
        };

        // Capture over textured Roblox-style studded grass + sky
        let (tw, th) = (110usize, 110usize);
        let mut raw = vec![0u32; tw * th];
        for y in 0..th {
            for x in 0..tw {
                let stud = if (x % 8 < 4) ^ (y % 8 < 4) { 18u8 } else { 0u8 };
                raw[y * tw + x] = if y < 55 {
                    pack_rgb(40, 150, 240)
                } else {
                    pack_rgb(30 + stud, 200 - stud, 35)
                };
            }
        }
        draw_x2(&mut raw, tw, 55, 55, 42, 0);
        let (cw, ch, masked, did_cutout) = cutout_foreground(&raw, tw, th);
        assert!(did_cutout, "should cut out from textured studded grass + sky");
        let tmpl = ImageTemplate::from_pixels(cw, ch, masked).unwrap();

        // 1. Hover-darkened (-36 uniform brightness shift) over different background
        let (bw, bh) = (320usize, 240usize);
        let mut dark = vec![pack_rgb(20, 40, 60); bw * bh];
        draw_x2(&mut dark, bw, 190, 130, 42, -36);
        let (hx, hy) = find_template_in_buffer(&dark, bw, bh, 0, 0, &tmpl, 24, |_, _| false)
            .expect("brightness-shifted button should match");
        assert!((hx - 190).abs() <= 5 && (hy - 130).abs() <= 5, "got ({hx},{hy})");

        // 2. Wide scale (80% radius = 34) over yellow-brown ground
        let mut small = vec![pack_rgb(130, 100, 50); bw * bh];
        draw_x2(&mut small, bw, 140, 120, 34, 0);
        let (sx, sy) = find_template_in_buffer(&small, bw, bh, 0, 0, &tmpl, 26, |_, _| false)
            .expect("80% scaled button should match");
        assert!((sx - 140).abs() <= 6 && (sy - 120).abs() <= 6, "got ({sx},{sy})");

        // 3. Random 3D noise must produce zero false positives
        let mut noise = vec![0u32; bw * bh];
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        for px in &mut noise {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *px = (seed as u32) & 0x00FF_FFFF;
        }
        assert_eq!(find_template_in_buffer(&noise, bw, bh, 0, 0, &tmpl, 26, |_, _| false), None);
    }

    #[test]
    fn clamp_search_region_handles_negative_offscreen_and_overflow() {
        // Normal negative virtual-screen origin (left monitor)
        assert_eq!(
            clamp_search_region(-1920, 0, 1000, 500, -1920, 0, 3840, 1080),
            Some((-1920, 0, -920, 500))
        );
        // Partially off-screen clamps to intersection
        assert_eq!(
            clamp_search_region(-2100, -100, 400, 300, -1920, 0, 3840, 1080),
            Some((-1920, 0, -1700, 200))
        );
        // Completely off-screen returns None instead of a 1px strip
        assert_eq!(
            clamp_search_region(5000, 5000, 100, 100, 0, 0, 1920, 1080),
            None
        );
        assert_eq!(
            clamp_search_region(-500, 100, 100, 100, 0, 0, 1920, 1080),
            None
        );
        // Zero/negative dimensions
        assert_eq!(clamp_search_region(0, 0, 0, 100, 0, 0, 1920, 1080), None);
        assert_eq!(clamp_search_region(0, 0, 100, -5, 0, 0, 1920, 1080), None);
        // Overflow safety on i32::MAX
        assert_eq!(
            clamp_search_region(i32::MAX - 10, 0, 100, 50, 0, 0, i32::MAX, 1080),
            Some((i32::MAX - 10, 0, i32::MAX, 50))
        );
    }
}
