//! Full-screen pick overlay: dims the desktop and shows a banner plus numbered spot markers,
//! so it is obvious you are picking. It swallows the clicks (they never reach the app below);
//! the pick loop in main.rs still reads clicks via `GetAsyncKeyState`.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetTextExtentPoint32W, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HDC, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, LoadCursorW, RegisterClassW,
    SetCursor, ShowWindow, UpdateLayeredWindow, IDC_CROSS, MA_NOACTIVATE, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_MOUSEACTIVATE, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Darkness in each screen corner.
const VIG_CORNER: f32 = 0.7;
/// Banner and badge fill, sRGB 0xRRGGBB (#18181B), and the accent for the newest spot (#34D399).
const PANEL: u32 = 0x18_18_1B;
const ACCENT: u32 = 0x34_D3_99;
/// GDI text color (BGR): #FAFAFA.
const INK_TEXT: COLORREF = 0x00FA_FAFA;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            1
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

struct FrozenBg {
    raw: Vec<u32>,
    dimmed: Vec<u32>,
}

pub struct PickOverlay {
    hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    frozen: Option<FrozenBg>,
}

impl PickOverlay {
    pub fn show() -> Option<Self> {
        Self::create(None)
    }

    /// Shows a frozen screenshot overlay so moving UI elements stay still while selecting.
    pub fn show_frozen(snap: &crate::color_scan::ScreenSnapshot) -> Option<Self> {
        let len = (snap.w.max(0) as usize).saturating_mul(snap.h.max(0) as usize);
        if len == 0 || snap.pixels.len() != len {
            return Self::show();
        }
        let mut raw = Vec::with_capacity(len);
        let mut dimmed = Vec::with_capacity(len);
        for &p in &snap.pixels {
            let opaque = (p & 0x00FF_FFFF) | 0xFF00_0000;
            raw.push(opaque);
            let r = (((p >> 16) & 0xFF) * 145) >> 8;
            let g = (((p >> 8) & 0xFF) * 145) >> 8;
            let b = ((p & 0xFF) * 145) >> 8;
            dimmed.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
        }
        Self::create(Some((snap.vx, snap.vy, snap.w, snap.h, FrozenBg { raw, dimmed })))
    }

    fn create(frozen_in: Option<(i32, i32, i32, i32, FrozenBg)>) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let class = wide("RelayPickOverlay");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc); // fails harmlessly when already registered
            let (x, y, w, h, frozen) = match frozen_in {
                Some((fx, fy, fw, fh, bg)) => (fx, fy, fw, fh, Some(bg)),
                None => (
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                    None,
                ),
            };
            if w <= 0 || h <= 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let o = Self {
                hwnd,
                x,
                y,
                w,
                h,
                frozen,
            };
            o.update("", &[], None);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(o)
        }
    }

    /// Redraws the overlay: frozen screenshot (if active) or corner vignette, one-line banner
    /// on the primary monitor, active selection cutout, and spot markers.
    pub fn update(
        &self,
        title: &str,
        spots: &[(i32, i32)],
        drag_rect: Option<(i32, i32, i32, i32)>,
    ) {
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let self_hwnd = self.hwnd;
        render(
            x,
            y,
            w,
            h,
            title,
            spots,
            drag_rect,
            self.frozen.as_ref(),
            |screen, mem| unsafe {
                let dst = POINT { x, y };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
                    self_hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA,
                );
            },
        );
    }
}

