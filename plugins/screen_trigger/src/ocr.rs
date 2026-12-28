//! Windows WinRT OCR backend for Relay v3 Screen Trigger plugin.

use std::cell::RefCell;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

const RPC_E_CHANGED_MODE_CODE: i32 = 0x80010106_u32 as i32;

struct ComGuard {
    should_uninit: bool,
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    static COM_GUARD: RefCell<Option<ComGuard>> = const { RefCell::new(None) };
    static CACHED_OCR_ENGINE: RefCell<Option<OcrEngine>> = const { RefCell::new(None) };
}

fn ensure_com_mta() -> Result<(), String> {
    COM_GUARD.with(|slot| {
        if slot.borrow().is_some() {
            return Ok(());
        }
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            *slot.borrow_mut() = Some(ComGuard {
                should_uninit: true,
            });
            Ok(())
        } else if hr.0 == RPC_E_CHANGED_MODE_CODE {
            *slot.borrow_mut() = Some(ComGuard {
                should_uninit: false,
            });
            Ok(())
        } else {
            Err(format!("COM initialization failed: 0x{:08X}", hr.0 as u32))
        }
    })
}

#[derive(Clone, Debug)]
struct RecognizedWord {
    text: String,
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
}

#[derive(Clone, Debug)]
struct RecognizedLine {
    text: String,
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
    words: Vec<RecognizedWord>,
}

fn validate_image_dims(pixels_bgra: &[u32], w: i32, h: i32) -> Result<usize, String> {
    if w <= 0 || h <= 0 {
        return Err(format!("Invalid image dimensions: {}x{}", w, h));
    }
    let expected = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if pixels_bgra.len() != expected {
        return Err(format!(
            "Pixel buffer length {} does not match {}x{} ({})",
            pixels_bgra.len(),
            w,
            h,
            expected
        ));
    }
    Ok(expected)
}

fn create_ocr_engine() -> Result<OcrEngine, String> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    let langs = OcrEngine::AvailableRecognizerLanguages()
        .map_err(|e| format!("Failed to query OCR languages: {}", e))?;
    let count = langs
        .Size()
        .map_err(|e| format!("Failed to read OCR language count: {}", e))?;
    if count == 0 {
        return Err("No Windows OCR language packs are installed".to_string());
    }
    let first = langs
        .GetAt(0)
        .map_err(|e| format!("Failed to get default OCR language: {}", e))?;
    OcrEngine::TryCreateFromLanguage(&first)
        .map_err(|e| format!("Failed to create OCR engine: {}", e))
}

fn build_software_bitmap(pixels_bgra: &[u32], w: i32, h: i32) -> Result<SoftwareBitmap, String> {
    let writer =
        DataWriter::new().map_err(|e| format!("Failed to create WinRT DataWriter: {}", e))?;

    #[cfg(target_endian = "little")]
    {
        // BGRA u32 (0xFFRRGGBB) in little-endian memory is [B, G, R, A].
        let bytes = unsafe {
            std::slice::from_raw_parts(pixels_bgra.as_ptr() as *const u8, pixels_bgra.len() * 4)
        };
        writer
            .WriteBytes(bytes)
            .map_err(|e| format!("Failed to write pixel bytes: {}", e))?;
    }
    #[cfg(not(target_endian = "little"))]
    {
        let mut bytes = Vec::with_capacity(pixels_bgra.len() * 4);
        for &px in pixels_bgra {
            bytes.extend_from_slice(&px.to_le_bytes());
        }
        writer
            .WriteBytes(&bytes)
            .map_err(|e| format!("Failed to write pixel bytes: {}", e))?;
    }

    let buf = writer
        .DetachBuffer()
        .map_err(|e| format!("Failed to detach pixel buffer: {}", e))?;

    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buf,
        BitmapPixelFormat::Bgra8,
        w,
        h,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("Failed to create SoftwareBitmap: {}", e))
}

fn get_or_create_ocr_engine() -> Result<OcrEngine, String> {
    CACHED_OCR_ENGINE.with(|slot| {
        if let Some(engine) = slot.borrow().as_ref() {
            return Ok(engine.clone());
        }
        let engine = create_ocr_engine()?;
        *slot.borrow_mut() = Some(engine.clone());
        Ok(engine)
    })
}

