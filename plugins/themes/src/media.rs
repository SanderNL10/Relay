//! Decodes background images, animated GIFs and short video loops.

use image::codecs::gif::GifDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32, MFSTARTUP_NOSOCKET,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};


const MAX_MEDIA_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEDIA_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const MAX_GIF_FRAMES: usize = 64;
const MAX_VIDEO_FRAMES: usize = 60;
const RPC_E_CHANGED_MODE_CODE: i32 = 0x80010106_u32 as i32;

// ---------------------------------------------------------------------------
// Custom Media Loader (PNG/JPEG/BMP/WebP/GIF/MP4)
// ---------------------------------------------------------------------------

fn process_rgba_frame(
    img: &RgbaImage,
    max_w: u32,
    max_h: u32,
    fit_mode: u8,
    zoom: u32,
    pan_x: i32,
    pan_y: i32,
    dim_pct: u32,
) -> (Vec<u8>, u32, u32) {
    let src_w = img.width().max(1);
    let src_h = img.height().max(1);
    let zoom_f = (zoom.clamp(50, 300) as f32) / 100.0;
    let pan_xf = (pan_x.clamp(-100, 100) as f32) / 100.0;
    let pan_yf = (pan_y.clamp(-100, 100) as f32) / 100.0;
    let dim_scale = 1.0 - (dim_pct.min(80) as f32 / 100.0);

    let (out_w, out_h, base_scale) = if fit_mode == 0 {
        let sx = max_w as f32 / src_w as f32;
        let sy = max_h as f32 / src_h as f32;
        (max_w, max_h, sx.max(sy))
    } else {
        let sx = max_w as f32 / src_w as f32;
        let sy = max_h as f32 / src_h as f32;
        let s = sx.min(sy).min(1.0);
        let ow = ((src_w as f32 * s).round() as u32).clamp(1, max_w);
        let oh = ((src_h as f32 * s).round() as u32).clamp(1, max_h);
        (ow, oh, s)
    };

    let scale = (base_scale * zoom_f).max(0.05);
    let scaled_w = ((src_w as f32 * scale).round() as u32).max(1);
    let scaled_h = ((src_h as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(img, scaled_w, scaled_h, FilterType::Triangle);

    let mut out = vec![0u8; (out_w * out_h * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px[0] = 0x17;
        px[1] = 0x17;
        px[2] = 0x17;
        px[3] = 0xFF;
    }

    let extra_x = scaled_w as f32 - out_w as f32;
    let extra_y = scaled_h as f32 - out_h as f32;
    let offset_x = (extra_x * 0.5 + pan_xf * (extra_x.abs() * 0.5)).round() as i32;
    let offset_y = (extra_y * 0.5 + pan_yf * (extra_y.abs() * 0.5)).round() as i32;

    let raw_src = resized.as_raw();
    for y in 0..out_h {
        let sy = y as i32 + offset_y;
        if sy < 0 || sy >= scaled_h as i32 {
            continue;
        }
        let src_row = (sy as u32 * scaled_w * 4) as usize;
        let dst_row = (y * out_w * 4) as usize;
        for x in 0..out_w {
            let sx = x as i32 + offset_x;
            if sx < 0 || sx >= scaled_w as i32 {
                continue;
            }
            let si = src_row + (sx as u32 * 4) as usize;
            let di = dst_row + (x * 4) as usize;
            out[di] = (raw_src[si] as f32 * dim_scale) as u8;
            out[di + 1] = (raw_src[si + 1] as f32 * dim_scale) as u8;
            out[di + 2] = (raw_src[si + 2] as f32 * dim_scale) as u8;
            out[di + 3] = 255;
        }
    }

    (out, out_w, out_h)
}

/// Decodes background images, animated GIFs, and short video loops.
pub struct MediaBgLoader;

impl MediaBgLoader {
    /// Loads a static image (PNG/JPEG/BMP/WebP) or animated GIF (capped at 64 frames).
    /// Returns `Vec<(rgba_bytes, width, height, delay_ms)>`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_image_or_gif(
        path: &Path,
        max_w: u32,
        max_h: u32,
        fit_mode: u8,
        zoom: u32,
        pan_x: i32,
        pan_y: i32,
        dim_pct: u32,
    ) -> Result<Vec<(Vec<u8>, u32, u32, u32)>, String> {
        if max_w == 0 || max_h == 0 {
            return Err("Target dimensions must be positive".to_string());
        }
        let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read media file: {}", e))?;
        if meta.len() > MAX_MEDIA_FILE_BYTES {
            return Err("Media file exceeds 64 MB limit".to_string());
        }

        let is_gif = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("gif"))
            .unwrap_or(false);

        if is_gif {
            let file = File::open(path).map_err(|e| format!("Failed to open GIF: {}", e))?;
            let decoder = GifDecoder::new(BufReader::new(file))
                .map_err(|e| format!("Failed to decode GIF: {}", e))?;
            let mut frames_out = Vec::new();
            let mut total_bytes = 0usize;
            for frame_res in decoder.into_frames().take(MAX_GIF_FRAMES) {
                let frame = frame_res.map_err(|e| format!("Failed to read GIF frame: {}", e))?;
                let (num, den) = frame.delay().numer_denom_ms();
                let delay_ms = if den > 0 && num > 0 {
                    (num / den).clamp(50, 2000)
                } else {
                    80
                };
                let (rgba, w, h) = process_rgba_frame(
                    frame.buffer(),
                    max_w,
                    max_h,
                    fit_mode,
                    zoom,
                    pan_x,
                    pan_y,
                    dim_pct,
                );
                total_bytes = total_bytes.saturating_add(rgba.len());
                frames_out.push((rgba, w, h, delay_ms));
                if total_bytes >= MAX_MEDIA_TOTAL_BYTES {
                    break;
                }
            }
            if frames_out.is_empty() {
                return Err("GIF contains no frames".to_string());
            }
            return Ok(frames_out);
        }

        let img = image::open(path)
            .map_err(|e| format!("Unsupported or invalid image: {}", e))?
            .to_rgba8();
        let (rgba, w, h) =
            process_rgba_frame(&img, max_w, max_h, fit_mode, zoom, pan_x, pan_y, dim_pct);
        Ok(vec![(rgba, w, h, 0)])
    }

    /// Samples up to 60 scaled video frames using Windows Media Foundation.
    /// Returns `Vec<(rgba_bytes, width, height, delay_ms)>`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_video_frames(
        path: &Path,
        max_w: u32,
        max_h: u32,
        fit_mode: u8,
        zoom: u32,
        pan_x: i32,
        pan_y: i32,
        dim_pct: u32,
    ) -> Result<Vec<(Vec<u8>, u32, u32, u32)>, String> {
        if max_w == 0 || max_h == 0 {
            return Err("Target dimensions must be positive".to_string());
        }
        if !path.exists() {
            return Err("Video file does not exist".to_string());
        }
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("Cannot read video metadata: {e}"))?;
        if meta.len() > MAX_MEDIA_FILE_BYTES {
            return Err(format!(
                "Video exceeds {} MB limit",
                MAX_MEDIA_FILE_BYTES / (1024 * 1024)
            ));
        }

        let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if !com_hr.is_ok() && com_hr.0 != RPC_E_CHANGED_MODE_CODE {
            return Err(format!("COM initialization failed: 0x{:08X}", com_hr.0 as u32));
        }
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let _com_guard = ComGuard(com_hr.is_ok());

        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
            .map_err(|e| format!("Media Foundation startup failed: {}", e))?;

        struct MfShutdownGuard;
        impl Drop for MfShutdownGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = MFShutdown();
                }
            }
        }
        let _guard = MfShutdownGuard;

        let mut attrs_opt: Option<IMFAttributes> = None;
        unsafe { MFCreateAttributes(&mut attrs_opt, 1) }
            .map_err(|e| format!("MFCreateAttributes failed: {}", e))?;
        let attrs = attrs_opt.ok_or_else(|| "Failed to allocate MF attributes".to_string())?;
        unsafe { attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) }
            .map_err(|e| format!("Failed to enable MF video processing: {}", e))?;

        let url = HSTRING::from(path.as_os_str());
        let reader = unsafe { MFCreateSourceReaderFromURL(PCWSTR::from_raw(url.as_ptr()), &attrs) }
            .map_err(|e| format!("Unsupported video file or codec: {}", e))?;

        let stream_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let out_type = unsafe { MFCreateMediaType() }
            .map_err(|e| format!("MFCreateMediaType failed: {}", e))?;
        unsafe {
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| format!("Failed to set video major type: {}", e))?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("Failed to set RGB32 subtype: {}", e))?;
            reader
                .SetCurrentMediaType(stream_idx, None, &out_type)
                .map_err(|e| format!("Video codec not supported by Media Foundation: {}", e))?;
        }

        let cur_type = unsafe { reader.GetCurrentMediaType(stream_idx) }
            .map_err(|e| format!("Failed to query video media type: {}", e))?;
        let frame_size = unsafe { cur_type.GetUINT64(&MF_MT_FRAME_SIZE) }
            .map_err(|e| format!("Failed to query video frame size: {}", e))?;
        let src_w = (frame_size >> 32) as u32;
        let src_h = (frame_size & 0xFFFF_FFFF) as u32;
        if src_w == 0 || src_h == 0 {
            return Err("Video reported zero frame dimensions".to_string());
        }

        let default_stride = unsafe { cur_type.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
            .map(|v| v as i32)
            .unwrap_or((src_w * 4) as i32);

        let delay_ms = unsafe { cur_type.GetUINT64(&MF_MT_FRAME_RATE) }
            .ok()
            .and_then(|packed| {
                let num = (packed >> 32) as u32;
                let den = (packed & 0xFFFF_FFFF) as u32;
                if num > 0 && den > 0 {
                    Some(((den as u64 * 1000) / num as u64).clamp(20, 200) as u32)
                } else {
                    None
                }
            })
            .unwrap_or(33);

        let mut frames = Vec::new();
        let mut empty_reads = 0usize;
        while frames.len() < MAX_VIDEO_FRAMES && empty_reads < 120 {
            let mut flags = 0u32;
            let mut sample_opt: Option<IMFSample> = None;
            unsafe {
                reader
                    .ReadSample(
                        stream_idx,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample_opt),
                    )
                    .map_err(|e| format!("Failed to read video frame: {}", e))?;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            let Some(sample) = sample_opt else {
                empty_reads += 1;
                continue;
            };
            let buffer = unsafe { sample.ConvertToContiguousBuffer() }
                .map_err(|e| format!("Failed to get video frame buffer: {}", e))?;

            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len: u32 = 0;
            unsafe { buffer.Lock(&mut ptr, None, Some(&mut cur_len)) }
                .map_err(|e| format!("Failed to lock video buffer: {}", e))?;

            let rgba_img = if !ptr.is_null() && cur_len > 0 {
                let raw = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
                bgrx_to_rgba_image(raw, src_w, src_h, default_stride)
            } else {
                None
            };

            unsafe {
                let _ = buffer.Unlock();
            }

            if let Some(img) = rgba_img {
                let (rgba, w, h) = process_rgba_frame(
                    &img, max_w, max_h, fit_mode, zoom, pan_x, pan_y, dim_pct,
                );
                let total_bytes: usize = frames
                    .iter()
                    .map(|f: &(Vec<u8>, u32, u32, u32)| f.0.len())
                    .sum();
                if total_bytes.saturating_add(rgba.len()) > MAX_MEDIA_TOTAL_BYTES {
                    break;
                }
                frames.push((rgba, w, h, delay_ms));
            }
        }

        if frames.is_empty() {
            return Err("No decodable video frames found".to_string());
        }
        Ok(frames)
    }
}

