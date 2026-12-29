//! Settings and macro types, as they are saved.

use serde::{Deserialize, Serialize};

pub const STATE_IDLE: u8 = 0;
pub const STATE_COUNTDOWN: u8 = 1;
pub const STATE_CLICKING: u8 = 2;
pub const STATE_BURST: u8 = 3;
pub const STATE_RECORDING: u8 = 4;
pub const STATE_PLAYING: u8 = 5;
pub const STATE_WATCHING: u8 = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiSpot {
    pub x: i32,
    pub y: i32,
    pub order: u32,
    /// 0 = Mouse click, 1 = Keyboard key
    pub input_kind: u8,
    pub button: u8,
    pub vk_code: u32,
    pub modifiers: u32,
    /// Delay in ms before moving to the next spot (0 = use Mouse CPS)
    pub delay_ms: u32,
}

impl Default for MultiSpot {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            order: 1,
            input_kind: 0,
            button: 0,
            vk_code: 0x41,
            modifiers: 0,
            delay_ms: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ClickerConfig {
    /// 0 = Click, 1 = Auto-Scroll
    pub mode: u8,
    pub cps: f64,
    pub speed_cap_cps: f64,
    pub button: u8,      // 0=Left, 1=Right, 2=Middle, 3=X1, 4=X2
    pub action: u8,      // 0=Single, 1=Double, 2=Triple, 3=Hold
    pub scroll_dir: u8,  // 0=Up, 1=Down
    pub scroll_amount: u32,
    pub scroll_trigger_mode: u8, // 0=Interval (Toggle), 1=Hold key
    pub repeat_mode: u8, // 0=Infinite, 1=Times, 2=Timed
    pub repeat_count: u32,
    pub repeat_seconds: u32,
    pub target_mode: u8, // 0=Current, 1=Fixed, 2=Multi
    pub fixed_x: i32,
    pub fixed_y: i32,
    pub multi_points: Vec<(i32, i32)>,
    pub multi_spots: Vec<MultiSpot>,
    pub humanize: bool,
    pub trigger_mode: u8, // 0=Toggle, 1=Hold, 2=Burst
    pub burst_count: u32,
    pub start_delay_sec: u32,
    pub slot_name: String,
    pub hotkey: Option<HotkeyBind>,
}

impl Default for ClickerConfig {
    fn default() -> Self {
        Self {
            mode: 0,
            cps: 10.0,
            speed_cap_cps: 0.0,
            button: 0,
            action: 0,
            scroll_dir: 1,
            scroll_amount: 3,
            scroll_trigger_mode: 0,
            repeat_mode: 0,
            repeat_count: 100,
            repeat_seconds: 10,
            target_mode: 0,
            fixed_x: 500,
            fixed_y: 500,
            multi_points: Vec::new(),
            multi_spots: Vec::new(),
            humanize: false,
            trigger_mode: 0,
            burst_count: 10,
            start_delay_sec: 0,
            slot_name: String::new(),
            hotkey: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseSlot {
    pub name: String,
    pub config: ClickerConfig,
    pub hotkey: HotkeyBind,
}

impl Default for MouseSlot {
    fn default() -> Self {
        Self {
            name: "Untitled".to_string(),
            config: ClickerConfig::default(),
            hotkey: HotkeyBind { vk: 0x75, modifiers: 0 },
        }
    }
}

/// Lowest settable click rate: one click a day.
pub const MIN_CPS: f64 = 1.0 / 86_400.0;
/// Milliseconds in the units of the interval field: ms, seconds, minutes.
pub const INTERVAL_UNITS_MS: [f64; 3] = [1.0, 1_000.0, 60_000.0];
/// Starting rate for legacy or invalid stored speeds (safe default instead of 2000 CPS).
pub const FALLBACK_CPS: f64 = 10.0;

/// Normalizes a stored click rate. A positive finite value is kept as-is: there
/// is no upper cap.
fn normalize_cps(cps: f64) -> f64 {
    if cps.is_finite() && cps > 0.0 {
        cps.max(MIN_CPS)
    } else {
        FALLBACK_CPS
    }
}

impl ClickerConfig {
    /// Returns the effective CPS with no upper cap. An optional positive Speed
    /// cap limits any set rate.
    pub fn effective_cps(&self) -> f64 {
        let base = normalize_cps(self.cps);
        let cap = if self.speed_cap_cps.is_finite() && self.speed_cap_cps > 0.0 {
            self.speed_cap_cps.max(MIN_CPS)
        } else {
            f64::INFINITY
        };
        base.min(cap).max(MIN_CPS)
    }

    /// Migrates legacy `multi_points` into ordered `multi_spots` when needed.
    pub fn ensure_multi_spots(&mut self) {
        if self.multi_spots.is_empty() && !self.multi_points.is_empty() {
            self.multi_spots = self
                .multi_points
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| MultiSpot {
                    x,
                    y,
                    order: (i + 1) as u32,
                    input_kind: 0,
                    button: self.button,
                    vk_code: 0x41,
                    modifiers: 0,
                    delay_ms: 0,
                })
                .collect();
        }
        self.sync_multi_points_from_spots();
    }

    pub fn sync_multi_points_from_spots(&mut self) {
        self.multi_spots.sort_by_key(|s| s.order);
        for (i, s) in self.multi_spots.iter_mut().enumerate() {
            s.order = (i + 1) as u32;
        }
        self.multi_points = self.multi_spots.iter().map(|s| (s.x, s.y)).collect();
    }
}

pub fn format_cps_value(cps: f64) -> String {
    let cps = normalize_cps(cps);
    if cps < 0.001 {
        "<0.001".to_string()
    } else if cps < 0.1 {
        trim_decimals(format!("{cps:.3}"))
    } else if cps >= 100.0 && (cps - cps.round()).abs() < 0.05 {
        format!("{:.0}", cps)
    } else {
        format!("{:.1}", cps)
    }
}

fn trim_decimals(s: String) -> String {
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The time between clicks in the unit that reads best, as `(text, index in INTERVAL_UNITS_MS)`.
pub fn format_interval(cps: f64) -> (String, usize) {
    let ms = 1000.0 / normalize_cps(cps);
    if ms < 999.5 {
        return (format_interval_ms(cps), 0);
    }
    let min = ms / INTERVAL_UNITS_MS[2];
    let exact_minutes = min > 0.999 && (min * 100.0 - (min * 100.0).round()).abs() < 1e-4;
    let unit = if exact_minutes { 2 } else { 1 };
    (trim_decimals(format!("{:.2}", ms / INTERVAL_UNITS_MS[unit])), unit)
}

pub fn format_interval_ms(cps: f64) -> String {
    let cps = normalize_cps(cps);
    let ms = 1000.0 / cps;
    if ms >= 10.0 {
        format!("{:.0}", ms)
    } else if ms >= 1.0 {
        format!("{:.1}", ms)
    } else if ms >= 0.01 {
        format!("{:.2}", ms)
    } else if ms >= 0.001 {
        format!("{:.3}", ms)
    } else if ms >= 0.0001 {
        format!("{:.4}", ms)
    } else {
        "<0.0001".to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroStep {
    pub step_type: u8, // 0=Delay, 1=MouseClick, 2=KeyPress, 3=TextType, 4=MouseScroll, 5=WaitForScreen
    pub enabled: bool,
    pub delay_ms: u32,
    /// Optional upper bound for Wait steps (`step_type == 0`); 0 or <= delay_ms means fixed wait.
    pub max_delay_ms: u32,
    pub button: u8,
    pub x: i32,
    pub y: i32,
    /// For clicks: the button is held from `(x, y)` to here, then released.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drag_to: Option<(i32, i32)>,
    pub scroll_delta: i32,
    pub vk_code: u32,
    pub modifiers: u32, // bit 0=Ctrl, 1=Shift, 2=Alt
    pub text: String,
    pub hold_ms: u32,        // 0 = use default_key_hold_ms
    pub delay_after_ms: i32, // -1 = use default_step_delay_ms
    pub repeat_count: u32,   // 1..1000
    /// Optional label for click steps, e.g. "Submit"; shown instead of coordinates.
    pub name: String,
    /// For WaitForScreen (`step_type == 5`): 0 = Image template, 1 = OCR text
    pub wait_screen_mode: u8,
    pub wait_screen_text: String,
    pub wait_screen_timeout_ms: u32,
}

impl Default for MacroStep {
    fn default() -> Self {
        Self {
            step_type: 2,
            enabled: true,
            delay_ms: 100,
            max_delay_ms: 0,
            button: 0,
            x: 0,
            y: 0,
            drag_to: None,
            scroll_delta: 0,
            vk_code: 0x41, // 'A'
            modifiers: 0,
            text: String::new(),
            hold_ms: 0,
            delay_after_ms: -1,
            repeat_count: 1,
            name: String::new(),
            wait_screen_mode: 0,
            wait_screen_text: String::new(),
            wait_screen_timeout_ms: 10_000,
        }
    }
}

/// Older builds could save `NaN` speeds, which serde_json writes as `null`.
/// Treat null or any non-finite value as 1.0 so those macros load again.
fn deserialize_speed_multiplier<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<f64>::deserialize(deserializer)?;
    Ok(match value {
        Some(v) if v.is_finite() => v,
        _ => 1.0,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroPlayback {
    pub repeat_mode: u8, // 0=Until stopped, 1=Loop times, 2=Timed (s)
    pub loop_count: u32,
    pub duration_sec: u32,
    #[serde(deserialize_with = "deserialize_speed_multiplier")]
    pub speed_multiplier: f64,
    pub default_step_delay_ms: u32,
    pub default_key_hold_ms: u32,
    pub loop_delay_ms: u32,
    pub min_safety_delay_ms: u32,
    pub humanize: bool,
}

impl Default for MacroPlayback {
    fn default() -> Self {
        Self {
            repeat_mode: 1, // new macros run once; looping forever is an explicit choice
            loop_count: 1,
            duration_sec: 30,
            speed_multiplier: 1.0,
            default_step_delay_ms: 50,
            default_key_hold_ms: 25,
            loop_delay_ms: 100,
            min_safety_delay_ms: 5,
            humanize: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroHotkeys {
    pub record: HotkeyBind,
    pub play: HotkeyBind,
}

impl Default for MacroHotkeys {
    fn default() -> Self {
        Self {
            record: HotkeyBind {
                vk: 0x76,
                modifiers: 0,
            }, // F7
            play: HotkeyBind {
                vk: 0x77,
                modifiers: 0,
            }, // F8
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroDoc {
    pub name: String,
    pub steps: Vec<MacroStep>,
    pub playback: MacroPlayback,
    pub hotkeys: Option<MacroHotkeys>,
    pub hud: Option<HudConfig>,
}

impl Default for MacroDoc {
    fn default() -> Self {
        Self {
            name: "Untitled".to_string(),
            steps: Vec::new(),
            playback: MacroPlayback::default(),
            hotkeys: None,
            hud: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBind {
    pub vk: u32,
    pub modifiers: u32, // 1=Ctrl, 2=Shift, 4=Alt
}

impl Default for HotkeyBind {
    fn default() -> Self {
        Self {
            vk: 0x75,
            modifiers: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    pub clicker_toggle: HotkeyBind,
    pub macro_record: HotkeyBind,
    pub macro_play: HotkeyBind,
    pub emergency_stop: HotkeyBind,
    pub color_toggle: HotkeyBind,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            clicker_toggle: HotkeyBind {
                vk: 0x75,
                modifiers: 0,
            }, // F6
            macro_record: HotkeyBind {
                vk: 0x76,
                modifiers: 0,
            }, // F7
            macro_play: HotkeyBind {
                vk: 0x77,
                modifiers: 0,
            }, // F8
            emergency_stop: HotkeyBind {
                vk: 0x1B,
                modifiers: 2,
            }, // Shift+Esc
            color_toggle: HotkeyBind {
                vk: 0x78,
                modifiers: 0,
            }, // F9
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorConfig {
    /// 0 = Find image pattern, 1 = Watch spot
    pub mode: u8,
    /// 0 = Object/Image match, 1 = Windows OCR text match
    pub trigger_kind: u8,
    pub ocr_text: String,
    pub ocr_case_sensitive: bool,
    /// Find image mode: 0 = Full screen, 1 = Area
    pub search_scope: u8,
    pub target_r: u8,
    pub target_g: u8,
    pub target_b: u8,
    /// 0 = Exact (10), 1 = Close (26), 2 = Loose (48)
    pub tolerance_preset: u8,
    /// Legacy field kept for JSON compatibility; disappear trigger is disabled in v3.
    pub watch_when: u8,
    pub spot_x: i32,
    pub spot_y: i32,
    pub area_x: i32,
    pub area_y: i32,
    pub area_w: i32,
    pub area_h: i32,
    /// 0 = Click, 1 = Run macro, 2 = Run Mouse
    pub action: u8,
    /// 0 = Current loaded slot, 1 = Saved slot, 2 = External file (legacy)
    pub macro_target_kind: u8,
    pub macro_target_name: String,
    /// Target name when action == 2 (Run Mouse saved slot); empty = current loaded Mouse slot
    pub mouse_target_kind: u8,
    pub mouse_target_name: String,
    pub button: u8,
    pub poll_ms: u32,
    pub cooldown_ms: u32,
    pub stop_after_match: bool,
    pub color_picked: bool,
    pub area_picked: bool,
}

impl Default for ColorConfig {
    fn default() -> Self {
        Self {
            mode: 0,
            trigger_kind: 0,
            ocr_text: String::new(),
            ocr_case_sensitive: false,
            search_scope: 0,
            target_r: 52,
            target_g: 211,
            target_b: 153,
            tolerance_preset: 1,
            watch_when: 0,
            spot_x: 0,
            spot_y: 0,
            area_x: 0,
            area_y: 0,
            area_w: 400,
            area_h: 300,
            action: 0,
            macro_target_kind: 0,
            macro_target_name: String::new(),
            mouse_target_kind: 0,
            mouse_target_name: String::new(),
            button: 0,
            poll_ms: 50,
            cooldown_ms: 300,
            stop_after_match: false,
            color_picked: false,
            area_picked: false,
        }
    }
}

impl ColorConfig {
    pub fn template_tolerance_value(&self) -> u8 {
        match self.tolerance_preset {
            0 => 10,
            2 => 48,
            _ => 26,
        }
    }
}

fn default_language() -> String {
    "en".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetyConfig {
    #[serde(default = "default_language")]
    pub language: String,
    pub minimize_to_tray: bool,
    pub corner_flick_failsafe: bool,
    pub hud_enabled: bool,
    pub update_notifications: bool,
    pub show_whats_new_after_update: bool,
    pub last_seen_version: String,
    pub windows_app_registered: bool,
    /// UI animations and feedback effects.
    pub effects: bool,
    /// UI sounds (start, stop, picks, saves); never per click.
    pub sounds: bool,
    /// False on fresh installs so the colorful welcome screen runs once.
    pub welcome_completed: bool,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            language: default_language(),
            minimize_to_tray: false,
            corner_flick_failsafe: true,
            hud_enabled: false,
            update_notifications: true,
            show_whats_new_after_update: true,
            last_seen_version: String::new(),
            windows_app_registered: true,
            effects: true,
            sounds: true,
            welcome_completed: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub show_status: bool,
    pub show_clicks: bool,
    pub show_cps: bool,
    pub show_clicker_btn: bool,
    pub show_play_btn: bool,
    pub show_rec_btn: bool,
    pub show_open_btn: bool,
    pub pos_x: i32,
    pub pos_y: i32,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            show_status: true,
            show_clicks: true,
            show_cps: true,
            show_clicker_btn: true,
            show_play_btn: false,
            show_rec_btn: true,
            show_open_btn: true,
            pos_x: -1,
            pos_y: -1,
        }
    }
}

impl HudConfig {
    pub fn enabled_count(&self) -> usize {
        [
            self.show_status,
            self.show_clicks,
            self.show_cps,
            self.show_clicker_btn,
            self.show_play_btn,
            self.show_rec_btn,
            self.show_open_btn,
        ]
        .into_iter()
        .filter(|&b| b)
        .count()
    }

    /// Logical width (px) of the floating bar for the currently enabled widgets.
    pub fn bar_width(&self) -> f32 {
        // Base: left 10px + right 6px padding + 8px drag grip + 28px close '×' + 2 gaps
        let mut w: f32 = 68.0;
        let mut items: usize = 0;
        if self.show_status {
            w += 8.0;
            items += 1;
        }
        if self.show_clicks && self.show_cps {
            w += 184.0;
            items += 1;
        } else if self.show_clicks {
            w += 94.0;
            items += 1;
        } else if self.show_cps {
            w += 80.0;
            items += 1;
        }
        if self.show_clicker_btn {
            w += 86.0; // "Click [F6]"
            items += 1;
        }
        if self.show_play_btn {
            w += 80.0; // "Play [F8]"
            items += 1;
        }
        if self.show_rec_btn {
            w += 86.0; // "● Rec [F7]"
            items += 1;
        }
        if self.show_open_btn {
            w += 54.0;
            items += 1;
        }
        if items > 1 {
            w += ((items - 1) as f32) * 8.0;
        }
        w.max(128.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginConfig {
    pub enabled_ids: Vec<String>,
}

impl PluginConfig {
    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled_ids.iter().any(|x| x == id)
    }

    pub fn set_enabled(&mut self, id: &str, on: bool) {
        if on {
            if !self.is_enabled(id) {
                self.enabled_ids.push(id.to_string());
            }
        } else {
            self.enabled_ids.retain(|x| x != id);
        }
    }

    pub fn enabled_count(&self) -> usize {
        self.enabled_ids.len()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeColors {
    pub window: String,
    pub sidebar: String,
    pub group: String,
    pub well: String,
    pub accent: String,
    pub text: String,
    pub text_sec: String,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            window: "#171717".to_string(),
            sidebar: "#111111".to_string(),
            group: "#1E1E1E".to_string(),
            well: "#131313".to_string(),
            accent: "#FFFFFF".to_string(),
            text: "#FFFFFF".to_string(),
            text_sec: "#D4D4D4".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub active_id: String,
    pub custom_colors: ThemeColors,
    /// Effect number of `active_id`, 0 = none.
    pub live_effect: u8,
    pub bg_media_path: String,
    /// 0 = Auto-fit to app resolution, 1 = Keep stock
    pub bg_fit_mode: u8,
    /// 50..=300 (%)
    pub bg_zoom: u32,
    /// -100..=100 (%)
    pub bg_pan_x: i32,
    /// -100..=100 (%)
    pub bg_pan_y: i32,
    /// 0..=80 (%) background dim overlay for readability
    pub bg_dim: u32,
    /// "Moving themes": off shows the still picture.
    pub moving: bool,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            active_id: "stock".to_string(),
            custom_colors: ThemeColors::default(),
            live_effect: 0,
            bg_media_path: String::new(),
            bg_fit_mode: 0,
            bg_zoom: 100,
            bg_pan_x: 0,
            bg_pan_y: 0,
            bg_dim: 10,
            moving: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleItem {
    pub id: u64,
    pub label: String,
    pub enabled: bool,
    /// 0 = Countdown, 1 = Clock time (HH:MM)
    pub kind: u8,
    pub countdown_sec: u32,
    pub clock_hour: u8,
    pub clock_min: u8,
    pub repeat: bool,
    pub repeat_interval_sec: u32,
    /// 0 = Start Mouse, 1 = Stop All, 2 = Start Macro, 3 = Start Screen Trigger
    pub action: u8,
    pub slot_name: String,
}

impl Default for ScheduleItem {
    fn default() -> Self {
        Self {
            id: 1,
            label: "Schedule".to_string(),
            enabled: false,
            kind: 0,
            countdown_sec: 60,
            clock_hour: 9,
            clock_min: 0,
            repeat: false,
            repeat_interval_sec: 300,
            action: 0,
            slot_name: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SchedulerConfig {
    pub items: Vec<ScheduleItem>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub clicker: ClickerConfig,
    pub hotkeys: HotkeysConfig,
    pub safety: SafetyConfig,
    pub hud: HudConfig,
    pub color: ColorConfig,
    pub plugins: PluginConfig,
    pub theme: ThemeConfig,
    pub scheduler: SchedulerConfig,
}


#[derive(Clone, Copy, Debug, Default)]
pub struct LiveStats {
    pub state: u8,
    pub click_count: u64,
    pub actual_cps: f64,
    pub current_macro_step: i32,
    /// Step count of a scheduled macro that plays without being open in the editor, else 0.
    pub unopened_macro_steps: usize,
    pub countdown_sec: u32,
    pub countdown_is_macro: bool,
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 => "Shift".into(),
        0x11 => "Ctrl".into(),
        0x12 => "Alt".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Ins".into(),
        0x2E => "Del".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x5B => "LWin".into(),
        0x5C => "RWin".into(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0xA6 => "Browser Back".into(),
        0xA7 => "Browser Forward".into(),
        0xA8 => "Browser Refresh".into(),
        0xA9 => "Browser Stop".into(),
        0xAA => "Browser Search".into(),
        0xAB => "Browser Favorites".into(),
        0xAC => "Browser Home".into(),
        0xAD => "Volume Mute".into(),
        0xAE => "Volume Down".into(),
        0xAF => "Volume Up".into(),
        0xB0 => "Media Next".into(),
        0xB1 => "Media Prev".into(),
        0xB2 => "Media Stop".into(),
        0xB3 => "Play/Pause".into(),
        0xB4 => "Launch Mail".into(),
        0xB5 => "Launch Media".into(),
        0xB6 => "Launch App 1".into(),
        0xB7 => "Launch App 2".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("Key {}", vk),
    }
}

/// "Ctrl+Shift+" for the held keys of a step, or nothing.
pub fn modifier_prefix(mods: u32) -> String {
    [(1, "Ctrl+"), (2, "Shift+"), (4, "Alt+")]
        .iter()
        .filter(|(bit, _)| mods & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

pub fn format_hotkey(vk: u32, mods: u32) -> String {
    modifier_prefix(mods) + &vk_to_name(vk)
}

pub fn compute_macro_cycle_ms(doc: &MacroDoc) -> (u32, Vec<(u8, f32)>) {
    let pb = &doc.playback;
    let speed = if pb.speed_multiplier.is_finite() {
        pb.speed_multiplier.clamp(0.1, 10.0)
    } else {
        1.0
    };
    let mut total_ms: f64 = 0.0;
    let mut segs: Vec<(u8, f32)> = Vec::new(); // 0=hold, 1=gap, 2=loop

    let enabled_indices: Vec<usize> = doc
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.enabled)
        .map(|(i, _)| i)
        .collect();

    for (pos, &idx) in enabled_indices.iter().enumerate() {
        let s = &doc.steps[idx];
        let reps = s.repeat_count.clamp(1, 1000);
        if s.step_type == 0 {
            let base = if s.max_delay_ms > s.delay_ms {
                (s.delay_ms as f64 + s.max_delay_ms as f64) * 0.5
            } else {
                s.delay_ms as f64
            };
            let d = (base / speed).max(1.0);
            total_ms += d;
            if segs.len() < 80 {
                segs.push((1, d as f32));
            }
            continue;
        }
        let hold = if s.hold_ms > 0 {
            s.hold_ms
        } else {
            pb.default_key_hold_ms
        };
        let next_is_delay = enabled_indices
            .get(pos + 1)
            .map(|&ni| doc.steps[ni].step_type == 0)
            .unwrap_or(false);
        let gap = if s.delay_after_ms >= 0 {
            s.delay_after_ms as u32
        } else if next_is_delay {
            0
        } else {
            pb.default_step_delay_ms
        };
        let hold_s = (hold as f64 / speed).max(1.0);
        let gap_s = gap as f64 / speed;
        for r in 0..reps {
            total_ms += hold_s;
            if segs.len() < 80 {
                segs.push((0, hold_s as f32));
            }
            if gap_s > 0.0 && (r + 1 < reps || !next_is_delay) {
                total_ms += gap_s;
                if segs.len() < 80 {
                    segs.push((1, gap_s as f32));
                }
            }
        }
    }

    if !enabled_indices.is_empty() {
        let loop_gap = (pb.loop_delay_ms as f64 / speed).max(pb.min_safety_delay_ms as f64);
        if loop_gap > 0.0 {
            total_ms += loop_gap;
            segs.push((2, loop_gap as f32));
        }
    }
    (total_ms.round() as u32, segs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_or_missing_speed_multiplier_defaults_to_one() {
        let doc: MacroDoc =
            serde_json::from_str(r#"{"playback":{"speed_multiplier":null}}"#).unwrap();
        assert_eq!(doc.playback.speed_multiplier, 1.0);
        let doc: MacroDoc = serde_json::from_str(r#"{"playback":{}}"#).unwrap();
        assert_eq!(doc.playback.speed_multiplier, 1.0);
        let doc: MacroDoc =
            serde_json::from_str(r#"{"playback":{"speed_multiplier":2.5}}"#).unwrap();
        assert_eq!(doc.playback.speed_multiplier, 2.5);
        let mut d = MacroDoc::default();
        d.playback.speed_multiplier = f64::NAN;
        let mut step = MacroStep::default();
        step.hold_ms = 100;
        d.steps.push(step);
        let (cycle, _) = compute_macro_cycle_ms(&d);
        assert!(cycle > 0, "NaN speed must not zero out macro timing");
    }

    #[test]
    fn compute_macro_cycle_caps_wait_segments() {
        let mut doc = MacroDoc::default();
        for _ in 0..500 {
            doc.steps.push(MacroStep {
                step_type: 0,
                enabled: true,
                delay_ms: 10,
                ..Default::default()
            });
        }
        let (cycle, segs) = compute_macro_cycle_ms(&doc);
        assert!(cycle >= 5000);
        assert!(segs.len() <= 81, "expected <= 81 segs, got {}", segs.len());
    }

    #[test]
    fn old_theme_config_with_live_enabled_still_loads() {
        // Configs written before 3.0.1 carry the removed Static/Live switch.
        let c: ThemeConfig = serde_json::from_str(r#"{"active_id":"aurora","live_enabled":false}"#).unwrap();
        assert_eq!(c.active_id, "aurora");
    }
}
