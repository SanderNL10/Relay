//! Themes & Backgrounds plugin backend for Relay v3.
//!
//! Provides 22 procedural backdrops across 4 categories (Classic, Weather, Pixel Art,
//! Ambient) plus custom Image/GIF/Video media under neutral frosted dark graphite glass.

#[path = "themes_pixel.rs"]
mod themes_pixel;
#[path = "themes_scenic.rs"]
mod themes_scenic;
#[path = "themes_weather.rs"]
mod themes_weather;

use crate::types::ThemeColors;
use image::codecs::gif::GifDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, RgbaImage};
use slint::{Color, ComponentHandle};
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

const MAX_THEME_JSON_BYTES: u64 = 64 * 1024;
const MAX_MEDIA_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEDIA_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const MAX_GIF_FRAMES: usize = 64;
const MAX_VIDEO_FRAMES: usize = 60;
const LIVE_W: u32 = 200;
const LIVE_H: u32 = 168;
pub const PIXEL_LIVE_W: u32 = 160;
pub const PIXEL_LIVE_H: u32 = 135;
pub const THUMB_W: u32 = 160;
pub const THUMB_H: u32 = 96;
pub const PIXEL_THUMB_W: u32 = 80;
pub const PIXEL_THUMB_H: u32 = 48;
const RPC_E_CHANGED_MODE_CODE: i32 = 0x80010106_u32 as i32;

pub const CAT_CLASSIC: i32 = 0;
pub const CAT_WEATHER: i32 = 1;
pub const CAT_PIXEL: i32 = 2;
pub const CAT_AMBIENT: i32 = 3;

#[derive(Clone, Copy, Debug)]
pub struct ThemePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub name_key: &'static str,
    #[allow(dead_code)]
    pub desc: &'static str,
    /// 0 = Stock (none), 1..=5 = Classic, 6..=12 = Weather, 13..=18 = Pixel Art, 19..=21 = Ambient
    pub effect_id: u8,
    /// 0 = Classic, 1 = Weather, 2 = Pixel Art, 3 = Ambient
    pub category: i32,
    pub is_pixel: bool,
    pub accent_hex: &'static str,
    pub swatch_top: &'static str,
    pub swatch_mid: &'static str,
    pub swatch_bot: &'static str,
}