fn recognize_lines(pixels_bgra: &[u32], w: i32, h: i32) -> Result<Vec<RecognizedLine>, String> {
    validate_image_dims(pixels_bgra, w, h)?;
    ensure_com_mta()?;

    let bitmap = build_software_bitmap(pixels_bgra, w, h)?;
    let engine = get_or_create_ocr_engine()?;
    let async_op = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("OCR RecognizeAsync failed: {}", e))?;
    let result = async_op
        .join()
        .map_err(|e| format!("OCR recognition failed: {}", e))?;

    let lines_view = result
        .Lines()
        .map_err(|e| format!("Failed to read OCR lines: {}", e))?;
    let line_count = lines_view
        .Size()
        .map_err(|e| format!("Failed to read OCR line count: {}", e))?;

    let mut out = Vec::with_capacity(line_count as usize);
    for i in 0..line_count {
        let line = match lines_view.GetAt(i) {
            Ok(l) => l,
            Err(_) => continue,
        };
        let line_text = line.Text().map(|s| s.to_string()).unwrap_or_default();
        let words_view = match line.Words() {
            Ok(wv) => wv,
            Err(_) => continue,
        };
        let word_count = words_view.Size().unwrap_or(0);

        let mut words = Vec::with_capacity(word_count as usize);
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for j in 0..word_count {
            let word = match words_view.GetAt(j) {
                Ok(wd) => wd,
                Err(_) => continue,
            };
            let wtext = word.Text().map(|s| s.to_string()).unwrap_or_default();
            let rect = match word.BoundingRect() {
                Ok(r) => r,
                Err(_) => continue,
            };
            let wx0 = rect.X.floor() as i32;
            let wy0 = rect.Y.floor() as i32;
            let wx1 = (rect.X + rect.Width).ceil() as i32;
            let wy1 = (rect.Y + rect.Height).ceil() as i32;
            min_x = min_x.min(wx0);
            min_y = min_y.min(wy0);
            max_x = max_x.max(wx1);
            max_y = max_y.max(wy1);
            words.push(RecognizedWord {
                text: wtext,
                min_x: wx0,
                min_y: wy0,
                max_x: wx1,
                max_y: wy1,
            });
        }

        if min_x == i32::MAX {
            min_x = 0;
            min_y = 0;
            max_x = 0;
            max_y = 0;
        }

        out.push(RecognizedLine {
            text: line_text,
            min_x,
            min_y,
            max_x,
            max_y,
            words,
        });
    }

    Ok(out)
}