fn bgrx_to_rgba_image(raw: &[u8], w: u32, h: u32, stride: i32) -> Option<RgbaImage> {
    let row_bytes = stride.unsigned_abs() as usize;
    let min_row = (w as usize).checked_mul(4)?;
    if row_bytes < min_row || raw.len() < row_bytes.checked_mul(h as usize)? {
        return None;
    }
    let bottom_up = stride < 0;
    let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h as usize {
        let src_y = if bottom_up { (h as usize - 1) - y } else { y };
        let src_row = &raw[src_y * row_bytes..src_y * row_bytes + min_row];
        let dst_row = &mut out[y * min_row..(y + 1) * min_row];
        for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
    }
    RgbaImage::from_raw(w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_animated_gif_within_limits() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/assets/demo-floating-bar.gif");
        let frames = MediaBgLoader::load_image_or_gif(&path, 390, 340, 0, 100, 0, 0, 0).unwrap();
        assert!(frames.len() > 1);
        for (rgba, w, h, delay_ms) in &frames {
            assert!(*w <= 390 && *h <= 340 && *delay_ms >= 50);
            assert_eq!(rgba.len(), (*w * *h * 4) as usize);
        }
        assert!(frames.iter().map(|f| f.0.len()).sum::<usize>() <= MAX_MEDIA_TOTAL_BYTES);
    }
}
