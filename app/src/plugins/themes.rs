//! Themes & Backgrounds plugin backend.
//!
//! Painted scenes with gentle motion, plus custom Image/GIF/Video media, under frosted dark
//! glass.
//!
//! Scenes and media are drawn by the `themes` plugin; Relay keeps the preset list and chrome colors.

use crate::plugins::abi::{Backdrop, MediaOptions, RelaySlice, ThemesService};
use crate::plugins::host::{Handle, Service};
use slint::{Color, ComponentHandle};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_THEME_JSON_BYTES: u64 = 64 * 1024;
// Half the window at 100% scaling: sharp enough for soft scenery.
const LIVE_W: u32 = 880;
const LIVE_H: u32 = 740;
pub const THUMB_W: u32 = 320;
pub const THUMB_H: u32 = 270;

/// Scene time shown in stills.
const STILL_AT_SEC: f32 = 1.45;

#[derive(Clone, Copy, Debug)]
pub struct ThemePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub name_key: &'static str,
    /// 0 = Stock (none), 32..=47 = the painted scenes.
    pub effect_id: u8,
    /// The closest scene of a Themes plugin older than 3.0, which does not know `effect_id`.
    old_effect_id: u8,
    pub swatch_top: &'static str,
    pub swatch_mid: &'static str,
    pub swatch_bot: &'static str,
}

pub static PRESETS: &[ThemePreset] = &[
    ThemePreset {
        id: "stock",
        name: "Stock",
        name_key: "welcome_theme_stock",
        effect_id: 0,
        old_effect_id: 0,
        swatch_top: "#222222",
        swatch_mid: "#1A1A1A",
        swatch_bot: "#121212",
    },
    ThemePreset {
        id: "rainy_window",
        name: "Rainy Window",
        name_key: "theme_name_rainy_window",
        effect_id: 32,
        old_effect_id: 1,
        swatch_top: "#43343C",
        swatch_mid: "#4A3A42",
        swatch_bot: "#46261C",
    },
    ThemePreset {
        id: "snow_cabin",
        name: "Snow Cabin",
        name_key: "theme_name_snow_cabin",
        effect_id: 33,
        old_effect_id: 2,
        swatch_top: "#6C749C",
        swatch_mid: "#3B3542",
        swatch_bot: "#7A6D82",
    },
    ThemePreset {
        id: "fireside",
        name: "Fireside",
        name_key: "theme_name_fireside",
        effect_id: 34,
        old_effect_id: 20,
        swatch_top: "#422925",
        swatch_mid: "#55362E",
        swatch_bot: "#723923",
    },
    ThemePreset {
        id: "campfire",
        name: "Campfire",
        name_key: "theme_name_campfire",
        effect_id: 35,
        old_effect_id: 14,
        swatch_top: "#666A92",
        swatch_mid: "#4E3F4C",
        swatch_bot: "#4E362E",
    },
    ThemePreset {
        id: "night_train",
        name: "Night Train",
        name_key: "theme_name_night_train",
        effect_id: 36,
        old_effect_id: 2,
        swatch_top: "#572A1D",
        swatch_mid: "#6F5660",
        swatch_bot: "#321B1F",
    },
    ThemePreset {
        id: "greenhouse",
        name: "Greenhouse",
        name_key: "theme_name_greenhouse",
        effect_id: 37,
        old_effect_id: 5,
        swatch_top: "#516468",
        swatch_mid: "#565048",
        swatch_bot: "#452F1F",
    },
    ThemePreset {
        id: "corner_cafe",
        name: "Corner Cafe",
        name_key: "theme_name_corner_cafe",
        effect_id: 38,
        old_effect_id: 13,
        swatch_top: "#4F4C62",
        swatch_mid: "#7E5651",
        swatch_bot: "#6E5248",
    },
    ThemePreset {
        id: "boathouse",
        name: "Boathouse",
        name_key: "theme_name_boathouse",
        effect_id: 39,
        old_effect_id: 4,
        swatch_top: "#64616D",
        swatch_mid: "#5B3D41",
        swatch_bot: "#453436",
    },
    ThemePreset {
        id: "cherry_blossom",
        name: "Cherry Blossom",
        name_key: "theme_name_cherry_blossom",
        effect_id: 40,
        old_effect_id: 8,
        swatch_top: "#6C5589",
        swatch_mid: "#C591A7",
        swatch_bot: "#865B7C",
    },
    ThemePreset {
        id: "northern_lights",
        name: "Northern Lights",
        name_key: "theme_name_northern_lights",
        effect_id: 41,
        old_effect_id: 5,
        swatch_top: "#18314E",
        swatch_mid: "#366577",
        swatch_bot: "#516D78",
    },
    ThemePreset {
        id: "lighthouse",
        name: "Lighthouse",
        name_key: "theme_name_lighthouse",
        effect_id: 42,
        old_effect_id: 4,
        swatch_top: "#353864",
        swatch_mid: "#A2788F",
        swatch_bot: "#433F68",
    },
    ThemePreset {
        id: "thunderstorm",
        name: "Thunderstorm",
        name_key: "theme_name_thunderstorm",
        effect_id: 43,
        old_effect_id: 3,
        swatch_top: "#39344D",
        swatch_mid: "#585C7B",
        swatch_bot: "#464143",
    },
    ThemePreset {
        id: "neon_street",
        name: "Neon Street",
        name_key: "theme_name_neon_street",
        effect_id: 44,
        old_effect_id: 19,
        swatch_top: "#2C234C",
        swatch_mid: "#503363",
        swatch_bot: "#683F5E",
    },
    ThemePreset {
        id: "under_the_sea",
        name: "Under the Sea",
        name_key: "theme_name_under_the_sea",
        effect_id: 45,
        old_effect_id: 21,
        swatch_top: "#3D96A2",
        swatch_mid: "#2A7191",
        swatch_bot: "#445F7C",
    },
    ThemePreset {
        id: "space_station",
        name: "Space Station",
        name_key: "theme_name_space_station",
        effect_id: 46,
        old_effect_id: 17,
        swatch_top: "#3D3555",
        swatch_mid: "#3C4168",
        swatch_bot: "#5F5A66",
    },
    ThemePreset {
        id: "game_room",
        name: "Game Room",
        name_key: "theme_name_game_room",
        effect_id: 47,
        old_effect_id: 18,
        swatch_top: "#2C1F49",
        swatch_mid: "#413561",
        swatch_bot: "#443458",
    },
];