pub static PRESETS: &[ThemePreset] = &[
    // Classic (6) — IDs/effect_ids 0..=5 kept intact for config & .relay backup compatibility.
    ThemePreset {
        id: "stock",
        name: "Stock",
        name_key: "welcome_theme_stock",
        desc: "Pure graphite, 0 extra CPU",
        effect_id: 0,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#FFFFFF",
        swatch_top: "#222222",
        swatch_mid: "#1A1A1A",
        swatch_bot: "#121212",
    },
    ThemePreset {
        id: "sunset",
        name: "Sunset",
        name_key: "welcome_theme_sunset",
        desc: "Warm indigo dusk horizon",
        effect_id: 4,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#FFAE73",
        swatch_top: "#18173A",
        swatch_mid: "#6B3166",
        swatch_bot: "#E57A44",
    },
    ThemePreset {
        id: "rain",
        name: "Rain",
        name_key: "welcome_theme_rain",
        desc: "Midnight skyline & soft rain",
        effect_id: 1,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#8AB8FF",
        swatch_top: "#0E1A30",
        swatch_mid: "#1C3252",
        swatch_bot: "#243E62",
    },
    ThemePreset {
        id: "snow",
        name: "Snow",
        name_key: "welcome_theme_snow",
        desc: "Winter night parallax snow",
        effect_id: 2,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#C8E1FF",
        swatch_top: "#0E1A38",
        swatch_mid: "#223A66",
        swatch_bot: "#3C5C8C",
    },
    ThemePreset {
        id: "thunder",
        name: "Thunder",
        name_key: "welcome_theme_thunder",
        desc: "Storm clouds & lightning",
        effect_id: 3,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#A8C4FF",
        swatch_top: "#0E1224",
        swatch_mid: "#222A4A",
        swatch_bot: "#121830",
    },
    ThemePreset {
        id: "aurora",
        name: "Aurora",
        name_key: "welcome_theme_aurora",
        desc: "Nordic emerald-violet glow",
        effect_id: 5,
        category: CAT_CLASSIC,
        is_pixel: false,
        accent_hex: "#5EEAD4",
        swatch_top: "#08142A",
        swatch_mid: "#0E4C4E",
        swatch_bot: "#16385C",
    },
    // Weather (7) — effect_id 6..=12
    ThemePreset {
        id: "monsoon",
        name: "Monsoon",
        name_key: "theme_name_monsoon",
        desc: "Heavy teal rain & drifting mist",
        effect_id: 6,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#67E8F9",
        swatch_top: "#0A1C26",
        swatch_mid: "#163844",
        swatch_bot: "#0E242E",
    },
    ThemePreset {
        id: "golden_fog",
        name: "Golden Mist",
        name_key: "theme_name_golden_fog",
        desc: "Amber fog bands & sunbeams",
        effect_id: 7,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#FCD34D",
        swatch_top: "#1C1A20",
        swatch_mid: "#9C723E",
        swatch_bot: "#3E2E22",
    },
    ThemePreset {
        id: "sakura_breeze",
        name: "Sakura Breeze",
        name_key: "theme_name_sakura_breeze",
        desc: "Twilight rose sky & falling petals",
        effect_id: 8,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#F9A8D4",
        swatch_top: "#141634",
        swatch_mid: "#844A6C",
        swatch_bot: "#2E1E3A",
    },
    ThemePreset {
        id: "autumn_wind",
        name: "Autumn Wind",
        name_key: "theme_name_autumn_wind",
        desc: "Crisp dusk & tumbling leaves",
        effect_id: 9,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#FB923C",
        swatch_top: "#1C2036",
        swatch_mid: "#B26038",
        swatch_bot: "#3A221C",
    },
    ThemePreset {
        id: "blizzard",
        name: "Blizzard",
        name_key: "theme_name_blizzard",
        desc: "Wind-driven snow & distant cabin",
        effect_id: 10,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#E0F2FE",
        swatch_top: "#182638",
        swatch_mid: "#364E66",
        swatch_bot: "#54708A",
    },
    ThemePreset {
        id: "starfield",
        name: "Clear Night",
        name_key: "theme_name_starfield",
        desc: "Milky Way & shooting stars",
        effect_id: 11,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#C4B5FD",
        swatch_top: "#060A1C",
        swatch_mid: "#0E1638",
        swatch_bot: "#18224A",
    },
    ThemePreset {
        id: "desert_dusk",
        name: "Desert Dusk",
        name_key: "theme_name_desert_dusk",
        desc: "Terracotta dunes & warm haze",
        effect_id: 12,
        category: CAT_WEATHER,
        is_pixel: false,
        accent_hex: "#FDBA74",
        swatch_top: "#1C1636",
        swatch_mid: "#DA6C3E",
        swatch_bot: "#4C221C",
    },
    // Pixel Art (6) — effect_id 13..=18
    ThemePreset {
        id: "px_night_city",
        name: "Pixel City",
        name_key: "theme_name_px_night_city",
        desc: "Rain-slick pixel skyline at night",
        effect_id: 13,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#F472B6",
        swatch_top: "#0A0A1A",
        swatch_mid: "#2E1848",
        swatch_bot: "#0A0A16",
    },
    ThemePreset {
        id: "px_campfire",
        name: "Pixel Campfire",
        name_key: "theme_name_px_campfire",
        desc: "Cozy pine clearing & sparks",
        effect_id: 14,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#FB923C",
        swatch_top: "#0A0C1E",
        swatch_mid: "#1E2642",
        swatch_bot: "#58301C",
    },
    ThemePreset {
        id: "px_rainy_window",
        name: "Pixel Window",
        name_key: "theme_name_px_rainy_window",
        desc: "Warm desk lamp & rainy pane",
        effect_id: 15,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#93C5FD",
        swatch_top: "#0A1226",
        swatch_mid: "#1C2A4A",
        swatch_bot: "#1A1416",
    },
    ThemePreset {
        id: "px_ocean_sunset",
        name: "Pixel Ocean",
        name_key: "theme_name_px_ocean_sunset",
        desc: "Dithered sunset & palm waves",
        effect_id: 16,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#F43F5E",
        swatch_top: "#160E30",
        swatch_mid: "#EC724A",
        swatch_bot: "#100E26",
    },
    ThemePreset {
        id: "px_space_station",
        name: "Pixel Orbit",
        name_key: "theme_name_px_space_station",
        desc: "Orbital viewport above Earth",
        effect_id: 17,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#60A5FA",
        swatch_top: "#050710",
        swatch_mid: "#1C56B2",
        swatch_bot: "#161A26",
    },
    ThemePreset {
        id: "px_arcade",
        name: "Pixel Arcade",
        name_key: "theme_name_px_arcade",
        desc: "Scrolling grid & horizon sun",
        effect_id: 18,
        category: CAT_PIXEL,
        is_pixel: true,
        accent_hex: "#E879F9",
        swatch_top: "#0E0622",
        swatch_mid: "#AC3086",
        swatch_bot: "#0E061E",
    },
    // Ambient (3) — effect_id 19..=21
    ThemePreset {
        id: "cyber_neon",
        name: "Cyber Neon",
        name_key: "theme_name_cyber_neon",
        desc: "Magenta & cyan fog shafts",
        effect_id: 19,
        category: CAT_AMBIENT,
        is_pixel: false,
        accent_hex: "#22D3EE",
        swatch_top: "#0A0C1A",
        swatch_mid: "#5E1E5C",
        swatch_bot: "#105064",
    },
    ThemePreset {
        id: "lofi_hearth",
        name: "Warm Hearth",
        name_key: "theme_name_lofi_hearth",
        desc: "Soft breathing embers & glow",
        effect_id: 20,
        category: CAT_AMBIENT,
        is_pixel: false,
        accent_hex: "#F59E0B",
        swatch_top: "#120C0A",
        swatch_mid: "#6E3418",
        swatch_bot: "#A85622",
    },
    ThemePreset {
        id: "abyssal",
        name: "Abyssal Deep",
        name_key: "theme_name_abyssal",
        desc: "Ocean caustics & bubbles",
        effect_id: 21,
        category: CAT_AMBIENT,
        is_pixel: false,
        accent_hex: "#2DD4BF",
        swatch_top: "#0A344A",
        swatch_mid: "#081C32",
        swatch_bot: "#040C1C",
    },
];

/// Parses `#RRGGBB` or `#RRGGBBAA` into `(r, g, b, a)`.
pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8, u8)> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    let a = if hex.len() == 8 {
        u8::from_str_radix(&hex[6..8], 16).ok()?
    } else {
        255
    };
    Some((r, g, b, a))
}

/// Finds a built-in background preset by ID, mapping legacy palette IDs cleanly.
pub fn find_preset(id: &str) -> &'static ThemePreset {
    let mapped = match id {
        "graphite" | "snow_light" => "stock",
        "midnight_blue" => "rain",
        "emerald_glass" => "aurora",
        "sunset_amber" => "sunset",
        "rose_velvet" => "aurora",
        other => other,
    };
    PRESETS
        .iter()
        .find(|p| p.id == mapped)
        .unwrap_or(&PRESETS[0])
}

pub fn find_preset_by_effect(effect_id: u8) -> &'static ThemePreset {
    PRESETS
        .iter()
        .find(|p| p.effect_id == effect_id)
        .unwrap_or(&PRESETS[0])
}

