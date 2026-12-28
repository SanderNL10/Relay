//! Relay's side of Screen Trigger: the saved image and calls into the plugin.
//!
//! Capture, matching, object cutout and OCR run inside the `screen_trigger` plugin.

use crate::plugins::abi::{RelayImage, RelayPoint, RelayRect, RelaySlice, ScreenTriggerService};
use crate::plugins::host::{Handle, Service};
use std::ffi::c_void;
use std::sync::Arc;

const TEMPLATE_FILENAME: &str = "color_template.bin";
const MAX_TEMPLATE_DIM: usize = 256;
const MAX_TEMPLATE_BYTES: u64 = 8 + (MAX_TEMPLATE_DIM * MAX_TEMPLATE_DIM * 4) as u64;
pub const MIN_TEMPLATE_DIM: usize = 10;

/// `(x, y, width, height)` in virtual-screen pixels.
pub type Area = (i32, i32, i32, i32);

fn rect((x, y, w, h): Area) -> RelayRect {
    RelayRect { x, y, w, h }
}

/// Image to look for. Pixels are `0xFFRRGGBB` for the object and alpha 0 for cut-out background.
#[derive(Clone, Debug)]
pub struct ImageTemplate {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}

impl ImageTemplate {
    pub fn from_pixels(w: usize, h: usize, pixels: Vec<u32>) -> Option<Self> {
        let ok = (1..=MAX_TEMPLATE_DIM).contains(&w)
            && (1..=MAX_TEMPLATE_DIM).contains(&h)
            && pixels.len() == w * h;
        ok.then_some(Self { w, h, pixels })
    }

    fn as_image(&self) -> Option<RelayImage> {
        RelayImage::new(&self.pixels, self.w as u32, self.h as u32)
    }

    pub fn to_rgba8(&self) -> Vec<u8> {
        // Images saved by old versions have no alpha at all; treat those as fully opaque.
        let masked = self.pixels.iter().any(|px| px >> 24 == 0xFF);
        self.pixels
            .iter()
            .flat_map(|&px| {
                let alpha = if !masked || px >> 24 == 0xFF { 255 } else { 0 };
                [(px >> 16) as u8, (px >> 8) as u8, px as u8, alpha]
            })
            .collect()
    }
}

pub struct Scanner(Handle<ScreenTriggerService>);

impl Scanner {
    /// `None` when the plugin is not loaded or the screen cannot be captured.
    pub fn new() -> Option<Self> {
        Handle::new(
            |s: &ScreenTriggerService| unsafe { (s.scanner_new)() },
            |s, p| unsafe { (s.scanner_free)(p) },
        )
        .map(Self)
    }

    /// Screen position of the image's center inside `area`.
    pub fn find_template(&self, area: Area, template: &ImageTemplate, tol: u8) -> Option<(i32, i32)> {
        let image = template.as_image()?;
        let mut at = RelayPoint::default();
        let found = self
            .0
            .call(|s, p| unsafe { (s.find_template)(p, rect(area), image, tol, &mut at) })?;
        (found == 1).then_some((at.x, at.y))
    }

    /// Screen position of `needle` inside `area`, or why Windows could not read the text.
    pub fn find_text(&self, area: Area, needle: &str, case_sensitive: bool) -> Result<Option<(i32, i32)>, String> {
        unsafe extern "C" fn on_error(ctx: *mut c_void, text: RelaySlice) {
            *(ctx as *mut String) = text.to_text();
        }
        let mut at = RelayPoint::default();
        let mut error = String::new();
        let found = self.0.call(|s, p| unsafe {
            let ctx = &mut error as *mut String as *mut c_void;
            (s.find_text)(p, rect(area), RelaySlice::new(needle), case_sensitive, &mut at, ctx, on_error)
        });
        match found {
            Some(1) => Ok(Some((at.x, at.y))),
            Some(0) | None => Ok(None),
            Some(_) => Err(error),
        }
    }
}

/// One-shot clean virtual-screen capture taken before showing `PickOverlay`.
pub struct ScreenSnapshot {
    pub vx: i32,
    pub vy: i32,
    pub w: i32,
    pub h: i32,
    pub pixels: Arc<[u32]>,
}

impl ScreenSnapshot {
    pub fn capture() -> Option<Self> {
        unsafe extern "C" fn on_image(ctx: *mut c_void, x: i32, y: i32, image: RelayImage) {
            *(ctx as *mut Option<ScreenSnapshot>) = Some(ScreenSnapshot {
                vx: x,
                vy: y,
                w: image.w as i32,
                h: image.h as i32,
                // Force opaque alpha once, so the frozen overlay can share this buffer.
                pixels: image.as_slice().iter().map(|&p| p | 0xFF00_0000).collect(),
            });
        }
        let mut out: Option<Self> = None;
        ScreenTriggerService::call(|s| unsafe {
            (s.capture_screen)(&mut out as *mut _ as *mut c_void, on_image)
        });
        out
    }