/// The scenes Themes 3.1 added, and the closest one of Themes 3.0 for each.
pub const FIRST_NEW_EFFECT: u8 = 40;
const BEFORE_3_1: [u8; 8] = [37, 33, 39, 32, 38, 36, 36, 38];

/// Whether the installed plugin has the newest scenes. Plugins only update when the user says so,
/// and an older one answers with one flat color.
pub fn plugin_has_new_scenes() -> bool {
    LiveBgRenderer::open(16, 16)
        .and_then(|handle| {
            handle.call(|s, p| unsafe {
                let frame = (s.renderer_step)(p, FIRST_NEW_EFFECT, 0.0, 0);
                let px = frame.as_bytes();
                px.chunks_exact(4).any(|q| q[..3] != px[..3])
            })
        })
        .unwrap_or(true)
}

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

/// Finds a painted scene by ID. Themes from older versions become the closest scene.
pub fn find_preset(id: &str) -> &'static ThemePreset {
    let mapped = match id {
        "graphite" | "snow_light" => "stock",
        "rain" | "monsoon" | "midnight_blue" | "px_rainy_window" => "rainy_window",
        "snow" | "blizzard" | "emerald_glass" | "rose_velvet" => "snow_cabin",
        "sunset" | "sunset_amber" | "golden_fog" | "autumn_wind" | "px_ocean_sunset" => "boathouse",
        "starfield" | "desert_dusk" | "px_campfire" => "campfire",
        "aurora" => "northern_lights",
        "thunder" => "thunderstorm",
        "px_night_city" | "cyber_neon" => "neon_street",
        "px_arcade" => "game_room",
        "px_space_station" => "space_station",
        "abyssal" => "under_the_sea",
        "sakura_breeze" => "cherry_blossom",
        "lofi_hearth" => "fireside",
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

pub fn live_dimensions_for_effect(_effect_id: u8) -> (u32, u32) {
    (LIVE_W, LIVE_H)
}

/// Exports background settings (`ThemeConfig`) to a portable `.json` file.
pub fn export_theme_json(path: &Path, cfg: &crate::data::types::ThemeConfig) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize background JSON: {}", e))?;
    std::fs::write(path, json).map_err(|e| format!("Failed to write background file: {}", e))
}