pub fn preset_is_pixel(effect_id: u8) -> bool {
    find_preset_by_effect(effect_id).is_pixel
}

pub fn live_dimensions_for_effect(effect_id: u8) -> (u32, u32) {
    if preset_is_pixel(effect_id) {
        (PIXEL_LIVE_W, PIXEL_LIVE_H)
    } else {
        (LIVE_W, LIVE_H)
    }
}

#[allow(dead_code)]
fn validate_theme_colors(colors: &ThemeColors) -> Result<(), String> {
    let fields = [
        ("window", &colors.window),
        ("sidebar", &colors.sidebar),
        ("group", &colors.group),
        ("well", &colors.well),
        ("accent", &colors.accent),
        ("text", &colors.text),
        ("text_sec", &colors.text_sec),
    ];
    for (name, val) in fields {
        if parse_hex_color(val).is_none() {
            return Err(format!("Invalid hex color for '{}': {}", name, val));
        }
    }
    Ok(())
}

/// Exports background settings (`ThemeConfig`) to a portable `.json` file.
pub fn export_theme_json(path: &Path, cfg: &crate::types::ThemeConfig) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize background JSON: {}", e))?;
    std::fs::write(path, json).map_err(|e| format!("Failed to write background file: {}", e))
}

/// Imports background settings (`ThemeConfig`) from a `.json` file with strict size cap.
pub fn import_theme_json(path: &Path) -> Result<crate::types::ThemeConfig, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("Cannot read background file: {}", e))?;
    if meta.len() > MAX_THEME_JSON_BYTES {
        return Err(format!(
            "Background file exceeds {} KB limit",
            MAX_THEME_JSON_BYTES / 1024
        ));
    }
    let data =
        std::fs::read_to_string(path).map_err(|e| format!("Failed to read background: {}", e))?;
    let mut cfg: crate::types::ThemeConfig =
        serde_json::from_str(&data).map_err(|e| format!("Invalid background JSON: {}", e))?;
    cfg.active_id = find_preset(&cfg.active_id).id.to_string();
    cfg.live_effect = find_preset(&cfg.active_id).effect_id;
    // Strip external file paths from imported JSON to prevent local/UNC path injection.
    cfg.bg_media_path.clear();
    cfg.bg_zoom = cfg.bg_zoom.clamp(50, 300);
    cfg.bg_pan_x = cfg.bg_pan_x.clamp(-100, 100);
    cfg.bg_pan_y = cfg.bg_pan_y.clamp(-100, 100);
    cfg.bg_dim = cfg.bg_dim.min(80);
    cfg.bg_fit_mode = cfg.bg_fit_mode.min(1);
    Ok(cfg)
}

/// Computes a very dark scene-derived shadow base RGB (channels clamped `8..=22`)
/// so frosted glass subtly echoes the active theme without muddiness or glare.
fn theme_shadow_rgb(preset: &ThemePreset) -> (u8, u8, u8) {
    let t = parse_hex_color(preset.swatch_top).unwrap_or((16, 16, 20, 255));
    let m = parse_hex_color(preset.swatch_mid).unwrap_or((16, 16, 20, 255));
    let b = parse_hex_color(preset.swatch_bot).unwrap_or((16, 16, 20, 255));
    let ch = |a: u8, c: u8, d: u8| -> u8 {
        let avg = a as f32 * 0.30 + c as f32 * 0.40 + d as f32 * 0.30;
        (8.0 + avg * 0.12).round().clamp(8.0, 22.0) as u8
    };
    (ch(t.0, m.0, b.0), ch(t.1, m.1, b.1), ch(t.2, m.2, b.2))
}

