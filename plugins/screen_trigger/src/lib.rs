//! Screen Trigger: screen capture, object cutout, image matching and Windows OCR.

mod ocr;
mod scan;

use relay_plugin_sdk::{
    relay_plugin, RelayImage, RelayPoint, RelayRect, RelaySlice, ScreenTriggerService, TextSink,
};
use scan::{ImageTemplate, PixelScanner};
use std::ffi::c_void;

struct Scanner {
    pixels: PixelScanner,
    /// Last template searched for; picking its anchor points is too slow to repeat every poll.
    template: Option<ImageTemplate>,
}

unsafe extern "C" fn scanner_new() -> *mut c_void {
    match PixelScanner::new() {
        Some(pixels) => Box::into_raw(Box::new(Scanner { pixels, template: None })) as *mut c_void,
        None => std::ptr::null_mut(),
    }
}

unsafe extern "C" fn scanner_free(scanner: *mut c_void) {
    if !scanner.is_null() {
        drop(Box::from_raw(scanner as *mut Scanner));
    }
}

unsafe extern "C" fn find_template(
    scanner: *mut c_void,
    area: RelayRect,
    image: RelayImage,
    tol: u8,
    out: *mut RelayPoint,
) -> i32 {
    let scanner = &mut *(scanner as *mut Scanner);
    let (w, h, pixels) = (image.w as usize, image.h as usize, image.as_slice());
    let cached = scanner
        .template
        .as_ref()
        .is_some_and(|t| t.w == w && t.h == h && t.pixels == pixels);
    if !cached {
        scanner.template = ImageTemplate::from_pixels(w, h, pixels.to_vec());
    }
    let Some(template) = &scanner.template else {
        return -1;
    };
    match scanner.pixels.find_template(area.x, area.y, area.w, area.h, template, tol) {
        Some((x, y)) => {
            *out = RelayPoint { x, y };
            1
        }
        None => 0,
    }
}

unsafe extern "C" fn find_text(
    scanner: *mut c_void,
    area: RelayRect,
    needle: RelaySlice,
    case_sensitive: bool,
    out: *mut RelayPoint,
    err_ctx: *mut c_void,
    err: TextSink,
) -> i32 {
    let scanner = &mut *(scanner as *mut Scanner);
    let Some((pixels, ox, oy, w, h)) = scanner.pixels.capture_region(area.x, area.y, area.w, area.h) else {
        return 0;
    };
    match ocr::ocr_find_text(pixels, w, h, &needle.to_text(), case_sensitive) {
        Ok(Some((x, y, _))) => {
            *out = RelayPoint { x: ox + x, y: oy + y };
            1
        }
        Ok(None) => 0,
        Err(message) => {
            err(err_ctx, RelaySlice::new(&message));
            -1
        }
    }
}

unsafe extern "C" fn capture_screen(
    ctx: *mut c_void,
    sink: unsafe extern "C" fn(*mut c_void, i32, i32, RelayImage),
) -> bool {
    let (x, y, w, h) = scan::virtual_screen_bounds();
    let Some(mut scanner) = PixelScanner::new() else {
        return false;
    };
    let Some(image) = scanner
        .capture(x, y, w, h)
        .and_then(|pixels| RelayImage::new(pixels, w as u32, h as u32))
    else {
        return false;
    };
    sink(ctx, x, y, image);
    true
}

unsafe extern "C" fn auto_select(image: RelayImage, at: RelayPoint, out: *mut [i32; 4]) -> bool {
    if at.x < 0 || at.y < 0 || at.x >= image.w as i32 || at.y >= image.h as i32 {
        return false;
    }
    let found = scan::auto_select_in_pixels(
        image.as_slice(),
        image.w as usize,
        image.h as usize,
        at.x as usize,
        at.y as usize,
    );
    if let Some((x0, y0, x1, y1)) = found {
        *out = [x0 as i32, y0 as i32, x1 as i32, y1 as i32];
    }
    found.is_some()
}

unsafe extern "C" fn crop(
    image: RelayImage,
    area: RelayRect,
    auto_trim: bool,
    ctx: *mut c_void,
    sink: unsafe extern "C" fn(*mut c_void, RelayImage, bool),
) -> bool {
    let (w, h, area) = (image.w as i32, image.h as i32, (area.x, area.y, area.w, area.h));
    let pixels = image.as_slice();
    if pixels.is_empty() {
        return false;
    }
    let cropped = if auto_trim {
        scan::crop_auto_trim(pixels, w, h, area)
    } else {
        scan::crop_exact(pixels, w, h, area).map(|t| (t, true))
    };
    let Some((template, cutout)) = cropped else {
        return false;
    };
    let Some(image) = RelayImage::new(&template.pixels, template.w as u32, template.h as u32) else {
        return false;
    };
    sink(ctx, image, cutout);
    true
}

relay_plugin! {
    id: "screen_trigger",
    name: "Screen Trigger",
    description: "Image matching and Windows OCR text detection.",
    service: ScreenTriggerService = ScreenTriggerService {
        scanner_new,
        scanner_free,
        find_template,
        find_text,
        capture_screen,
        auto_select,
        crop,
    },
}
