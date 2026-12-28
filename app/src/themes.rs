//! Themes & Backgrounds plugin backend for Relay v3.
//!
//! Provides 22 procedural backdrops across 4 categories (Classic, Weather, Pixel Art,
//! Ambient) plus custom Image/GIF/Video media under neutral frosted dark graphite glass.
//!
//! Scenes and media are drawn by the `themes` plugin; Relay keeps the preset list and chrome colors.

use crate::plugin_abi::{Backdrop, MediaOptions, RelaySlice, ThemesService};
use crate::plugin_host::{Handle, Service};
use crate::types::ThemeColors;
use slint::{Color, ComponentHandle};
use std::ffi::c_void;
use std::path::Path;

const MAX_THEME_JSON_BYTES: u64 = 64 * 1024;
// Half the window at 100% scaling: sharp enough for soft scenery.
const LIVE_W: u32 = 440;
const LIVE_H: u32 = 370;
pub const PIXEL_LIVE_W: u32 = 160;
pub const PIXEL_LIVE_H: u32 = 135;
pub const THUMB_W: u32 = 320;
pub const THUMB_H: u32 = 270;
pub const PIXEL_THUMB_W: u32 = 80;
pub const PIXEL_THUMB_H: u32 = 68;

/// Scene time shown in stills.
const STILL_AT_SEC: f32 = 1.45;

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

/// Theme accent blended with 30% white for calm chrome, plus whether dark text reads on it.
fn accent_rgb(preset: &ThemePreset) -> (u8, u8, u8, bool) {
    let (r0, g0, b0, _) = parse_hex_color(preset.accent_hex).unwrap_or((0xFF, 0xFF, 0xFF, 0xFF));
    let mix = |c: u8| (c as f32 * 0.70 + 255.0 * 0.30).round().clamp(0.0, 255.0) as u8;
    let (r, g, b) = (mix(r0), mix(g0), mix(b0));
    let lum = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0;
    (r, g, b, lum > 0.52)
}

/// Solid `0xRRGGBB` colors for windows with no scene behind them (spot editor, Floating Mini Bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub window: u32,
    pub surface: u32,
    pub group: u32,
    pub well: u32,
    pub btn: u32,
    pub btn_hover: u32,
    pub btn_press: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub on_accent: u32,
}

const STOCK_PALETTE: Palette = Palette {
    window: 0x171717,
    surface: 0x202020,
    group: 0x1E1E1E,
    well: 0x131313,
    btn: 0x282828,
    btn_hover: 0x323232,
    btn_press: 0x202020,
    accent: 0xFFFFFF,
    accent_hover: 0xF0F0F0,
    on_accent: 0x09090B,
};

impl Default for Palette {
    fn default() -> Self {
        STOCK_PALETTE
    }
}

pub fn opaque_palette(preset_id: &str) -> Palette {
    let preset = find_preset(preset_id);
    if preset.effect_id == 0 {
        return STOCK_PALETTE;
    }
    let rgb = |r: u8, g: u8, b: u8| u32::from_be_bytes([0, r, g, b]);
    let (sr, sg, sb) = theme_shadow_rgb(preset);
    let lift = |n: u8| rgb(sr + n, sg + n, sb + n + n / 4);
    let (r, g, b, dark_text) = accent_rgb(preset);
    Palette {
        window: lift(8),
        surface: lift(14),
        group: lift(12),
        well: lift(3),
        btn: lift(24),
        btn_hover: lift(34),
        btn_press: lift(16),
        accent: rgb(r, g, b),
        accent_hover: rgb(r.saturating_add(14), g.saturating_add(14), b.saturating_add(14)),
        on_accent: if dark_text { 0x09090B } else { 0xFFFFFF },
    }
}

/// The palette in force: stock while the Themes plugin is off or your own picture is shown.
pub fn active_palette(cfg: &crate::types::AppConfig) -> Palette {
    if cfg.plugins.is_enabled(crate::plugins::PLUGIN_THEMES) && cfg.theme.bg_media_path.trim().is_empty() {
        opaque_palette(&cfg.theme.active_id)
    } else {
        STOCK_PALETTE
    }
}