/// Switches Relay's UI surfaces between opaque neutral graphite (`bg_active = false`)
/// and hue-tinted translucent frosted glass (`bg_active = true`) with a restrained
/// per-theme accent (pure monochrome white when `stock` or inactive).
pub fn apply_chrome_for_background(
    ui: &crate::MainWindow,
    bg_active: bool,
    dim_pct: u32,
    preset_id: &str,
) {
    let mac = ui.global::<crate::Mac>();
    let preset = find_preset(preset_id);
    let themed = bg_active && preset.effect_id != 0;

    let (accent, accent_hover, accent_soft, on_accent) = if themed {
        let (r0, g0, b0, _) = parse_hex_color(preset.accent_hex).unwrap_or((0xFF, 0xFF, 0xFF, 0xFF));
        // Blend 70% theme accent + 30% white for calm, cohesive desktop chrome.
        let r = (r0 as f32 * 0.70 + 255.0 * 0.30).round().clamp(0.0, 255.0) as u8;
        let g = (g0 as f32 * 0.70 + 255.0 * 0.30).round().clamp(0.0, 255.0) as u8;
        let b = (b0 as f32 * 0.70 + 255.0 * 0.30).round().clamp(0.0, 255.0) as u8;
        let lum = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0;
        let on = if lum > 0.52 {
            Color::from_rgb_u8(0x09, 0x09, 0x0B)
        } else {
            Color::from_rgb_u8(0xFF, 0xFF, 0xFF)
        };
        (
            Color::from_rgb_u8(r, g, b),
            Color::from_rgb_u8(r.saturating_add(14), g.saturating_add(14), b.saturating_add(14)),
            Color::from_argb_u8(0x26, r, g, b),
            on,
        )
    } else {
        (
            Color::from_rgb_u8(0xFF, 0xFF, 0xFF),
            Color::from_rgb_u8(0xF0, 0xF0, 0xF0),
            Color::from_argb_u8(0x1A, 0xFF, 0xFF, 0xFF),
            Color::from_rgb_u8(0x09, 0x09, 0x0B),
        )
    };

    mac.set_accent(accent);
    mac.set_accent_hover(accent_hover);
    mac.set_accent_soft(accent_soft);
    mac.set_on_accent(on_accent);
    mac.set_accent_blue(accent);
    mac.set_blue(accent);
    mac.set_danger_soft(Color::from_argb_u8(0x24, 0xE5, 0x48, 0x4D));

    if bg_active {
        let (sr, sg, sb) = if preset.effect_id != 0 {
            theme_shadow_rgb(preset)
        } else {
            (0x0C, 0x0C, 0x10)
        };
        // Pixel-art scenes get +12% glass opacity floor so crisp 1px details never break text legibility.
        let (sidebar_a, group_a, well_a, chip_a, chip_act_a) = if preset.is_pixel {
            (0x90, 0x88, 0x70, 0x52, 0x6E)
        } else {
            (0x78, 0x68, 0x52, 0x36, 0x54)
        };
        ui.set_bg_dim_opacity((dim_pct.min(80) as f32) / 100.0);
        mac.set_window(Color::from_argb_u8(0x00, 0x00, 0x00, 0x00));
        mac.set_sidebar(Color::from_argb_u8(sidebar_a, sr, sg, sb));
        mac.set_footer(Color::from_argb_u8(sidebar_a, sr, sg, sb));
        mac.set_group(Color::from_argb_u8(
            group_a,
            sr.saturating_add(4),
            sg.saturating_add(4),
            sb.saturating_add(6),
        ));
        mac.set_well(Color::from_argb_u8(
            well_a,
            sr.saturating_sub(2),
            sg.saturating_sub(2),
            sb.saturating_sub(2),
        ));
        mac.set_surface_overlay(Color::from_argb_u8(
            0xEE,
            sr.saturating_add(8),
            sg.saturating_add(8),
            sb.saturating_add(10),
        ));
        mac.set_group_border(Color::from_argb_u8(0x28, 0xFF, 0xFF, 0xFF));
        mac.set_seam(Color::from_argb_u8(0x22, 0xFF, 0xFF, 0xFF));
        mac.set_divider(Color::from_argb_u8(0x1A, 0xFF, 0xFF, 0xFF));
        mac.set_rim_top(Color::from_argb_u8(0x38, 0xFF, 0xFF, 0xFF));
        mac.set_chip_bg(Color::from_argb_u8(
            chip_a,
            sr.saturating_add(6),
            sg.saturating_add(6),
            sb.saturating_add(8),
        ));
        mac.set_chip_active_bg(Color::from_argb_u8(
            chip_act_a,
            sr.saturating_add(12),
            sg.saturating_add(12),
            sb.saturating_add(16),
        ));
        mac.set_chip_border(Color::from_argb_u8(0x2C, 0xFF, 0xFF, 0xFF));
        mac.set_sidebar_active(Color::from_argb_u8(0x24, 0xFF, 0xFF, 0xFF));
        mac.set_sidebar_hover(Color::from_argb_u8(0x14, 0xFF, 0xFF, 0xFF));
        mac.set_btn_top(Color::from_argb_u8(0x22, 0xFF, 0xFF, 0xFF));
        mac.set_btn_hover_top(Color::from_argb_u8(0x32, 0xFF, 0xFF, 0xFF));
        mac.set_btn_press(Color::from_argb_u8(0x16, 0xFF, 0xFF, 0xFF));
        mac.set_label(Color::from_argb_u8(0xFF, 0xFF, 0xFF, 0xFF));
        mac.set_label_sec(Color::from_argb_u8(0xFF, 0xE6, 0xE6, 0xEA));
        mac.set_label_ter(Color::from_argb_u8(0xFF, 0xC0, 0xC0, 0xCA));
    } else {
        ui.set_bg_dim_opacity(0.0);
        mac.set_chip_active_bg(accent_soft);
        mac.set_window(Color::from_argb_u8(0xFF, 0x17, 0x17, 0x17));
        mac.set_sidebar(Color::from_argb_u8(0xFF, 0x11, 0x11, 0x11));
        mac.set_footer(Color::from_argb_u8(0xFF, 0x11, 0x11, 0x11));
        mac.set_group(Color::from_argb_u8(0xFF, 0x1E, 0x1E, 0x1E));
        mac.set_well(Color::from_argb_u8(0xFF, 0x13, 0x13, 0x13));
        mac.set_surface_overlay(Color::from_argb_u8(0xFF, 0x20, 0x20, 0x20));
        mac.set_group_border(Color::from_argb_u8(0x0E, 0xFF, 0xFF, 0xFF));
        mac.set_seam(Color::from_argb_u8(0x0E, 0xFF, 0xFF, 0xFF));
        mac.set_divider(Color::from_argb_u8(0x0A, 0xFF, 0xFF, 0xFF));
        mac.set_rim_top(Color::from_argb_u8(0x1A, 0xFF, 0xFF, 0xFF));
        mac.set_chip_bg(Color::from_argb_u8(0x10, 0xFF, 0xFF, 0xFF));
        mac.set_chip_border(Color::from_argb_u8(0x1A, 0xFF, 0xFF, 0xFF));
        mac.set_sidebar_active(Color::from_argb_u8(0xFF, 0x21, 0x21, 0x21));
        mac.set_sidebar_hover(Color::from_argb_u8(0xFF, 0x1A, 0x1A, 0x1A));
        mac.set_btn_top(Color::from_argb_u8(0xFF, 0x28, 0x28, 0x28));
        mac.set_btn_hover_top(Color::from_argb_u8(0xFF, 0x32, 0x32, 0x32));
        mac.set_btn_press(Color::from_argb_u8(0xFF, 0x20, 0x20, 0x20));
        mac.set_label(Color::from_argb_u8(0xFF, 0xFF, 0xFF, 0xFF));
        mac.set_label_sec(Color::from_argb_u8(0xFF, 0xD4, 0xD4, 0xD4));
        mac.set_label_ter(Color::from_argb_u8(0xFF, 0x9E, 0x9E, 0x9E));
    }
}