/// Imports background settings (`ThemeConfig`) from a `.json` file with strict size cap.
pub fn import_theme_json(path: &Path) -> Result<crate::data::types::ThemeConfig, String> {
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
    let mut cfg: crate::data::types::ThemeConfig =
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
    Palette {
        window: lift(8),
        surface: lift(14),
        group: lift(12),
        well: lift(3),
        btn: lift(24),
        btn_hover: lift(34),
        btn_press: lift(16),
        // Selection stays calm white on a painting; a tint would fight with it.
        accent: STOCK_PALETTE.accent,
        accent_hover: STOCK_PALETTE.accent_hover,
        on_accent: STOCK_PALETTE.on_accent,
    }
}

/// The palette in force: stock while the Themes plugin is off or your own picture is shown.
pub fn active_palette(cfg: &crate::data::types::AppConfig) -> Palette {
    if cfg.plugins.is_enabled(crate::plugins::PLUGIN_THEMES) && cfg.theme.bg_media_path.trim().is_empty() {
        opaque_palette(&cfg.theme.active_id)
    } else {
        STOCK_PALETTE
    }
}

pub fn apply_palette(mac: crate::Mac<'_>, p: &Palette) {
    let c = |v: u32| Color::from_argb_encoded(0xFF00_0000 | v);
    let soft = Color::from_argb_encoded(0x1A00_0000 | p.accent);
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
            assert_eq!(p.accent, STOCK_PALETTE.accent);
            assert!(contrast(p.accent, p.on_accent) >= 4.5, "{}: accent text", preset.id);
            assert!(contrast(p.window, 0xFFFFFF) >= 7.0, "{}: window text", preset.id);
            if preset.effect_id != 0 {
                assert_ne!(p, STOCK_PALETTE, "{}", preset.id);
            }
        }
    }
}