/// Draws the overlay for the virtual-screen box (`ox`, `oy`, `w`, `h`) into an offscreen
/// premultiplied DIB, then hands the screen DC and the memory DC to `present`.
#[allow(clippy::too_many_arguments)]
fn render(
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
    title: &str,
    spots: &[(i32, i32)],
    drag_rect: Option<(i32, i32, i32, i32)>,
    frozen: Option<&FrozenBg>,
    present: impl FnOnce(HDC, HDC),
) {
    unsafe {
        let Some(pixel_count) = (w.max(0) as usize).checked_mul(h.max(0) as usize) else {
            return;
        };
        if pixel_count == 0 {
            return;
        }
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return;
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_null() {
            ReleaseDC(null_mut(), screen);
            return;
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            return;
        }
        let old_bmp = SelectObject(mem, bmp);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, pixel_count);

        let s = GetDpiForSystem().max(96) as i32;
        let sc = |v: i32| v * s / 96;
        let scf = |v: f32| v * s as f32 / 96.0;

        if let Some(bg) = frozen.filter(|b| b.dimmed.len() == px.len()) {
            // Frozen screenshot: dimmed outside selection, full brightness inside selection cutout.
            px.copy_from_slice(&bg.dimmed);
            if let Some((dl, dt, dr, db)) = drag_rect {
                let l = (dl - ox).clamp(0, w) as usize;
                let t = (dt - oy).clamp(0, h) as usize;
                let r = (dr - ox).clamp(0, w) as usize;
                let b = (db - oy).clamp(0, h) as usize;
                let wu = w as usize;
                if r > l && b > t {
                    for yy in t..b {
                        let row = yy * wu;
                        px[row + l..row + r].copy_from_slice(&bg.raw[row + l..row + r]);
                    }
                }
            }
        } else {
            // Corner vignette: each corner darkens radially; the rest stays clear (alpha 1 keeps it clickable).
            let reach = (w.min(h) as f32 * 0.45).max(1.0);
            for y in 0..h {
                let dy = y.min(h - 1 - y) as f32;
                let row = &mut px[(y * w) as usize..((y + 1) * w) as usize];
                for (x, p) in row.iter_mut().enumerate() {
                    let dx = (x as i32).min(w - 1 - x as i32) as f32;
                    let t = ((dx * dx + dy * dy).sqrt() / reach).min(1.0);
                    let a = (VIG_CORNER * (1.0 - smooth(t))).max(1.0 / 255.0);
                    *p = ((a * 255.0) as u32) << 24;
                }
            }
        }

        let face = wide("Segoe UI");
        let font_title = CreateFontW(-sc(17), 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 4, 0, face.as_ptr());
        let font_num = CreateFontW(-sc(13), 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 4, 0, face.as_ptr());
        let measure = |dc: HDC, txt: &[u16]| {
            let mut sz = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, txt.as_ptr(), txt.len() as i32, &mut sz);
            sz
        };

        // Banner: dark rounded panel with a hairline and a soft shadow, centered on the primary monitor.
        let tw: Vec<u16> = title.encode_utf16().collect();
        let old_font = SelectObject(mem, font_title);
        let ts = measure(mem, &tw);
        let (pad_x, pad_y) = (sc(22), sc(12));
        let bw = ts.cx + pad_x * 2;
        let bh = ts.cy + pad_y * 2;
        let cx = -ox + GetSystemMetrics(SM_CXSCREEN) / 2;
        let (bl, bt) = (cx - bw / 2, -oy + sc(32));
        let rad = (bh as f32 / 2.0).min(scf(14.0));
        let rect = (bl as f32, bt as f32, (bl + bw) as f32, (bt + bh) as f32);
        let shadow = scf(18.0);
        shade(
            px,
            w,
            h,
            (rect.0 - shadow) as i32,
            (rect.1 - shadow) as i32,
            (rect.2 + shadow) as i32,
            (rect.3 + shadow * 1.5) as i32,
            |x, y| {
                let d = sd_round_rect(x, y - scf(4.0), rect, rad);
                let a = 0.45 * (1.0 - smooth((d / shadow).clamp(0.0, 1.0)));
                [(0x000000, if d > 0.0 { a } else { 0.0 }), (0, 0.0)]
            },
        );
        shade(
            px,
            w,
            h,
            bl - 2,
            bt - 2,
            bl + bw + 2,
            bt + bh + 2,
            |x, y| {
                let d = sd_round_rect(x, y, rect, rad);
                let fill = cover(d);
                let line = cover(d.abs() - 0.5) * 0.10; // hairline, ink at 10%
                [(PANEL, fill), (0xFFFFFF, line)]
            },
        );

        SetBkMode(mem, TRANSPARENT as i32);
        SetTextColor(mem, INK_TEXT);
        SelectObject(mem, font_title);
        TextOutW(
            mem,
            cx - ts.cx / 2,
            bt + pad_y,
            tw.as_ptr(),
            tw.len() as i32,
        );

        // Live selection box (auto-select hover or drag box)
        if let Some((dl, dt, dr, db)) = drag_rect {
            let (l, t, r, b) = (dl - ox, dt - oy, dr - ox, db - oy);
            if r > l + 1 && b > t + 1 {
                let drect = (l as f32, t as f32, r as f32, b as f32);
                let bw_px = scf(2.0);
                let (border_rgb, fill_a) = if frozen.is_some() {
                    (0xFF_FF_FF, 0.0)
                } else {
                    (ACCENT, 0.12)
                };
                shade(
                    px,
                    w,
                    h,
                    l - 3,
                    t - 3,
                    r + 3,
                    b + 3,
                    |x, y| {
                        let d = sd_round_rect(x, y, drect, scf(3.0));
                        let fill = cover(d) * fill_a;
                        let border = cover(d.abs() - bw_px / 2.0);
                        let shadow_line = if frozen.is_some() {
                            cover((d - bw_px).abs() - 0.75) * 0.55
                        } else {
                            0.0
                        };
                        [(0x000000, shadow_line), (border_rgb, fill.max(border))]
                    },
                );
            }
        }

        // Spot markers. The newest spot carries the accent.
        let (halo, ring_r, ring_w, dot_r, badge_r) =
            (scf(30.0), scf(14.0), scf(2.0), scf(2.5), scf(11.0));
        let mut badges = Vec::with_capacity(spots.len());
        for (i, &(sx, sy)) in spots.iter().enumerate() {
            let (mx, my) = ((sx - ox) as f32 + 0.5, (sy - oy) as f32 + 0.5);
            let tint = if i + 1 == spots.len() {
                ACCENT
            } else {
                0xFFFFFF
            };
            let r = halo as i32 + 2;
            shade(
                px,
                w,
                h,
                mx as i32 - r,
                my as i32 - r,
                mx as i32 + r,
                my as i32 + r,
                |x, y| {
                    let d = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
                    let glow = 0.35 * (1.0 - smooth((d / halo).min(1.0))); // dark halo lifts the ring off any background
                    let ring = cover((d - ring_r).abs() - ring_w / 2.0);
                    let dot = cover(d - dot_r);
                    [(0x000000, glow), (tint, ring.max(dot))]
                },
            );
            // Number badge to the upper right, clear of the click point.
            let (bx, by) = (
                mx + ring_r * 0.95 + badge_r * 0.6,
                my - ring_r * 0.95 - badge_r * 0.6,
            );
            let br = badge_r as i32 + 2;
            shade(
                px,
                w,
                h,
                bx as i32 - br,
                by as i32 - br,
                bx as i32 + br,
                by as i32 + br,
                |x, y| {
                    let d = ((x - bx).powi(2) + (y - by).powi(2)).sqrt() - badge_r;
                    [(PANEL, cover(d)), (tint, cover(d.abs() - 0.5) * 0.5)]
                },
            );
            badges.push((bx as i32, by as i32, i + 1));
        }
        SelectObject(mem, font_num);
        SetTextColor(mem, INK_TEXT);
        for (bx, by, n) in badges {
            let n: Vec<u16> = n.to_string().encode_utf16().collect();
            let ns = measure(mem, &n);
            TextOutW(
                mem,
                bx - ns.cx / 2,
                by - ns.cy / 2,
                n.as_ptr(),
                n.len() as i32,
            );
        }

        GdiFlush();
        // GDI leaves alpha at 0 on the text it drew (always over opaque panels): make it opaque.
        for p in px.iter_mut() {
            if *p >> 24 == 0 {
                *p |= 0xFF00_0000;
            }
        }

        present(screen, mem);

        SelectObject(mem, old_font);
        SelectObject(mem, old_bmp);
        for obj in [font_title, font_num, bmp as _] {
            DeleteObject(obj);
        }
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Anti-aliased coverage for a signed distance in pixels (inside < 0).
fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn sd_round_rect(x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), rad: f32) -> f32 {
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    let (hx, hy) = ((r - l) / 2.0 - rad, (b - t) / 2.0 - rad);
    let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}