/// Darkens an RGBA buffer in place by `dim_pct` (0..=80) using integer math.
fn apply_dim_inplace(rgba: &mut [u8], dim_pct: u32) {
    let dim = dim_pct.min(80);
    if dim == 0 {
        return;
    }
    let keep = 100 - dim;
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = ((i as u32 * keep + 50) / 100) as u8;
    }
    for px in rgba.chunks_exact_mut(4) {
        px[0] = lut[px[0] as usize];
        px[1] = lut[px[1] as usize];
        px[2] = lut[px[2] as usize];
    }
}

/// Renders a single static RGBA frame for any built-in preset (`0` = graphite, `1..=21` = scenes).
pub fn render_static_scene(effect: u8, w: u32, h: u32) -> Vec<u8> {
    let tw = w.max(16);
    let th = h.max(16);
    let mut r = LiveBgRenderer::with_size(tw, th);
    let _ = r.step(effect, 1.45);
    r.buf
}

/// Renders a thumbnail sized naturally for the theme (`80x48` crisp integer-grid for pixel art,
/// `160x96` smooth for scenic/weather/ambient).
pub fn render_theme_thumb(effect: u8) -> (Vec<u8>, u32, u32) {
    let (tw, th) = if preset_is_pixel(effect) {
        (PIXEL_THUMB_W, PIXEL_THUMB_H)
    } else {
        (THUMB_W, THUMB_H)
    };
    (render_static_scene(effect, tw, th), tw, th)
}

/// Procedural backdrop renderer with cached static base layer, IGN dithering,
/// and crisp integer-grid pixel-art support (reused buffers for low CPU/RAM).
pub struct LiveBgRenderer {
    base: Vec<u8>,
    base_effect: u8,
    buf: Vec<u8>,
    px_buf: Vec<u8>,
    w: u32,
    h: u32,
    time: f32,
    flash: f32,
    next_flash: f32,
    bolt_x: f32,
    bolt_segments: Vec<(f32, f32, f32, f32, f32)>,
}

impl Default for LiveBgRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveBgRenderer {
    pub fn new() -> Self {
        Self::with_size(LIVE_W, LIVE_H)
    }

    pub fn for_effect(effect_id: u8) -> Self {
        let (w, h) = live_dimensions_for_effect(effect_id);
        Self::with_size(w, h)
    }

    pub fn with_size(w: u32, h: u32) -> Self {
        let tw = w.max(16);
        let th = h.max(16);
        Self {
            base: Vec::new(),
            base_effect: u8::MAX,
            buf: Vec::new(),
            px_buf: Vec::new(),
            w: tw,
            h: th,
            time: 0.0,
            flash: 0.0,
            next_flash: 2.2,
            bolt_x: (tw / 2) as f32,
            bolt_segments: Vec::new(),
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    pub fn drop_buffers(&mut self) {
        self.base.clear();
        self.base.shrink_to_fit();
        self.base_effect = u8::MAX;
        self.buf.clear();
        self.buf.shrink_to_fit();
        self.px_buf.clear();
        self.px_buf.shrink_to_fit();
        self.bolt_segments.clear();
        self.bolt_segments.shrink_to_fit();
    }

    fn ensure_base(&mut self, effect: u8) {
        let needed = (self.w as usize) * (self.h as usize) * 4;
        if self.base_effect == effect && self.base.len() == needed {
            return;
        }
        self.base.resize(needed, 0);
        self.base_effect = effect;
        match effect {
            1..=5 => themes_scenic::bake_base(effect, &mut self.base, self.w, self.h),
            6..=12 | 19..=21 => themes_weather::bake_base(effect, &mut self.base, self.w, self.h),
            _ => {
                for px in self.base.chunks_exact_mut(4) {
                    px[0] = 0x17;
                    px[1] = 0x17;
                    px[2] = 0x17;
                    px[3] = 0xFF;
                }
            }
        }
    }

    /// Advances the procedural effect (`0..=21`) and bakes dim darkening into the low-res buffer
    /// so Slint skips a full-window software alpha-blend scrim every frame.
    pub fn step_dimmed(&mut self, effect: u8, dt_sec: f32, dim_pct: u32) -> &[u8] {
        let _ = self.step(effect, dt_sec);
        apply_dim_inplace(&mut self.buf, dim_pct);
        &self.buf
    }

    /// Advances the procedural effect (`0..=21`) and returns a borrowed RGBA slice of `w * h * 4`.
    pub fn step(&mut self, effect: u8, dt_sec: f32) -> &[u8] {
        let needed = (self.w as usize) * (self.h as usize) * 4;
        if self.buf.len() != needed {
            self.buf.resize(needed, 0);
        }
        let dt = if dt_sec.is_finite() {
            dt_sec.clamp(0.0, 0.25)
        } else {
            0.055
        };
        self.time = (self.time + dt) % 10_000.0;

        // Pixel-art themes render directly on an integer grid (native or nearest-upscaled).
        if (13..=18).contains(&effect) {
            if self.w <= PIXEL_LIVE_W && self.h <= PIXEL_LIVE_H {
                themes_pixel::render_pixel_frame(effect, &mut self.buf, self.w, self.h, self.time);
            } else {
                let px_needed = (PIXEL_LIVE_W as usize) * (PIXEL_LIVE_H as usize) * 4;
                if self.px_buf.len() != px_needed {
                    self.px_buf.resize(px_needed, 0);
                }
                themes_pixel::render_pixel_frame(
                    effect,
                    &mut self.px_buf,
                    PIXEL_LIVE_W,
                    PIXEL_LIVE_H,
                    self.time,
                );
                themes_pixel::upscale_nearest(
                    &self.px_buf,
                    PIXEL_LIVE_W,
                    PIXEL_LIVE_H,
                    &mut self.buf,
                    self.w,
                    self.h,
                );
            }
            return &self.buf;
        }

        self.ensure_base(effect);
        self.buf.copy_from_slice(&self.base);
        match effect {
            1 => themes_scenic::overlay_rain(&mut self.buf, self.w, self.h, self.time, 0.0),
            2 => themes_scenic::overlay_snow(&mut self.buf, self.w, self.h, self.time),
            3 => {
                self.next_flash -= dt;
                if self.next_flash <= 0.0 {
                    self.flash = 1.0;
                    let h = hash_u32((self.time * 100.0) as u32 ^ 0x9E37_79B9);
                    self.next_flash = 2.0 + ((h & 0xFF) as f32 / 255.0) * 3.8;
                    self.bolt_x = self.w as f32 * 0.18
                        + (((h >> 8) & 0xFF) as f32 / 255.0) * self.w as f32 * 0.64;
                    self.bolt_segments.clear();
                    build_forked_bolt(
                        self.bolt_x,
                        self.h as f32 * 0.12,
                        self.bolt_x
                            + (((h >> 16) & 0xFF) as f32 / 255.0 - 0.5) * self.w as f32 * 0.14,
                        self.h as f32 * 0.72,
                        self.w as f32 * 0.075,
                        1.0,
                        4,
                        h,
                        &mut self.bolt_segments,
                    );
                } else {
                    self.flash = (self.flash - dt * 3.4).max(0.0);
                }
                if self.flash > 0.04 {
                    themes_scenic::overlay_cloud_flash(
                        &mut self.buf,
                        self.w,
                        self.h,
                        self.bolt_x,
                        self.flash,
                    );
                }
                themes_scenic::overlay_rain(
                    &mut self.buf,
                    self.w,
                    self.h,
                    self.time,
                    self.flash * 0.65,
                );
                if self.flash > 0.25 {
                    themes_scenic::overlay_forked_bolt(
                        &mut self.buf,
                        self.w,
                        self.h,
                        &self.bolt_segments,
                        self.flash,
                    );
                }
            }
            4 => themes_scenic::overlay_sunset(&mut self.buf, self.w, self.h, self.time),
            5 => themes_scenic::overlay_aurora_curtains(&mut self.buf, self.w, self.h, self.time),
            6..=12 | 19..=21 => {
                themes_weather::overlay(effect, &mut self.buf, self.w, self.h, self.time)
            }
            _ => {}
        }
        &self.buf
    }
}

// ---------------------------------------------------------------------------
// Shared procedural raster & noise helpers (`pub(super)` for scene submodules)
// ---------------------------------------------------------------------------

#[inline]
pub(super) fn put_dithered(base: &mut [u8], w: u32, x: u32, y: u32, r: f32, g: f32, b: f32) {
    let d = (ign(x, y) - 0.5) * 1.1;
    let idx = ((y * w + x) * 4) as usize;
    base[idx] = (r + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 1] = (g + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 2] = (b + d).round().clamp(0.0, 255.0) as u8;
    base[idx + 3] = 255;
}

#[inline]
pub(super) fn blend_px(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.002 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    buf[idx] = (buf[idx] as f32 * inv + r * a).clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * inv + g * a).clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * inv + b * a).clamp(0.0, 255.0) as u8;
    buf[idx + 3] = 255;
}