fn contains_match(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

fn match_text_in_lines(
    lines: &[RecognizedLine],
    needle: &str,
    case_sensitive: bool,
) -> Option<(i32, i32, String)> {
    let needle_trimmed = needle.trim();
    if needle_trimmed.is_empty() {
        return None;
    }

    let needle_tokens: Vec<&str> = needle_trimmed.split_whitespace().collect();

    for line in lines {
        if !contains_match(&line.text, needle_trimmed, case_sensitive) {
            continue;
        }

        // Prefer tighter bounding box from matching word or contiguous word span.
        if !line.words.is_empty() {
            if needle_tokens.len() == 1 {
                if let Some(word) = line
                    .words
                    .iter()
                    .find(|w| contains_match(&w.text, needle_trimmed, case_sensitive))
                {
                    let cx = (word.min_x + word.max_x) / 2;
                    let cy = (word.min_y + word.max_y) / 2;
                    return Some((cx, cy, word.text.clone()));
                }
            } else if needle_tokens.len() <= line.words.len() {
                let span_len = needle_tokens.len();
                for start in 0..=(line.words.len() - span_len) {
                    let slice = &line.words[start..start + span_len];
                    let joined: String = slice
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if contains_match(&joined, needle_trimmed, case_sensitive) {
                        let min_x = slice.iter().map(|w| w.min_x).min().unwrap_or(line.min_x);
                        let min_y = slice.iter().map(|w| w.min_y).min().unwrap_or(line.min_y);
                        let max_x = slice.iter().map(|w| w.max_x).max().unwrap_or(line.max_x);
                        let max_y = slice.iter().map(|w| w.max_y).max().unwrap_or(line.max_y);
                        return Some(((min_x + max_x) / 2, (min_y + max_y) / 2, joined));
                    }
                }
            }
        }

        let cx = (line.min_x + line.max_x) / 2;
        let cy = (line.min_y + line.max_y) / 2;
        return Some((cx, cy, line.text.clone()));
    }

    None
}

/// Recognizes all text lines in a BGRA pixel buffer and returns
/// `(line_text, min_x, min_y, max_x, max_y)` relative to the captured region.
#[cfg(test)]
pub fn ocr_recognize_all(
    pixels_bgra: &[u32],
    w: i32,
    h: i32,
) -> Result<Vec<(String, i32, i32, i32, i32)>, String> {
    let lines = recognize_lines(pixels_bgra, w, h)?;
    Ok(lines
        .into_iter()
        .map(|l| (l.text, l.min_x, l.min_y, l.max_x, l.max_y))
        .collect())
}

/// Finds `needle` in a BGRA pixel buffer using Windows OCR.
/// Returns `Ok(Some((cx, cy, matched_text)))` with coordinates relative to the captured region.
pub fn ocr_find_text(
    pixels_bgra: &[u32],
    w: i32,
    h: i32,
    needle: &str,
    case_sensitive: bool,
) -> Result<Option<(i32, i32, String)>, String> {
    if needle.trim().is_empty() {
        return Err("OCR search text cannot be empty".to_string());
    }
    validate_image_dims(pixels_bgra, w, h)?;
    let lines = recognize_lines(pixels_bgra, w, h)?;
    Ok(match_text_in_lines(&lines, needle, case_sensitive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_needle_rejected() {
        let px = vec![0xFF000000u32; 4];
        assert!(ocr_find_text(&px, 2, 2, "", false).is_err());
        assert!(ocr_find_text(&px, 2, 2, "   \t ", true).is_err());
    }

    #[test]
    fn dimension_mismatch_rejected() {
        let px = vec![0xFF000000u32; 4];
        assert!(ocr_find_text(&px, 0, 2, "ok", false).is_err());
        assert!(ocr_find_text(&px, 2, -1, "ok", false).is_err());
        assert!(ocr_find_text(&px, 3, 2, "ok", false).is_err());
        assert!(ocr_recognize_all(&px, 3, 2).is_err());
    }

    #[test]
    fn match_text_in_lines_case_and_bbox_center() {
        let lines = vec![RecognizedLine {
            text: "Click Accept Now".to_string(),
            min_x: 10,
            min_y: 20,
            max_x: 210,
            max_y: 60,
            words: vec![
                RecognizedWord {
                    text: "Click".to_string(),
                    min_x: 10,
                    min_y: 20,
                    max_x: 60,
                    max_y: 60,
                },
                RecognizedWord {
                    text: "Accept".to_string(),
                    min_x: 70,
                    min_y: 20,
                    max_x: 150,
                    max_y: 60,
                },
                RecognizedWord {
                    text: "Now".to_string(),
                    min_x: 160,
                    min_y: 20,
                    max_x: 210,
                    max_y: 60,
                },
            ],
        }];

        // Case-sensitive miss
        assert!(match_text_in_lines(&lines, "accept", true).is_none());

        // Case-insensitive single word uses tighter word bounding box center: (70+150)/2 = 110, (20+60)/2 = 40
        let hit = match_text_in_lines(&lines, "accept", false).expect("should match");
        assert_eq!(hit, (110, 40, "Accept".to_string()));

        // Multi-word span uses combined span bounding box: (70+210)/2 = 140, (20+60)/2 = 40
        let span = match_text_in_lines(&lines, "Accept Now", true).expect("should match span");
        assert_eq!(span, (140, 40, "Accept Now".to_string()));

        // Line-level fallback when words are empty
        let no_words = vec![RecognizedLine {
            text: "Ready".to_string(),
            min_x: 100,
            min_y: 50,
            max_x: 180,
            max_y: 90,
            words: Vec::new(),
        }];
        let fallback = match_text_in_lines(&no_words, "ready", false).expect("line fallback");
        assert_eq!(fallback, (140, 70, "Ready".to_string()));
    }
}