/// Switches Relay's UI surfaces between opaque neutral graphite (`bg_active = false`)
/// and hue-tinted translucent frosted glass (`bg_active = true`). The accent is always white.
pub fn apply_chrome_for_background(
    ui: &crate::MainWindow,
    bg_active: bool,
    preset_id: &str,
) {
    let mac = ui.global::<crate::Mac>();
    let preset = find_preset(preset_id);
    let accent = Color::from_rgb_u8(0xFF, 0xFF, 0xFF);
    let accent_hover = Color::from_rgb_u8(0xF0, 0xF0, 0xF0);
    let accent_soft = Color::from_argb_u8(0x1A, 0xFF, 0xFF, 0xFF);
    let on_accent = Color::from_rgb_u8(0x09, 0x09, 0x0B);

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
        let (chip_a, chip_act_a) = (0xA0, 0xB0);
        // The frosted glass picture already holds the panel color, so panels add nothing on top.
        let clear = Color::from_argb_u8(0, 0, 0, 0);
        mac.set_window(clear);
        mac.set_sidebar(clear);
        mac.set_footer(clear);
        mac.set_group(clear);
        mac.set_well(Color::from_argb_u8(0xA0, 0x00, 0x00, 0x00));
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

/// Color of the frosted glass, `0xAARRGGBB`.
fn glass_tint(effect: u8) -> u32 {
    let preset = find_preset_by_effect(effect);
    let ((r, g, b), a) = match preset.effect_id {
        0 => ((0x0C, 0x0C, 0x10), 0xA4u32),
        _ => (theme_shadow_rgb(preset), 0xA4),
    };
    a << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// Frame time and the UI thread time one frame may cost, for 24, 15 and 10 frames a second.
const FRAME_MS: [u64; 3] = [42, 66, 100];
const BUDGET_MS: [f32; 3] = [8.0, 16.0, 30.0];
const FRAMES_PER_SAMPLE: u32 = 24;

/// Slows moving themes down, and finally stops them, on a PC where a frame costs too much.
/// Decides by measured cost, never by guessing the hardware.
#[derive(Default)]
pub struct FrameGovernor {
    level: usize,
    slow: u8,
    fast: u8,
    frames: u32,
    /// Thread time when the sample started, and the time of the last frame.
    since: Option<(std::time::Duration, std::time::Instant)>,
}

impl FrameGovernor {
    /// Time between frames; `None` once the picture should stay still.
    pub fn interval(&self) -> Option<std::time::Duration> {
        FRAME_MS.get(self.level).map(|ms| std::time::Duration::from_millis(*ms))
    }

    /// Call after each frame. The thread time between frames includes painting it.
    pub fn frame_done(&mut self) {
        let (cpu, now) = (thread_cpu_time(), std::time::Instant::now());
        match self.since {
            // A pause, so the time in between says nothing about frames.
            Some((start, last)) if now.duration_since(last).as_millis() < 500 => {
                self.frames += 1;
                if self.frames >= FRAMES_PER_SAMPLE {
                    self.record(cpu.saturating_sub(start).as_secs_f32() * 1000.0 / self.frames as f32);
                    (self.frames, self.since) = (0, Some((cpu, now)));
                } else {
                    self.since = Some((start, now));
                }
            }
            _ => (self.frames, self.since) = (0, Some((cpu, now))),
        }
    }

    /// Three slow samples in a row step down; ten clearly fast ones step back up. A still picture
    /// stays still until the theme is applied again.
    fn record(&mut self, ms_per_frame: f32) {
        if self.level >= FRAME_MS.len() {
            return;
        }
        let slow = ms_per_frame > BUDGET_MS[self.level];
        let fast = self.level > 0 && ms_per_frame < BUDGET_MS[self.level - 1] * 0.6;
        self.slow = if slow { self.slow + 1 } else { 0 };
        self.fast = if fast { self.fast + 1 } else { 0 };
        if self.slow >= 3 {
            (self.level, self.slow) = (self.level + 1, 0);
        } else if self.fast >= 10 {
            (self.level, self.fast) = (self.level - 1, 0);
        }
    }
}

fn thread_cpu_time() -> std::time::Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: the pseudo handle of this thread and four writable FILETIMEs.
    if unsafe { GetThreadTimes(GetCurrentThread(), &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return std::time::Duration::ZERO;
    }
    let ticks = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    std::time::Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

static SYSTEM_MOTION: AtomicBool = AtomicBool::new(true);

/// Re-reads whether Windows wants things to move: animation effects on and battery saver off.
pub fn refresh_system_motion() {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut animations: i32 = 1;
    // SAFETY: both calls only write the value passed in; a failed call leaves the default.
    let saver = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut animations as *mut i32).cast(), 0);
        let mut power: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut power) != 0 && power.SystemStatusFlag == 1
    };
    SYSTEM_MOTION.store(animations != 0 && !saver, Ordering::Relaxed);
}

pub fn system_motion() -> bool {
    SYSTEM_MOTION.load(Ordering::Relaxed)
}

type Pixels = slint::SharedPixelBuffer<slint::Rgb8Pixel>;

const FADE_FRAMES: u32 = 9;

/// Draws scenes and custom pictures with the plugin. Returns `None` when the plugin is missing.
pub struct LiveBgRenderer {
    handle: Handle<ThemesService>,
    w: u32,
    h: u32,
    /// The installed plugin predates the painted scenes and gets `old_effect_id` instead.
    old_plugin: bool,
    /// See `plugin_has_new_scenes`; asked once, when such a scene is needed.
    new_scenes: std::cell::OnceCell<bool>,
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
        // Effect 0 is no scene: old plugins answer with flat graphite, new ones with white.
        let old_plugin = handle.call(|s, p| unsafe { (s.renderer_step)(p, 0, 0.0, 0).as_bytes().first() == Some(&0x17) })?;
        Some(Self { handle, w, h, old_plugin, new_scenes: Default::default(), frames, effect: 0, fade: None })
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

    /// The number the installed plugin knows this scene by.
    fn plugin_effect(&self, effect: u8) -> u8 {
        if self.old_plugin {
            find_preset_by_effect(effect).old_effect_id
        } else if effect >= FIRST_NEW_EFFECT && !*self.new_scenes.get_or_init(plugin_has_new_scenes) {
            BEFORE_3_1[(effect - FIRST_NEW_EFFECT) as usize % 8]
        } else {
            effect
        }
    }