pub fn apply_palette(mac: crate::Mac<'_>, p: &Palette) {
    let c = |v: u32| Color::from_argb_encoded(0xFF00_0000 | v);
    let soft_alpha = if *p == STOCK_PALETTE { 0x1A00_0000 } else { 0x2600_0000 };
    let soft = Color::from_argb_encoded(soft_alpha | p.accent);
    mac.set_window(c(p.window));
    mac.set_surface_overlay(c(p.surface));
    mac.set_group(c(p.group));
    mac.set_well(c(p.well));
    mac.set_btn_top(c(p.btn));
    mac.set_btn_hover_top(c(p.btn_hover));
    mac.set_btn_press(c(p.btn_press));
    mac.set_accent(c(p.accent));
    mac.set_accent_blue(c(p.accent));
    mac.set_blue(c(p.accent));
    mac.set_accent_hover(c(p.accent_hover));
    mac.set_accent_soft(soft);
    mac.set_chip_active_bg(soft);
    mac.set_on_accent(c(p.on_accent));
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    fn luminance(v: u32) -> f32 {
        let [_, r, g, b] = v.to_be_bytes();
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn stock_is_stock_and_every_theme_reads() {
        assert_eq!(opaque_palette("stock"), STOCK_PALETTE);
        for preset in PRESETS {
            let p = opaque_palette(preset.id);
            assert!(contrast(p.accent, p.on_accent) >= 4.5, "{}: accent text", preset.id);
            assert!(contrast(p.window, 0xFFFFFF) >= 7.0, "{}: window text", preset.id);
            if preset.effect_id != 0 {
                assert_ne!(p, STOCK_PALETTE, "{}", preset.id);
            }
        }
    }
}

/// Switches Relay's UI surfaces between opaque neutral graphite (`bg_active = false`)
/// and hue-tinted translucent frosted glass (`bg_active = true`) with a restrained
/// per-theme accent (pure monochrome white when `stock` or inactive).
pub fn apply_chrome_for_background(
    ui: &crate::MainWindow,
    bg_active: bool,
    preset_id: &str,
) {
    let mac = ui.global::<crate::Mac>();
    let preset = find_preset(preset_id);
    let themed = bg_active && preset.effect_id != 0;

    let (accent, accent_hover, accent_soft, on_accent) = if themed {
        let (r, g, b, dark_text) = accent_rgb(preset);
        let on = if dark_text {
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
        let (chip_a, chip_act_a) = if preset.is_pixel { (0x52, 0x6E) } else { (0x36, 0x54) };
        // The frosted glass picture already holds the panel color, so panels add nothing on top.
        let clear = Color::from_argb_u8(0, 0, 0, 0);
        mac.set_window(clear);
        mac.set_sidebar(clear);
        mac.set_footer(clear);
        mac.set_group(clear);
        mac.set_well(Color::from_argb_u8(0x48, 0x00, 0x00, 0x00));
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

/// A background ready to show: the picture, and the frosted glass version for inside the panels.
pub struct Shown {
    pub sharp: slint::Image,
    pub glass: slint::Image,
}

pub fn show_background(ui: &crate::MainWindow, shown: Shown) {
    let mac = ui.global::<crate::Mac>();
    mac.set_glass_scale(ui.window().scale_factor());
    mac.set_glass(shown.glass);
    ui.set_bg_image(shown.sharp);
}

pub fn clear_background(ui: &crate::MainWindow) {
    show_background(ui, Shown { sharp: Default::default(), glass: Default::default() });
}

/// Color of the frosted glass, `0xAARRGGBB`. Pixel art has hard, bright details, so it gets more.
fn glass_tint(effect: u8) -> u32 {
    let preset = find_preset_by_effect(effect);
    let ((r, g, b), a) = match (preset.effect_id, preset.is_pixel) {
        (0, _) => ((0x0C, 0x0C, 0x10), 0x8Cu32),
        (_, true) => (theme_shadow_rgb(preset), 0x9C),
        (_, false) => (theme_shadow_rgb(preset), 0x84),
    };
    a << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

type Pixels = slint::SharedPixelBuffer<slint::Rgb8Pixel>;

const FADE_FRAMES: u32 = 9;

/// Draws scenes and custom pictures with the plugin. Returns `None` when the plugin is missing.
pub struct LiveBgRenderer {
    handle: Handle<ThemesService>,
    w: u32,
    h: u32,
    /// Sharp and glass, used in turns: one pair is on screen while the other is drawn.
    frames: [[Pixels; 2]; 2],
    effect: u8,
    /// The last frame of the previous theme and how many frames of the fade are done.
    fade: Option<([Pixels; 2], u32)>,
}

impl LiveBgRenderer {
    pub fn with_size(w: u32, h: u32) -> Option<Self> {
        let (w, h) = (w.max(16), h.max(16));
        let handle = Self::open(w, h)?;
        let frames = std::array::from_fn(|_| std::array::from_fn(|_| Pixels::new(0, 0)));
        Some(Self { handle, w, h, frames, effect: 0, fade: None })
    }

    fn open(w: u32, h: u32) -> Option<Handle<ThemesService>> {
        Handle::new(
            |s: &ThemesService| unsafe { (s.renderer_new)(w, h) },
            |s, p| unsafe { (s.renderer_free)(p) },
        )
    }

    pub fn for_effect(effect: u8) -> Option<Self> {
        let (w, h) = live_dimensions_for_effect(effect);
        Self::with_size(w, h)
    }

    /// Pixel art and scenery are drawn at different sizes.
    fn fit(&mut self, effect: u8) -> Option<()> {
        let size = live_dimensions_for_effect(effect);
        if size != (self.w, self.h) {
            self.handle = Self::open(size.0, size.1)?;
            (self.w, self.h) = size;
        }
        Some(())
    }

    /// Advances the scene by `dt_sec` and returns it as an image.
    pub fn step(&mut self, effect: u8, dt_sec: f32, dim_pct: u32) -> Option<slint::Image> {
        self.fit(effect)?;
        self.handle
            .call(|s, p| unsafe {
                let frame = (s.renderer_step)(p, effect, dt_sec, dim_pct);
                rgba_image(frame.as_bytes(), self.w, self.h)
            })
            .flatten()
    }

    /// Advances the scene by `dt_sec` and draws it as large as `size`, so showing it is a plain
    /// copy. With `fade` on, a different scene than last time fades in over the next frames.
    pub fn draw(&mut self, effect: u8, dt_sec: f32, dim_pct: u32, size: slint::PhysicalSize, fade: bool) -> Option<Shown> {
        self.fit(effect)?;
        let on_screen = &self.frames[0];
        if effect != self.effect {
            let can_fade = fade && self.effect != 0 && on_screen[0].width() == size.width && on_screen[0].height() == size.height;
            self.fade = can_fade.then(|| (on_screen.clone(), 0));
            self.effect = effect;
        }
        // Headings sit right on the picture, and pixel art is full of small bright blocks.
        let dim_pct = if preset_is_pixel(effect) { 100 - (100 - dim_pct.min(100)) * 66 / 100 } else { dim_pct };
        self.present(size, glass_tint(effect), |s, p, out| unsafe {
            (s.renderer_draw)(p, effect, dt_sec, dim_pct, out)
        })
    }

    pub fn draw_picture(&mut self, (rgba, w, h, _): &MediaFrame, dim_pct: u32, size: slint::PhysicalSize) -> Option<Shown> {
        self.present(size, glass_tint(0), |s, p, out| unsafe {
            (s.renderer_draw_picture)(p, RelaySlice { ptr: rgba.as_ptr(), len: rgba.len() }, *w, *h, dim_pct, out)
        })
    }

    fn present(
        &mut self,
        size: slint::PhysicalSize,
        tint: u32,
        draw: impl FnOnce(&ThemesService, *mut c_void, *const Backdrop) -> bool,
    ) -> Option<Shown> {
        let (width, height) = (size.width, size.height);
        if width == 0 || height == 0 {
            return None;
        }
        self.frames.swap(0, 1);
        for frame in &mut self.frames[0] {
            if (frame.width(), frame.height()) != (width, height) {
                *frame = Pixels::new(width, height);
            }
        }
        let [sharp, glass] = &mut self.frames[0];
        let out = Backdrop {
            width,
            height,
            sharp: sharp.make_mut_bytes().as_mut_ptr(),
            glass: glass.make_mut_bytes().as_mut_ptr(),
            tint,
        };
        if !self.handle.call(|s, p| draw(s, p, &out))? {
            return None;
        }
        if let Some((old, done)) = &mut self.fade {
            *done += 1;
            let keep = 256 - *done * 256 / FADE_FRAMES;
            for (new, old) in self.frames[0].iter_mut().zip(old.iter()) {
                if new.as_bytes().len() == old.as_bytes().len() {
                    for (n, o) in new.make_mut_bytes().iter_mut().zip(old.as_bytes()) {
                        *n = ((*n as u32 * (256 - keep) + *o as u32 * keep) >> 8) as u8;
                    }
                }
            }
            if *done >= FADE_FRAMES {
                self.fade = None;
            }
        }
        let [sharp, glass] = &self.frames[0];
        Some(Shown { sharp: slint::Image::from_rgb8(sharp.clone()), glass: slint::Image::from_rgb8(glass.clone()) })
    }

    fn rgba(&mut self, effect: u8, dt_sec: f32) -> Option<Vec<u8>> {
        self.handle
            .call(|s, p| unsafe { (s.renderer_step)(p, effect, dt_sec, 0).as_bytes().to_vec() })
    }
}

pub fn rgba_image(rgba: &[u8], w: u32, h: u32) -> Option<slint::Image> {
    if rgba.len() != w as usize * h as usize * 4 {
        return None;
    }
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, w, h);
    Some(slint::Image::from_rgba8(buf))
}

/// A still of the scene as large as `size`, for when animations are off.
pub fn still_image(effect: u8, dim_pct: u32, size: slint::PhysicalSize) -> Option<Shown> {
    LiveBgRenderer::for_effect(effect)?.draw(effect, STILL_AT_SEC, dim_pct, size, false)
}

/// A still of the scene, taken at a moment that shows it well.
pub fn render_static_scene(effect: u8, w: u32, h: u32) -> Option<Vec<u8>> {
    LiveBgRenderer::with_size(w, h)?.rgba(effect, STILL_AT_SEC)
}

pub fn render_theme_thumb(effect: u8) -> Option<(Vec<u8>, u32, u32)> {
    let (w, h) = if preset_is_pixel(effect) {
        (PIXEL_THUMB_W, PIXEL_THUMB_H)
    } else {
        (THUMB_W, THUMB_H)
    };
    render_static_scene(effect, w, h).map(|rgba| (rgba, w, h))
}

/// `(RGBA pixels, width, height, delay in ms)`
pub type MediaFrame = (Vec<u8>, u32, u32, u32);

/// Decodes the custom background; animations return more than one frame.
pub fn load_media(cfg: &crate::types::ThemeConfig, max_w: u32, max_h: u32) -> Result<Vec<MediaFrame>, String> {
    #[derive(Default)]
    struct Loaded {
        frames: Vec<MediaFrame>,
        error: String,
    }
    unsafe extern "C" fn on_frame(ctx: *mut c_void, rgba: RelaySlice, w: u32, h: u32, delay_ms: u32) {
        (*(ctx as *mut Loaded)).frames.push((rgba.as_bytes().to_vec(), w, h, delay_ms));
    }
    unsafe extern "C" fn on_error(ctx: *mut c_void, text: RelaySlice) {
        (*(ctx as *mut Loaded)).error = text.to_text();
    }
    let ext = Path::new(&cfg.bg_media_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let options = MediaOptions {
        is_video: matches!(ext.as_str(), "mp4" | "webm" | "mov" | "avi"),
        max_w,
        max_h,
        fit_mode: cfg.bg_fit_mode,
        zoom: cfg.bg_zoom,
        pan_x: cfg.bg_pan_x,
        pan_y: cfg.bg_pan_y,
        dim_pct: 0,
    };
    let mut loaded = Loaded::default();
    let ok = ThemesService::call(|s| unsafe {
        let ctx = &mut loaded as *mut Loaded as *mut c_void;
        (s.load_media)(RelaySlice::new(&cfg.bg_media_path), options, ctx, on_frame, on_error)
    });
    match ok {
        Some(false) => Err(loaded.error),
        _ => Ok(loaded.frames),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_another_theme_fades_and_ends_on_the_new_one() {
        let _dev = crate::plugin_host::DevPlugins::all();
        let size = slint::PhysicalSize::new(60, 50);
        let mean = |live: &LiveBgRenderer| live.frames[0][0].as_bytes().iter().map(|b| *b as u32).sum::<u32>() / 9000;
        let mut live = LiveBgRenderer::for_effect(4).unwrap();
        live.draw(4, 0.05, 0, size, true).unwrap();
        let bright = mean(&live);
        live.draw(11, 0.05, 0, size, true).unwrap();
        let first = mean(&live);
        for _ in 0..FADE_FRAMES {
            live.draw(11, 0.05, 0, size, true).unwrap();
        }
        let dark = mean(&live);
        assert!(live.fade.is_none());
        assert!(dark < first && first < bright, "{bright} {first} {dark}");
    }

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
            live_effect: 14,
            bg_dim: 35,
            bg_zoom: 120,
            ..Default::default()
        };
        export_theme_json(&ok_path, &cfg).expect("export valid background");
        let loaded = import_theme_json(&ok_path).expect("import valid background");
        assert_eq!(loaded.active_id, "px_campfire");
        assert_eq!(loaded.live_effect, 14);
        assert_eq!(loaded.bg_dim, 35);
        assert_eq!(loaded.bg_zoom, 120);

        std::fs::write(&bad_path, r#"{not valid json"}"#).unwrap();
        assert!(import_theme_json(&bad_path).is_err());

        let _ = std::fs::remove_file(&ok_path);
        let _ = std::fs::remove_file(&bad_path);
    }

    #[test]
    fn every_scene_renders_through_the_plugin() {
        let _dev = crate::plugin_host::DevPlugins::all();
        for effect in 1u8..=21 {
            let (rgba, w, h) = render_theme_thumb(effect).unwrap();
            assert_eq!((w, h) == (PIXEL_THUMB_W, PIXEL_THUMB_H), preset_is_pixel(effect));
            assert_eq!(rgba.len(), (w * h * 4) as usize, "effect {effect}");
            let mut live = LiveBgRenderer::for_effect(effect).unwrap();
            assert!(live.step(effect, 0.055, 10).is_some(), "effect {effect}");
            for size in [(330, 210), (330, 210), (500, 420)] {
                let size = slint::PhysicalSize::new(size.0, size.1);
                let shown = live.draw(effect, 0.055, 10, size, true).unwrap();
                assert_eq!((shown.sharp.size().width, shown.glass.size().height), (size.width, size.height), "effect {effect}");
            }
        }
    }

    #[test]
    fn media_loads_through_the_plugin_or_explains_why_not() {
        let _dev = crate::plugin_host::DevPlugins::all();
        let mut cfg = crate::types::ThemeConfig {
            bg_media_path: concat!(env!("CARGO_MANIFEST_DIR"), "/assets/demo-floating-bar.gif").into(),
            ..Default::default()
        };
        let frames = load_media(&cfg, 390, 340).unwrap();
        assert!(frames.len() > 1);
        assert!(rgba_image(&frames[0].0, frames[0].1, frames[0].2).is_some());
        cfg.bg_media_path = "missing.png".into();
        assert!(!load_media(&cfg, 390, 340).unwrap_err().is_empty());
    }
}