#[inline]
pub(super) fn add_px(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    strength: f32,
) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || strength <= 0.002 {
        return;
    }
    let s = strength.clamp(0.0, 1.5);
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    buf[idx] = (buf[idx] as f32 + r * s).clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 + g * s).clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 + b * s).clamp(0.0, 255.0) as u8;
}

pub(super) fn bake_stars_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    seed: u32,
    max_y_frac: f32,
    density_div: u32,
    brightness: f32,
) {
    let count = ((w * h) / density_div).clamp(32, 260);
    let max_y = (h as f32 * max_y_frac) as i32;
    for i in 0..count {
        let hh = hash_u32(i.wrapping_mul(0x85EB_CA6B) ^ seed);
        let x = (hh & 0xFFFF) as f32 / 65535.0 * (w as f32 - 2.0) + 1.0;
        let y = ((hh >> 16) & 0xFFFF) as f32 / 65535.0 * (max_y.max(4) as f32);
        let fade = (1.0 - y / (max_y.max(1) as f32)).clamp(0.0, 1.0);
        let tw = (((hh >> 24) & 0xFF) as f32 / 255.0) * 0.65 + 0.35;
        let a = tw * fade * brightness;
        let warm = (hh & 3) == 0;
        let (sr, sg, sb) = if warm {
            (255.0, 232.0, 200.0)
        } else {
            (215.0, 232.0, 255.0)
        };
        let xi = x as i32;
        let yi = y as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let px = xi + dx;
                let py = yi + dy;
                if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                    let dist2 = (px as f32 - x).powi(2) + (py as f32 - y).powi(2);
                    let fall = (-dist2 * 2.2).exp() * a;
                    if fall > 0.01 {
                        let idx = ((py as u32 * w + px as u32) * 4) as usize;
                        base[idx] = (base[idx] as f32 + sr * fall).clamp(0.0, 255.0) as u8;
                        base[idx + 1] =
                            (base[idx + 1] as f32 + sg * fall).clamp(0.0, 255.0) as u8;
                        base[idx + 2] =
                            (base[idx + 2] as f32 + sb * fall).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn bake_ridge_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    y_frac: f32,
    amp: f32,
    seed: u32,
    freq: f32,
    col: (f32, f32, f32),
    mist: f32,
) {
    let w_f = w.max(1) as f32;
    let h_f = h.max(1) as f32;
    for x in 0..w {
        let xf = x as f32 / w_f;
        let n = fbm1(xf * freq, seed, 4) * 0.65 + (xf * freq * 0.45 + seed as f32).sin().abs() * 0.35;
        let ridge_y = (y_frac - n * amp) * h_f;
        let start_y = ridge_y.floor().max(0.0) as u32;
        for y in start_y..h {
            let fy = y as f32;
            let edge_cov = (fy - ridge_y + 0.5).clamp(0.0, 1.0);
            let depth_t = ((fy - ridge_y) / (h_f * 0.22)).clamp(0.0, 1.0);
            let a = edge_cov * (1.0 - mist * (1.0 - depth_t));
            let idx = ((y * w + x) * 4) as usize;
            let inv = 1.0 - a;
            base[idx] = (base[idx] as f32 * inv + col.0 * a).clamp(0.0, 255.0) as u8;
            base[idx + 1] = (base[idx + 1] as f32 * inv + col.1 * a).clamp(0.0, 255.0) as u8;
            base[idx + 2] = (base[idx + 2] as f32 * inv + col.2 * a).clamp(0.0, 255.0) as u8;
        }
    }
}

pub(super) fn draw_pine_line_buf(
    base: &mut [u8],
    w: u32,
    h: u32,
    y_frac: f32,
    seed: u32,
    col: (f32, f32, f32),
) {
    let base_y = (h as f32 * y_frac) as i32;
    let mut tx = 0i32;
    let mut i = 0u32;
    while tx < w as i32 + 12 {
        let hh = hash_u32(i.wrapping_mul(0x9E37_79B9) ^ seed);
        let th = ((h as f32) * (0.045 + (hh & 0xFF) as f32 / 255.0 * 0.085)) as i32;
        let hw_max = (th / 2).max(2);
        for row in 0..th {
            let hw = (row * hw_max) / th.max(1);
            let y = base_y - th + row;
            for dx in -hw..=hw {
                blend_px(base, w, h, tx + dx, y, col.0, col.1, col.2, 0.90);
            }
        }
        tx += (hw_max * 3 / 4).max(4) + ((hh >> 12) % 4) as i32;
        i += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_aa_streak_buf(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
) {
    let dy = y1 - y0;
    let dx = x1 - x0;
    let steps = dy.abs().max(dx.abs()).ceil().max(1.0) as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let px = x0 + dx * t;
        let py = y0 + dy * t;
        let ix = px.floor() as i32;
        let fx = px - ix as f32;
        let a = alpha * t;
        blend_px(buf, w, h, ix, py as i32, r, g, b, a * (1.0 - fx));
        blend_px(buf, w, h, ix + 1, py as i32, r, g, b, a * fx);
    }
}

#[inline]
pub(super) fn ign(x: u32, y: u32) -> f32 {
    let v = 52.982_918 * ((0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract());
    v.fract()
}

#[inline]
pub(super) fn lerp3(
    t: f32,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    c: (f32, f32, f32),
) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        let k = t * 2.0;
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
    } else {
        let k = (t - 0.5) * 2.0;
        (b.0 + (c.0 - b.0) * k, b.1 + (c.1 - b.1) * k, b.2 + (c.2 - b.2) * k)
    }
}

#[inline]
pub(super) fn lerp4(
    t: f32,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    c: (f32, f32, f32),
    d: (f32, f32, f32),
) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t < 0.34 {
        let k = t / 0.34;
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
    } else if t < 0.68 {
        let k = (t - 0.34) / 0.34;
        (b.0 + (c.0 - b.0) * k, b.1 + (c.1 - b.1) * k, b.2 + (c.2 - b.2) * k)
    } else {
        let k = (t - 0.68) / 0.32;
        (c.0 + (d.0 - c.0) * k, c.1 + (d.1 - c.1) * k, c.2 + (d.2 - c.2) * k)
    }
}

#[inline]
fn value_noise1(x: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let xf = x - xi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let a = (hash_u32((xi as u32) ^ seed) & 0xFFFF) as f32 / 65535.0;
    let b = (hash_u32((xi.wrapping_add(1) as u32) ^ seed) & 0xFFFF) as f32 / 65535.0;
    a + (b - a) * u
}

pub(super) fn fbm1(x: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves {
        sum += value_noise1(x * freq, seed.wrapping_add(o * 97)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

#[inline]
fn value_noise2(x: f32, y: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let h = |ix: i32, iy: i32| -> f32 {
        let k = (ix as u32).wrapping_mul(374_761_393)
            ^ (iy as u32).wrapping_mul(668_265_263)
            ^ seed;
        (hash_u32(k) & 0xFFFF) as f32 / 65535.0
    };
    let n00 = h(xi, yi);
    let n10 = h(xi + 1, yi);
    let n01 = h(xi, yi + 1);
    let n11 = h(xi + 1, yi + 1);
    let nx0 = n00 + (n10 - n00) * u;
    let nx1 = n01 + (n11 - n01) * u;
    nx0 + (nx1 - nx0) * v
}

pub(super) fn fbm2(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves {
        sum += value_noise2(x * freq, y * freq, seed.wrapping_add(o * 131)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.02;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

#[allow(clippy::too_many_arguments)]
fn build_forked_bolt(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    disp: f32,
    width: f32,
    depth: u32,
    seed: u32,
    out: &mut Vec<(f32, f32, f32, f32, f32)>,
) {
    if depth == 0 {
        out.push((x0, y0, x1, y1, width));
        return;
    }
    let h = hash_u32(seed);
    let off = ((h & 0xFFFF) as f32 / 65535.0 - 0.5) * disp;
    let mx = (x0 + x1) * 0.5 + off;
    let my = (y0 + y1) * 0.5;
    build_forked_bolt(
        x0,
        y0,
        mx,
        my,
        disp * 0.52,
        width,
        depth - 1,
        seed.wrapping_mul(31) ^ 0x17,
        out,
    );
    build_forked_bolt(
        mx,
        my,
        x1,
        y1,
        disp * 0.52,
        width,
        depth - 1,
        seed.wrapping_mul(37) ^ 0x53,
        out,
    );
    if depth >= 2 && ((h >> 20) & 3) == 0 {
        let dir = if (h & 1) == 0 { 1.0 } else { -1.0 };
        let bx = mx + dir * (disp * 0.9 + 18.0);
        let by = my + (y1 - y0) * 0.48;
        build_forked_bolt(
            mx,
            my,
            bx,
            by,
            disp * 0.45,
            width * 0.55,
            depth - 2,
            seed.wrapping_mul(17) ^ 0x99,
            out,
        );
    }
}

#[inline]
pub(super) fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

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
    fn parse_hex_color_valid_and_invalid() {
        assert_eq!(parse_hex_color("#171717"), Some((0x17, 0x17, 0x17, 0xFF)));
        assert_eq!(
            parse_hex_color(" #4c8dff80 "),
            Some((0x4C, 0x8D, 0xFF, 0x80))
        );
        assert_eq!(parse_hex_color("171717"), None);
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
    }

    #[test]
    fn find_preset_lookup_and_legacy_mapping() {
        assert_eq!(PRESETS.len(), 22);
        // Unique IDs and effect_ids.
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_fx = std::collections::HashSet::new();
        for p in PRESETS {
            assert!(seen_ids.insert(p.id), "duplicate preset id: {}", p.id);
            assert!(
                seen_fx.insert(p.effect_id),
                "duplicate effect_id: {}",
                p.effect_id
            );
            assert!(parse_hex_color(p.accent_hex).is_some());
            assert!(parse_hex_color(p.swatch_top).is_some());
            assert!(parse_hex_color(p.swatch_mid).is_some());
            assert!(parse_hex_color(p.swatch_bot).is_some());
            assert!((0..=3).contains(&p.category));
            assert_eq!(p.is_pixel, p.category == CAT_PIXEL);
        }
        assert_eq!(find_preset("stock").id, "stock");
        assert_eq!(find_preset("sunset").id, "sunset");
        assert_eq!(find_preset("rain").id, "rain");
        assert_eq!(find_preset("snow").id, "snow");
        assert_eq!(find_preset("thunder").id, "thunder");
        assert_eq!(find_preset("aurora").id, "aurora");
        assert_eq!(find_preset("px_night_city").id, "px_night_city");
        assert_eq!(find_preset("sakura_breeze").id, "sakura_breeze");
        assert_eq!(find_preset("graphite").id, "stock");
        assert_eq!(find_preset("midnight_blue").id, "rain");
        assert_eq!(find_preset("nonexistent_theme").id, "stock");
        assert_eq!(crate::types::ThemeConfig::default().active_id, "stock");
    }

    #[test]
    fn background_json_round_trip() {
        let dir = std::env::temp_dir().join("relay_theme_test");
        let _ = std::fs::create_dir_all(&dir);
        let ok_path = dir.join("valid_bg.json");
        let bad_path = dir.join("invalid_bg.json");

        let cfg = crate::types::ThemeConfig {
            active_id: "px_campfire".to_string(),
            live_enabled: true,
            live_effect: 14,
            bg_dim: 35,
            bg_zoom: 120,
            ..Default::default()
        };
        export_theme_json(&ok_path, &cfg).expect("export valid background");
        let loaded = import_theme_json(&ok_path).expect("import valid background");
        assert_eq!(loaded.active_id, "px_campfire");
        assert_eq!(loaded.live_effect, 14);
        assert!(loaded.live_enabled);
        assert_eq!(loaded.bg_dim, 35);
        assert_eq!(loaded.bg_zoom, 120);

        std::fs::write(&bad_path, r#"{not valid json"}"#).unwrap();
        assert!(import_theme_json(&bad_path).is_err());

        let _ = std::fs::remove_file(&ok_path);
        let _ = std::fs::remove_file(&bad_path);
    }

    #[test]
    fn static_scene_and_thumbs_render_all_effects() {
        for effect in 1u8..=21 {
            let rgba = render_static_scene(effect, 64, 48);
            assert_eq!(rgba.len(), 64 * 48 * 4, "effect {effect}");
            assert_eq!(rgba[3], 255, "effect {effect}");
            let (thumb, tw, th) = render_theme_thumb(effect);
            if preset_is_pixel(effect) {
                assert_eq!((tw, th), (PIXEL_THUMB_W, PIXEL_THUMB_H));
            } else {
                assert_eq!((tw, th), (THUMB_W, THUMB_H));
            }
            assert_eq!(thumb.len(), (tw * th * 4) as usize);
        }
    }

    #[test]
    fn live_bg_renderer_frame_size_and_buffer_reuse() {
        let mut r = LiveBgRenderer::new();
        assert_eq!(r.dimensions(), (LIVE_W, LIVE_H));
        let expected_len = (LIVE_W * LIVE_H * 4) as usize;

        let first_ptr = {
            let f = r.step(1, 0.055);
            assert_eq!(f.len(), expected_len);
            f.as_ptr()
        };

        for effect in 1u8..=21 {
            let f = r.step(effect, 0.055);
            assert_eq!(f.len(), expected_len, "effect {effect}");
            assert_eq!(
                f.as_ptr(),
                first_ptr,
                "buffer must be reused across frames (effect {effect})"
            );
        }

        r.drop_buffers();
        assert_eq!(r.buf.capacity(), 0);
        assert_eq!(r.base.capacity(), 0);
        assert_eq!(r.px_buf.capacity(), 0);
        assert_eq!(r.bolt_segments.capacity(), 0);

        let mut pr = LiveBgRenderer::for_effect(13);
        assert_eq!(pr.dimensions(), (PIXEL_LIVE_W, PIXEL_LIVE_H));
        assert_eq!(
            pr.step(13, 0.055).len(),
            (PIXEL_LIVE_W * PIXEL_LIVE_H * 4) as usize
        );

        let mut px = [200u8, 100, 50, 255];
        apply_dim_inplace(&mut px, 50);
        assert_eq!(px, [100, 50, 25, 255]);
    }
}