/// Composites `f(x, y)` (two layers of sRGB 0xRRGGBB + coverage, lower first) over the
/// premultiplied BGRA buffer inside the clipped box.
#[allow(clippy::too_many_arguments)]
fn shade(
    px: &mut [u32],
    w: i32,
    h: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    f: impl Fn(f32, f32) -> [(u32, f32); 2],
) {
    for y in t.max(0)..b.min(h) {
        for x in l.max(0)..r.min(w) {
            let p = &mut px[(y * w + x) as usize];
            for (rgb, a) in f(x as f32 + 0.5, y as f32 + 0.5) {
                if a <= 0.0 {
                    continue;
                }
                let ch = |sh: u32| ((rgb >> sh) & 0xFF) as f32;
                let (sr, sg, sb) = (ch(16), ch(8), ch(0));
                let dch = |sh: u32| ((*p >> sh) & 0xFF) as f32;
                let k = 1.0 - a;
                let out = |src: f32, dst: f32| (src * a + dst * k).round().min(255.0) as u32;
                *p = (out(255.0, dch(24)) << 24)
                    | (out(sr, dch(16)) << 16)
                    | (out(sg, dch(8)) << 8)
                    | out(sb, dch(0));
            }
        }
    }
}

impl Drop for PickOverlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    /// Renders the overlay offscreen (no window) to `RELAY_HEADLESS_OUT/overlay_preview.bmp` when set.
    #[test]
    fn overlay_renders_headless() {
        let (w, h) = (1920, 1080);
        let mut alpha_mid = 0;
        super::render(
            0,
            0,
            w,
            h,
            "3 spots  ·  click to add more, Enter when done",
            &[(520, 420), (900, 600), (1300, 480)],
            None,
            None,
            |_, mem| unsafe {
                use windows_sys::Win32::Graphics::Gdi::*;
                let bmp = GetCurrentObject(mem, OBJ_BITMAP as u32);
                let mut ds: DIBSECTION = std::mem::zeroed();
                GetObjectW(
                    bmp,
                    std::mem::size_of::<DIBSECTION>() as i32,
                    &mut ds as *mut _ as _,
                );
                let px = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, (w * h) as usize);
                alpha_mid = px[(540 * w + 960) as usize] >> 24;
                assert!(
                    px[0] >> 24 > alpha_mid && px[(540 * w + 40) as usize] >> 24 == alpha_mid,
                    "only the corners darken"
                );
                if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
                    // Composite over mid grey so the preview shows the dim and the markers.
                    let mut out = Vec::with_capacity((w * h * 3) as usize);
                    for y in (0..h).rev() {
                        for x in 0..w {
                            let p = px[(y * w + x) as usize];
                            let a = (p >> 24) as f32 / 255.0;
                            for sh in [0, 8, 16] {
                                out.push((((p >> sh) & 0xFF) as f32 + 110.0 * (1.0 - a)) as u8);
                            }
                        }
                    }
                    let mut f = Vec::new();
                    let size = 54 + out.len() as u32;
                    f.extend_from_slice(b"BM");
                    for v in [size, 0, 54, 40, w as u32, h as u32] {
                        f.extend_from_slice(&v.to_le_bytes());
                    }
                    f.extend_from_slice(&1u16.to_le_bytes());
                    f.extend_from_slice(&24u16.to_le_bytes());
                    for _ in 0..6 {
                        f.extend_from_slice(&0u32.to_le_bytes());
                    }
                    f.extend_from_slice(&out);
                    std::fs::write(std::path::Path::new(&dir).join("overlay_preview.bmp"), f)
                        .unwrap();
                }
            },
        );
        assert!(
            alpha_mid > 0,
            "middle keeps non-zero alpha so clicks hit the overlay"
        );
    }

    #[test]
    fn distance_helpers() {
        assert_eq!(super::cover(-2.0), 1.0);
        assert_eq!(super::cover(2.0), 0.0);
        assert!(super::sd_round_rect(50.0, 50.0, (0.0, 0.0, 100.0, 100.0), 10.0) < 0.0);
        assert!(super::sd_round_rect(1.0, 1.0, (0.0, 0.0, 100.0, 100.0), 10.0) > 0.0);
        // rounded corner is outside
    }

    #[test]
    fn frozen_overlay_renders_opaque_with_bright_cutout() {
        let (w, h) = (320, 200);
        let raw = vec![0xFF_C8_C8_C8u32; (w * h) as usize];
        let dimmed = vec![0xFF_70_70_70u32; (w * h) as usize];
        let bg = super::FrozenBg { raw, dimmed };
        let mut inside_px = 0u32;
        let mut outside_px = 0u32;
        super::render(
            0,
            0,
            w,
            h,
            "Click to capture",
            &[],
            Some((100, 80, 200, 160)),
            Some(&bg),
            |_, mem| unsafe {
                use windows_sys::Win32::Graphics::Gdi::*;
                let bmp = GetCurrentObject(mem, OBJ_BITMAP as u32);
                let mut ds: DIBSECTION = std::mem::zeroed();
                GetObjectW(
                    bmp,
                    std::mem::size_of::<DIBSECTION>() as i32,
                    &mut ds as *mut _ as _,
                );
                let px = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, (w * h) as usize);
                inside_px = px[(120 * w + 150) as usize];
                outside_px = px[(190 * w + 20) as usize];
            },
        );
        assert_eq!(inside_px >> 24, 0xFF);
        assert_eq!(outside_px >> 24, 0xFF);
        assert!((inside_px & 0xFF) > (outside_px & 0xFF), "cutout should be brighter than dimmed bg");
    }
}