    /// Advances the scene by `dt_sec` and returns it as an image.
    pub fn step(&mut self, effect: u8, dt_sec: f32, dim_pct: u32) -> Option<slint::Image> {
        let effect = self.plugin_effect(effect);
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
        let on_screen = &self.frames[0];
        if effect != self.effect {
            let can_fade = fade && self.effect != 0 && on_screen[0].width() == size.width && on_screen[0].height() == size.height;
            self.fade = can_fade.then(|| (on_screen.clone(), 0));
            self.effect = effect;
        }
        let tint = glass_tint(effect);
        let effect = self.plugin_effect(effect);
        self.present(size, tint, |s, p, out| unsafe {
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
        let effect = self.plugin_effect(effect);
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
    render_static_scene(effect, THUMB_W, THUMB_H).map(|rgba| (rgba, THUMB_W, THUMB_H))
}

/// `(RGBA pixels, width, height, delay in ms)`
pub type MediaFrame = (Vec<u8>, u32, u32, u32);

/// Decodes the custom background; animations return more than one frame.
pub fn load_media(cfg: &crate::data::types::ThemeConfig, max_w: u32, max_h: u32) -> Result<Vec<MediaFrame>, String> {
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
        let _dev = crate::plugins::host::DevPlugins::all();
        let size = slint::PhysicalSize::new(60, 50);
        let mean = |live: &LiveBgRenderer| live.frames[0][0].as_bytes().iter().map(|b| *b as u32).sum::<u32>() / 9000;
        let (snow, rain) = (find_preset("snow_cabin").effect_id, find_preset("rainy_window").effect_id);
        let mut live = LiveBgRenderer::for_effect(snow).unwrap();
        live.draw(snow, 0.05, 0, size, true).unwrap();
        let bright = mean(&live);
        live.draw(rain, 0.05, 0, size, true).unwrap();
        let first = mean(&live);
        for _ in 0..FADE_FRAMES {
            live.draw(rain, 0.05, 0, size, true).unwrap();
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
        assert_eq!(PRESETS.len(), 17);
        let mut seen = std::collections::HashSet::new();
        for p in PRESETS {
            assert!(seen.insert(p.id), "duplicate preset id: {}", p.id);
            assert_eq!(find_preset(p.id).effect_id, p.effect_id);
            assert_eq!(find_preset_by_effect(p.effect_id).id, p.id);
            assert!([p.swatch_top, p.swatch_mid, p.swatch_bot].iter().all(|c| parse_hex_color(c).is_some()));
        }
        // Every theme of an older version still lands on a painting, never silently on Stock.
        let old = [
            "sunset", "rain", "snow", "thunder", "aurora", "monsoon", "golden_fog", "sakura_breeze", "autumn_wind",
            "blizzard", "starfield", "desert_dusk", "px_night_city", "px_campfire", "px_rainy_window",
            "px_ocean_sunset", "px_space_station", "px_arcade", "cyber_neon", "lofi_hearth", "abyssal",
            "midnight_blue", "emerald_glass", "sunset_amber", "rose_velvet",
        ];
        for id in old {
            assert_ne!(find_preset(id).effect_id, 0, "{id}");
        }
        assert_eq!(find_preset("sunset").id, "boathouse");
        assert_eq!(find_preset("monsoon").id, "rainy_window");
        assert_eq!(find_preset("aurora").id, "northern_lights");
        assert_eq!(find_preset("px_night_city").id, "neon_street");
        assert_eq!(find_preset("px_campfire").id, "campfire");
        assert_eq!(find_preset("graphite").id, "stock");
        assert_eq!(find_preset("nonexistent_theme").id, "stock");
        assert_eq!(crate::data::types::ThemeConfig::default().active_id, "stock");
        assert!(crate::data::types::ThemeConfig::default().moving);
    }

    #[test]
    fn slow_frames_step_down_to_still_without_flipping_back() {
        let mut g = FrameGovernor::default();
        let ms = |g: &FrameGovernor| g.interval().map(|d| d.as_millis());
        let feed = |g: &mut FrameGovernor, cost: f32, n: u32| (0..n).for_each(|_| g.record(cost));
        feed(&mut g, 4.0, 50);
        assert_eq!(ms(&g), Some(42));
        // One hiccup does nothing.
        feed(&mut g, 40.0, 2);
        feed(&mut g, 4.0, 1);
        assert_eq!(ms(&g), Some(42));
        feed(&mut g, 12.0, 3);
        assert_eq!(ms(&g), Some(66));
        // Just under the faster budget is not enough to go back.
        feed(&mut g, 7.0, 50);
        assert_eq!(ms(&g), Some(66));
        feed(&mut g, 3.0, 10);
        assert_eq!(ms(&g), Some(42));
        feed(&mut g, 80.0, 9);
        assert_eq!(ms(&g), None);
        feed(&mut g, 1.0, 50);
        assert_eq!(ms(&g), None);
    }

    #[test]
    fn background_json_round_trip() {
        let dir = std::env::temp_dir().join("relay_theme_test");
        let _ = std::fs::create_dir_all(&dir);
        let ok_path = dir.join("valid_bg.json");
        let bad_path = dir.join("invalid_bg.json");

        let cfg = crate::data::types::ThemeConfig {
            active_id: "px_campfire".to_string(),
            live_effect: 14,
            moving: false,
            bg_dim: 35,
            bg_zoom: 120,
            ..Default::default()
        };
        export_theme_json(&ok_path, &cfg).expect("export valid background");
        let loaded = import_theme_json(&ok_path).expect("import valid background");
        assert_eq!(loaded.active_id, "campfire");
        assert_eq!(loaded.live_effect, find_preset("campfire").effect_id);
        assert!(!loaded.moving);
        assert_eq!(loaded.bg_dim, 35);
        assert_eq!(loaded.bg_zoom, 120);

        std::fs::write(&bad_path, r#"{not valid json"}"#).unwrap();
        assert!(import_theme_json(&bad_path).is_err());

        let _ = std::fs::remove_file(&ok_path);
        let _ = std::fs::remove_file(&bad_path);
    }

    #[test]
    fn every_scene_renders_through_the_plugin() {
        let _dev = crate::plugins::host::DevPlugins::all();
        for preset in &PRESETS[1..] {
            let effect = preset.effect_id;
            let (rgba, w, h) = render_theme_thumb(effect).unwrap();
            assert_eq!((w, h), (THUMB_W, THUMB_H));
            assert_eq!(rgba.len(), (w * h * 4) as usize, "{}", preset.id);
            // A painting, not the flat answer to an unknown effect.
            assert!(rgba.chunks_exact(4).any(|p| p[..3] != rgba[..3]), "{}", preset.id);
            let mut live = LiveBgRenderer::for_effect(effect).unwrap();
            assert!(!live.old_plugin);
            assert!(live.step(effect, 0.042, 10).is_some(), "{}", preset.id);
            for size in [(330, 210), (330, 210), (500, 420)] {
                let size = slint::PhysicalSize::new(size.0, size.1);
                let shown = live.draw(effect, 0.042, 10, size, true).unwrap();
                assert_eq!((shown.sharp.size().width, shown.glass.size().height), (size.width, size.height), "{}", preset.id);
            }
        }
    }

    /// The downloaded plugin can be older than Relay until the user updates it.
    #[test]
    fn a_plugin_from_before_the_paintings_still_draws() {
        let mut dev = crate::plugins::host::DevPlugins::none();
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../plugins/dist/relay_themes-{arch}.dll"));
        let manifest = dev.host.load_and_enable("themes", &dll).unwrap();
        assert_eq!(plugin_has_new_scenes(), !crate::updater::is_newer("3.1.0", &manifest.version));
        for id in ["fireside", "cherry_blossom", "game_room"] {
            let effect = find_preset(id).effect_id;
            let mut live = LiveBgRenderer::for_effect(effect).unwrap();
            assert_eq!(live.old_plugin, manifest.version.starts_with("2."));
            let (rgba, ..) = render_theme_thumb(effect).unwrap();
            assert!(rgba.chunks_exact(4).any(|p| p[..3] != rgba[..3]), "{id}");
            assert!(live.draw(effect, 0.042, 10, slint::PhysicalSize::new(330, 210), true).is_some(), "{id}");
        }
    }

    #[test]
    fn media_loads_through_the_plugin_or_explains_why_not() {
        let _dev = crate::plugins::host::DevPlugins::all();
        let mut cfg = crate::data::types::ThemeConfig {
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