    fn as_image(&self) -> Option<RelayImage> {
        RelayImage::new(&self.pixels, self.w as u32, self.h as u32)
    }

    /// Screen-space `(left, top, right, bottom)` of the button or object under a screen point.
    pub fn auto_select_at(&self, sx: i32, sy: i32) -> Option<(i32, i32, i32, i32)> {
        let image = self.as_image()?;
        let at = RelayPoint { x: sx - self.vx, y: sy - self.vy };
        let mut found = [0i32; 4];
        let ok = ScreenTriggerService::call(|s| unsafe { (s.auto_select)(image, at, &mut found) })?;
        let [l, t, r, b] = found;
        ok.then_some((self.vx + l, self.vy + t, self.vx + r + 1, self.vy + b + 1))
    }

    fn crop(&self, (x, y, w, h): Area, auto_trim: bool) -> Option<(ImageTemplate, bool)> {
        unsafe extern "C" fn on_image(ctx: *mut c_void, image: RelayImage, cutout: bool) {
            let pixels = image.as_slice().to_vec();
            *(ctx as *mut Option<(ImageTemplate, bool)>) =
                ImageTemplate::from_pixels(image.w as usize, image.h as usize, pixels).map(|t| (t, cutout));
        }
        let image = self.as_image()?;
        let area = rect((x - self.vx, y - self.vy, w, h));
        let mut out: Option<(ImageTemplate, bool)> = None;
        ScreenTriggerService::call(|s| unsafe {
            (s.crop)(image, area, auto_trim, &mut out as *mut _ as *mut c_void, on_image)
        });
        out
    }

    /// Crops a rectangle that already hugs the object and removes the background.
    pub fn crop_template_exact(&self, sx: i32, sy: i32, sw: i32, sh: i32) -> Option<ImageTemplate> {
        self.crop((sx, sy, sw, sh), false).map(|(t, _)| t)
    }

    /// Crops a dragged rectangle and trims it to the object; also tells if background was removed.
    pub fn crop_template_auto_trim(&self, sx: i32, sy: i32, sw: i32, sh: i32) -> Option<(ImageTemplate, bool)> {
        self.crop((sx, sy, sw, sh), true)
    }
}

fn template_path() -> std::path::PathBuf {
    crate::data::storage::data_dir().join(TEMPLATE_FILENAME)
}

fn save_template_to(path: &std::path::Path, tmpl: &ImageTemplate) -> Result<(), String> {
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

fn load_template_from(path: &std::path::Path) -> Option<ImageTemplate> {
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
    use crate::plugins::host::DevPlugins;

    #[test]
    fn templates_save_load_and_keep_transparency() {
        let mut pixels = vec![0xFF10_2030u32; 12 * 11];
        pixels[0] = 0x0010_2030;
        let t = ImageTemplate::from_pixels(12, 11, pixels.clone()).unwrap();
        assert_eq!(&t.to_rgba8()[..8], [0x10, 0x20, 0x30, 0, 0x10, 0x20, 0x30, 255]);
        let legacy = ImageTemplate::from_pixels(12, 11, vec![0x0010_2030; 12 * 11]).unwrap();
        assert!(legacy.to_rgba8().chunks(4).all(|c| c[3] == 255));

        let path = std::env::temp_dir().join(format!("relay_tmpl_{}.bin", std::process::id()));
        save_template_to(&path, &t).unwrap();
        let loaded = load_template_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((loaded.w, loaded.h, loaded.pixels), (12, 11, pixels));
    }

    #[test]
    fn plugin_selects_and_crops_a_button_from_a_snapshot() {
        let (w, h) = (800usize, 600usize);
        let mut pixels = vec![0xFF18_1A1Eu32; w * h];
        for y in 40..70 {
            for x in 60..120 {
                pixels[y * w + x] = 0xFF28_78F0;
            }
        }
        let snap = ScreenSnapshot { vx: -50, vy: 10, w: 800, h: 600, pixels: pixels.into() };
        let _dev = DevPlugins::none();
        assert!(snap.auto_select_at(30, 65).is_none(), "nothing works without the plugin");
        drop(_dev);
        let _dev = DevPlugins::all();
        let (l, t, r, b) = snap.auto_select_at(30, 65).unwrap();
        // The selection keeps a small margin around the button for its outline.
        assert!((l - 10).abs() <= 4 && (t - 50).abs() <= 4 && (r - 70).abs() <= 4 && (b - 80).abs() <= 4);
        let exact = snap.crop_template_exact(l, t, r - l, b - t).unwrap();
        // The 60x30 button plus the 2px transparent margin of the cutout.
        assert_eq!((exact.w, exact.h), (64, 34));
        let (trimmed, cutout) = snap.crop_template_auto_trim(-10, 30, 110, 70).unwrap();
        assert!(cutout);
        assert_eq!((trimmed.w, trimmed.h), (64, 34));
        assert!(Scanner::new().is_some());
    }
}
