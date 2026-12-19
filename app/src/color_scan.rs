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

#[inline]
pub fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn colors_match(a: (u8, u8, u8), b: (u8, u8, u8), tol: u8) -> bool {
    a.0.abs_diff(b.0) <= tol && a.1.abs_diff(b.1) <= tol && a.2.abs_diff(b.2) <= tol
}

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

    pub fn sample_pixel(&mut self, x: i32, y: i32) -> Option<(u8, u8, u8)> {
        let buf = self.capture(x, y, 1, 1)?;
        Some(unpack_rgb(buf[0]))
    }

    /// Scans `(x, y, w, h)` for the first pixel matching `target` within Chebyshev `tol`.
    pub fn find_color(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        target: (u8, u8, u8),
        tol: u8,
    ) -> Option<(i32, i32)> {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let x0 = x.clamp(vx, vx + vw - 1);
        let y0 = y.clamp(vy, vy + vh - 1);
        let x1 = (x + w).clamp(x0 + 1, vx + vw);
        let y1 = (y + h).clamp(y0 + 1, vy + vh);
        let cw = (x1 - x0).min(3840);
        let ch = (y1 - y0).min(2160);
        let area = (cw as i64) * (ch as i64);
        let step: usize = if area <= 22_500 {
            1
        } else if area <= 640_000 {
            2
        } else {
            4
        };
        let buf = self.capture(x0, y0, cw, ch)?;
        let uw = cw as usize;
        let uh = ch as usize;
        let mut yy = 0;
        while yy < uh {
            let row = yy * uw;
            let mut xx = 0;
            while xx < uw {
                if colors_match(unpack_rgb(buf[row + xx]), target, tol) {
                    return Some((x0 + xx as i32, y0 + yy as i32));
                }
                xx += step;
            }
            yy += step;
        }
        None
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

    pub fn sample(&self, sx: i32, sy: i32) -> (u8, u8, u8) {
        let x = (sx - self.vx).clamp(0, self.w - 1) as usize;
        let y = (sy - self.vy).clamp(0, self.h - 1) as usize;
        unpack_rgb(self.pixels[y * self.w as usize + x])
    }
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
}
