//! Zero-dependency built-in i18n catalog for 29 major languages.
//! Every string lives in `langs/<code>.json`, packed at compile time by
//! `build.rs` into a flat UTF-8 byte table with English fallback.

pub mod flags;

use crate::hud::HudText;
use crate::{MainWindow, Tr};
use slint::ComponentHandle;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/i18n_generated.rs"));

pub struct LanguageMeta {
    pub code: &'static str,
    pub english_name: &'static str,
    pub native_name: &'static str,
    pub flag_emoji: &'static str,
    pub search_aliases: &'static str,
}

pub const LANGUAGES: &[LanguageMeta] = &[
    LanguageMeta {
        code: "en",
        english_name: "English",
        native_name: "English",
        flag_emoji: "\u{1F1FA}\u{1F1F8}",
        search_aliases: "en us uk united states america britain eng",
    },
    LanguageMeta {
        code: "zh-CN",
        english_name: "Chinese (Simplified)",
        native_name: "简体中文",
        flag_emoji: "\u{1F1E8}\u{1F1F3}",
        search_aliases: "zh cn chinese simplified mandarin china 简体 中文 汉语",
    },
    LanguageMeta {
        code: "zh-TW",
        english_name: "Chinese (Traditional)",
        native_name: "繁體中文",
        flag_emoji: "\u{1F1F9}\u{1F1FC}",
        search_aliases: "zh tw hk chinese traditional taiwan hong kong 繁體 繁体 中文",
    },
    LanguageMeta {
        code: "ru",
        english_name: "Russian",
        native_name: "Русский",
        flag_emoji: "\u{1F1F7}\u{1F1FA}",
        search_aliases: "ru russian russia русский россия",
    },
    LanguageMeta {
        code: "de",
        english_name: "German",
        native_name: "Deutsch",
        flag_emoji: "\u{1F1E9}\u{1F1EA}",
        search_aliases: "de german germany deutsch deutschland austria",
    },
    LanguageMeta {
        code: "pl",
        english_name: "Polish",
        native_name: "Polski",
        flag_emoji: "\u{1F1F5}\u{1F1F1}",
        search_aliases: "pl polish poland polski polska",
    },
    LanguageMeta {
        code: "es",
        english_name: "Spanish",
        native_name: "Español",
        flag_emoji: "\u{1F1EA}\u{1F1F8}",
        search_aliases: "es spanish spain espanol español mexico latam",
    },
    LanguageMeta {
        code: "fr",
        english_name: "French",
        native_name: "Français",
        flag_emoji: "\u{1F1EB}\u{1F1F7}",
        search_aliases: "fr french france francais français",
    },
    LanguageMeta {
        code: "it",
        english_name: "Italian",
        native_name: "Italiano",
        flag_emoji: "\u{1F1EE}\u{1F1F9}",
        search_aliases: "it italian italy italiano italia",
    },
    LanguageMeta {
        code: "pt",
        english_name: "Portuguese",
        native_name: "Português",
        flag_emoji: "\u{1F1E7}\u{1F1F7}",
        search_aliases: "pt br portuguese brazil portugal portugues português brasil",
    },
    LanguageMeta {
        code: "ja",
        english_name: "Japanese",
        native_name: "日本語",
        flag_emoji: "\u{1F1EF}\u{1F1F5}",
        search_aliases: "ja jp japanese japan nihongo 日本語",
    },
    LanguageMeta {
        code: "ko",
        english_name: "Korean",
        native_name: "한국어",
        flag_emoji: "\u{1F1F0}\u{1F1F7}",
        search_aliases: "ko kr korean korea hangul 한국어",
    },
    LanguageMeta {
        code: "nl",
        english_name: "Dutch",
        native_name: "Nederlands",
        flag_emoji: "\u{1F1F3}\u{1F1F1}",
        search_aliases: "nl dutch netherlands holland nederlands",
    },
    LanguageMeta {
        code: "uk",
        english_name: "Ukrainian",
        native_name: "Українська",
        flag_emoji: "\u{1F1FA}\u{1F1E6}",
        search_aliases: "uk ua ukrainian ukraine українська",
    },
    LanguageMeta {
        code: "cs",
        english_name: "Czech",
        native_name: "Čeština",
        flag_emoji: "\u{1F1E8}\u{1F1FF}",
        search_aliases: "cs cz czech czechia cestina čeština",
    },
    LanguageMeta {
        code: "bg",
        english_name: "Bulgarian",
        native_name: "Български",
        flag_emoji: "\u{1F1E7}\u{1F1EC}",
        search_aliases: "bg bulgarian bulgaria български",
    },
    LanguageMeta {
        code: "hu",
        english_name: "Hungarian",
        native_name: "Magyar",
        flag_emoji: "\u{1F1ED}\u{1F1FA}",
        search_aliases: "hu hungarian hungary magyar",
    },
    LanguageMeta {
        code: "el",
        english_name: "Greek",
        native_name: "Ελληνικά",
        flag_emoji: "\u{1F1EC}\u{1F1F7}",
        search_aliases: "el gr greek greece ελληνικά",
    },
    LanguageMeta {
        code: "ro",
        english_name: "Romanian",
        native_name: "Română",
        flag_emoji: "\u{1F1F7}\u{1F1F4}",
        search_aliases: "ro romanian romania romana română",
    },
    LanguageMeta {
        code: "sv",
        english_name: "Swedish",
        native_name: "Svenska",
        flag_emoji: "\u{1F1F8}\u{1F1EA}",
        search_aliases: "sv se swedish sweden svenska",
    },
    LanguageMeta {
        code: "da",
        english_name: "Danish",
        native_name: "Dansk",
        flag_emoji: "\u{1F1E9}\u{1F1F0}",
        search_aliases: "da dk danish denmark dansk",
    },
    LanguageMeta {
        code: "no",
        english_name: "Norwegian",
        native_name: "Norsk",
        flag_emoji: "\u{1F1F3}\u{1F1F4}",
        search_aliases: "no nb norwegian norway norsk",
    },
    LanguageMeta {
        code: "fi",
        english_name: "Finnish",
        native_name: "Suomi",
        flag_emoji: "\u{1F1EB}\u{1F1EE}",
        search_aliases: "fi finnish finland suomi",
    },
    LanguageMeta {
        code: "tr",
        english_name: "Turkish",
        native_name: "Türkçe",
        flag_emoji: "\u{1F1F9}\u{1F1F7}",
        search_aliases: "tr turkish turkey turkce türkçe",
    },
    LanguageMeta {
        code: "ar",
        english_name: "Arabic",
        native_name: "العربية",
        flag_emoji: "\u{1F1F8}\u{1F1E6}",
        search_aliases: "ar sa arabic saudi arabia العربية",
    },
    LanguageMeta {
        code: "hi",
        english_name: "Hindi",
        native_name: "हिन्दी",
        flag_emoji: "\u{1F1EE}\u{1F1F3}",
        search_aliases: "hi in hindi india हिन्दी",
    },
    LanguageMeta {
        code: "vi",
        english_name: "Vietnamese",
        native_name: "Tiếng Việt",
        flag_emoji: "\u{1F1FB}\u{1F1F3}",
        search_aliases: "vi vn vietnamese vietnam tieng viet tiếng việt",
    },
    LanguageMeta {
        code: "th",
        english_name: "Thai",
        native_name: "ไทย",
        flag_emoji: "\u{1F1F9}\u{1F1ED}",
        search_aliases: "th thai thailand ไทย",
    },
    LanguageMeta {
        code: "id",
        english_name: "Indonesian",
        native_name: "Bahasa Indonesia",
        flag_emoji: "\u{1F1EE}\u{1F1E9}",
        search_aliases: "id indonesian indonesia bahasa",
    },
];

struct LangSearchEntry {
    en: String,
    nat: String,
    code: String,
    aliases: String,
}

static ACTIVE_IDX: AtomicUsize = AtomicUsize::new(0);
static SEARCH_INDEX: OnceLock<Vec<LangSearchEntry>> = OnceLock::new();

fn search_index() -> &'static [LangSearchEntry] {
    SEARCH_INDEX.get_or_init(|| {
        LANGUAGES
            .iter()
            .map(|l| LangSearchEntry {
                en: l.english_name.to_lowercase(),
                nat: l.native_name.to_lowercase(),
                code: l.code.to_lowercase(),
                aliases: l.search_aliases.to_lowercase(),
            })
            .collect()
    })
}

use flate2::read::DeflateDecoder;
use std::io::Read as _;

struct DecodedLang {
    data: Box<str>,
    offsets: Box<[u32]>,
}

static DECODED_LANGS: [OnceLock<DecodedLang>; 29] = [const { OnceLock::new() }; 29];

fn decoded_lang(lang_idx: usize) -> &'static DecodedLang {
    DECODED_LANGS[lang_idx].get_or_init(|| {
        let (start, end) = I18N_LANG_RANGES[lang_idx];
        let mut decoder = DeflateDecoder::new(&I18N_COMPRESSED[start as usize..end as usize]);
        let mut raw = Vec::new();
        decoder.read_to_end(&mut raw).expect("failed to decompress i18n block");
        let n = I18N_KEYS.len();
        let header_len = n * 2;
        let mut offsets = Vec::with_capacity(n + 1);
        let mut cur = 0u32;
        offsets.push(0);
        for i in 0..n {
            let len = u16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]) as u32;
            cur += len;
            offsets.push(cur);
        }
        let text = String::from_utf8(raw[header_len..].to_vec())
            .expect("i18n block contains invalid utf-8");
        DecodedLang {
            data: text.into_boxed_str(),
            offsets: offsets.into_boxed_slice(),
        }
    })
}

#[inline]
fn value_at(lang_idx: usize, key_idx: usize) -> &'static str {
    let lang = decoded_lang(lang_idx);
    let start = lang.offsets[key_idx] as usize;
    let end = lang.offsets[key_idx + 1] as usize;
    &lang.data[start..end]
}

pub fn set_language(code: &str) -> &'static LanguageMeta {
    let idx = LANGUAGES
        .iter()
        .position(|l| l.code.eq_ignore_ascii_case(code.trim()))
        .unwrap_or(0);
    ACTIVE_IDX.store(idx, Ordering::Relaxed);
    &LANGUAGES[idx]
}

/// Maps a BCP-47 locale tag (e.g. "nl-NL", "zh-TW", "pt-BR", "nb-NO") to a supported Relay language code.
pub fn map_locale_to_language(locale: &str) -> &'static str {
    let tag = locale.trim().to_ascii_lowercase().replace('_', "-");
    if tag.is_empty() {
        return "en";
    }
    if tag.starts_with("zh-tw")
        || tag.starts_with("zh-hk")
        || tag.starts_with("zh-mo")
        || tag.contains("hant")
    {
        return "zh-TW";
    }
    if tag.starts_with("zh") {
        return "zh-CN";
    }
    let primary = tag.split('-').next().unwrap_or("");
    let mapped = match primary {
        "nb" | "nn" | "no" => "no",
        other => other,
    };
    LANGUAGES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(mapped))
        .map(|l| l.code)
        .unwrap_or("en")
}

/// Detects the user's Windows region/language via `GetUserDefaultLocaleName`.
pub fn detect_system_language() -> &'static str {
    let mut buf = [0u16; 85];
    let len = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if len <= 1 {
        return "en";
    }
    let end = (len as usize - 1).min(buf.len());
    let locale = String::from_utf16_lossy(&buf[..end]);
    map_locale_to_language(&locale)
}

pub fn current_code() -> &'static str {
    current_meta().code
}

pub fn current_meta() -> &'static LanguageMeta {
    let idx = ACTIVE_IDX.load(Ordering::Relaxed).min(LANGUAGES.len() - 1);
    &LANGUAGES[idx]
}

pub fn t(key: &str) -> &'static str {
    let idx = ACTIVE_IDX.load(Ordering::Relaxed).min(LANGUAGES.len() - 1);
    if let Ok(key_idx) = I18N_KEYS.binary_search(&key) {
        return value_at(idx, key_idx);
    }
    debug_assert!(false, "missing i18n key: {key}");
    ""
}

fn format_template(tmpl: &str, args: &[&str]) -> String {
    let bytes = tmpl.as_bytes();
    let mut out = String::with_capacity(tmpl.len());
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b'}' {
                if let Ok(idx) = tmpl[i + 1..j].parse::<usize>() {
                    if let Some(arg) = args.get(idx) {
                        out.push_str(&tmpl[last..i]);
                        out.push_str(arg);
                        i = j + 1;
                        last = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&tmpl[last..]);
    out
}

pub fn tf(key: &str, args: &[&str]) -> String {
    format_template(t(key), args)
}

pub fn filter_languages(query: &str) -> Vec<&'static LanguageMeta> {
    let raw_q = query.trim();
    let q = raw_q.to_lowercase();
    if q.is_empty() {
        return LANGUAGES.iter().collect();
    }
    let index = search_index();
    let mut prefix_hits = Vec::new();
    let mut sub_hits = Vec::new();
    for (lang, entry) in LANGUAGES.iter().zip(index.iter()) {
        let is_prefix =
            entry.en.starts_with(&q) || entry.nat.starts_with(&q) || entry.code.starts_with(&q);
        let is_match = is_prefix
            || entry.en.contains(&q)
            || entry.nat.contains(&q)
            || entry.code.contains(&q)
            || entry.aliases.contains(&q)
            || lang.flag_emoji.contains(raw_q);
        if is_prefix {
            prefix_hits.push(lang);
        } else if is_match {
            sub_hits.push(lang);
        }
    }
    prefix_hits.extend(sub_hits);
    prefix_hits
}

pub fn font_for_code(code: &str) -> &'static str {
    match code {
        "zh-CN" => "Microsoft YaHei UI",
        "zh-TW" => "Microsoft JhengHei UI",
        "ja" => "Yu Gothic UI",
        "ko" => "Malgun Gothic",
        "hi" => "Nirmala UI",
        "th" => "Leelawadee UI",
        _ => "Segoe UI",
    }
}

/// Uniform font scale across all 29 languages (no per-language size drift).
pub fn font_scale_for_code(_code: &str) -> f32 {
    1.0
}

/// Fonts without a SemiBold (600) face snap 600 up to heavy 700 Bold; use 500
/// on non-active UI labels so those scripts render cleanly at Regular weight.
pub fn ui_weight_for_code(code: &str) -> i32 {
    match code {
        "zh-CN" | "zh-TW" | "ko" | "th" | "hi" => 500,
        _ => 600,
    }
}

pub fn apply_to_main(ui: &MainWindow) {
    let tr = ui.global::<Tr>();
    let code = current_code();
    tr.set_font_family(font_for_code(code).into());
    tr.set_font_scale(font_scale_for_code(code));
    tr.set_weight_ui(ui_weight_for_code(code));
    tr.set_nav_clicker(t("nav_clicker").into());
    tr.set_nav_macro(t("nav_macro").into());
    tr.set_nav_trigger(t("nav_trigger").into());
    tr.set_nav_settings(t("nav_settings").into());

    tr.set_start(t("common_start").into());
    tr.set_stop(t("common_stop").into());
    tr.set_clear(t("common_clear").into());
    tr.set_confirm(t("common_confirm").into());
    tr.set_save(t("common_save").into());
    tr.set_open(t("common_open").into());
    tr.set_export(t("common_export").into());
    tr.set_import(t("common_import").into());
    tr.set_refresh(t("common_refresh").into());
    tr.set_copy(t("common_copy").into());
    tr.set_done(t("common_done").into());
    tr.set_more(t("common_more").into());
    tr.set_less(t("common_less").into());
    tr.set_pick_spot(t("common_pick_spot").into());
    tr.set_left(t("common_left").into());
    tr.set_right(t("common_right").into());
    tr.set_middle(t("common_middle").into());
    tr.set_off(t("common_off").into());
    tr.set_ms(t("common_ms").into());
    tr.set_sec_short(t("common_s").into());
    tr.set_sec(t("common_sec").into());
    tr.set_press_key(t("common_press_key").into());
    tr.set_press_key_dots(t("common_press_key_dots").into());
    tr.set_got_it(t("common_got_it").into());
    tr.set_simple(t("common_simple").into());
    tr.set_advanced(t("common_advanced").into());
    tr.set_hide_advanced(t("common_hide_advanced").into());
    tr.set_click(t("common_click").into());
    tr.set_clicks(t("common_clicks").into());
    tr.set_play(t("common_play").into());
    tr.set_rec(t("common_rec").into());
    tr.set_speed(t("common_speed").into());
    tr.set_status(t("common_status").into());
    tr.set_discard(t("common_discard").into());

    tr.set_clicker_subtab_clicker(t("clicker_subtab_clicker").into());
    tr.set_clicker_subtab_options(t("clicker_subtab_options").into());
    tr.set_clicker_speed(t("clicker_speed").into());
    tr.set_clicker_cps_unit(t("clicker_cps_unit").into());
    tr.set_clicker_ms_apart(t("clicker_ms_apart").into());
    tr.set_clicker_quick_speeds(t("clicker_quick_speeds").into());
    tr.set_clicker_bench_title(t("clicker_bench_title").into());
    tr.set_clicker_bench_desc(t("clicker_bench_desc").into());
    tr.set_clicker_mouse_section(t("clicker_mouse_section").into());
    tr.set_clicker_mouse_button(t("clicker_mouse_button").into());
    tr.set_clicker_click_type(t("clicker_click_type").into());
    tr.set_clicker_single(t("clicker_single").into());
    tr.set_clicker_double(t("clicker_double").into());
    tr.set_clicker_hold(t("clicker_hold").into());
    tr.set_clicker_where_to_click(t("clicker_where_to_click").into());
    tr.set_clicker_my_mouse(t("clicker_my_mouse").into());
    tr.set_clicker_one_spot(t("clicker_one_spot").into());
    tr.set_clicker_multi_spot(t("clicker_multi_spot").into());
    tr.set_clicker_screen_spot(t("clicker_screen_spot").into());
    tr.set_clicker_add_spot(t("clicker_add_spot").into());
    tr.set_clicker_stop_trigger_section(t("clicker_stop_trigger_section").into());
    tr.set_clicker_stop_after(t("clicker_stop_after").into());
    tr.set_clicker_never(t("clicker_never").into());
    tr.set_clicker_count(t("clicker_count").into());
    tr.set_clicker_timer(t("clicker_timer").into());
    tr.set_clicker_hotkey_style(t("clicker_hotkey_style").into());
    tr.set_clicker_on_off(t("clicker_on_off").into());
    tr.set_clicker_hold_key(t("clicker_hold_key").into());
    tr.set_clicker_burst(t("clicker_burst").into());
    tr.set_clicker_start_delay(t("clicker_start_delay").into());
    tr.set_clicker_speed_cap(t("clicker_speed_cap").into());
    tr.set_clicker_natural_pace(t("clicker_natural_pace").into());

    tr.set_macro_subtab_steps(t("macro_subtab_steps").into());
    tr.set_macro_subtab_speed(t("macro_subtab_speed").into());
    tr.set_macro_subtab_saved(t("macro_subtab_saved").into());
    tr.set_macro_add_click(t("macro_add_click").into());
    tr.set_macro_add_key(t("macro_add_key").into());
    tr.set_macro_press_a_key(t("macro_press_a_key").into());
    tr.set_macro_add_wait(t("macro_add_wait").into());
    tr.set_macro_add_text(t("macro_add_text").into());
    tr.set_macro_empty_sub(t("macro_empty_sub").into());
    tr.set_macro_edit_hint(t("macro_edit_hint").into());
    tr.set_macro_insp_wait(t("macro_insp_wait").into());
    tr.set_macro_insp_max(t("macro_insp_max").into());
    tr.set_macro_insp_key(t("macro_insp_key").into());
    tr.set_macro_insp_text_placeholder(t("macro_insp_text_placeholder").into());
    tr.set_macro_insp_name_placeholder(t("macro_insp_name_placeholder").into());
    tr.set_macro_insp_hold_down(t("macro_insp_hold_down").into());
    tr.set_macro_insp_wait_after(t("macro_insp_wait_after").into());
    tr.set_macro_insp_times(t("macro_insp_times").into());
    tr.set_macro_repeat_speed_section(t("macro_repeat_speed_section").into());
    tr.set_macro_repeat(t("macro_repeat").into());
    tr.set_macro_until_stop(t("macro_until_stop").into());
    tr.set_macro_seconds(t("macro_seconds").into());
    tr.set_macro_stop_with(t("macro_stop_with").into());
    tr.set_macro_playback_speed(t("macro_playback_speed").into());
    tr.set_macro_natural_timing(t("macro_natural_timing").into());
    tr.set_macro_pauses_section(t("macro_pauses_section").into());
    tr.set_macro_step_pause(t("macro_step_pause").into());
    tr.set_macro_key_press(t("macro_key_press").into());
    tr.set_macro_loop_pause(t("macro_loop_pause").into());
    tr.set_macro_safety_pause(t("macro_safety_pause").into());
    tr.set_macro_quick_pause(t("macro_quick_pause").into());
    tr.set_macro_run_preview(t("macro_run_preview").into());
    tr.set_macro_legend_action(t("macro_legend_action").into());
    tr.set_macro_legend_between(t("macro_legend_between").into());
    tr.set_macro_legend_before_repeat(t("macro_legend_before_repeat").into());
    tr.set_macro_freeze_warn(t("macro_freeze_warn").into());
    tr.set_macro_current_macro(t("macro_current_macro").into());
    tr.set_macro_save_this(t("macro_save_this").into());
    tr.set_macro_unsaved_edits(t("macro_unsaved_edits").into());
    tr.set_macro_saved(t("macro_saved").into());
    tr.set_macro_name_copy_placeholder(t("macro_name_copy_placeholder").into());
    tr.set_macro_name_placeholder(t("macro_name_placeholder").into());
    tr.set_macro_save_as_new(t("macro_save_as_new").into());
    tr.set_macro_saved_macros(t("macro_saved_macros").into());
    tr.set_macro_new_macro(t("macro_new_macro").into());
    tr.set_macro_no_saved(t("macro_no_saved").into());

    tr.set_trigger_desc(t("trigger_desc").into());
    tr.set_trigger_capture(t("trigger_capture").into());
    tr.set_trigger_recapture(t("trigger_recapture").into());
    tr.set_trigger_match(t("trigger_match").into());
    tr.set_trigger_exact(t("trigger_exact").into());
    tr.set_trigger_close(t("trigger_close").into());
    tr.set_trigger_loose(t("trigger_loose").into());
    tr.set_trigger_search(t("trigger_search").into());
    tr.set_trigger_full_screen(t("trigger_full_screen").into());
    tr.set_trigger_area(t("trigger_area").into());
    tr.set_trigger_search_area(t("trigger_search_area").into());
    tr.set_trigger_pick_area(t("trigger_pick_area").into());
    tr.set_trigger_when_matched(t("trigger_when_matched").into());
    tr.set_trigger_run_macro(t("trigger_run_macro").into());
    tr.set_trigger_macro_to_run(t("trigger_macro_to_run").into());
    tr.set_trigger_current_macro(t("trigger_current_macro").into());
    tr.set_trigger_browse_json(t("trigger_browse_json").into());
    tr.set_trigger_after_match(t("trigger_after_match").into());
    tr.set_trigger_keep_watching(t("trigger_keep_watching").into());
    tr.set_trigger_cooldown(t("trigger_cooldown").into());
    tr.set_trigger_hotkey(t("trigger_hotkey").into());
    tr.set_trigger_notice(t("trigger_notice").into());

    tr.set_settings_subtab_general(t("settings_subtab_general").into());
    tr.set_settings_subtab_hotkeys(t("settings_subtab_hotkeys").into());
    tr.set_settings_subtab_updates(t("settings_subtab_updates").into());
    tr.set_settings_language_section(t("settings_language_section").into());
    tr.set_settings_app_language(t("settings_app_language").into());
    tr.set_settings_search_languages(t("settings_search_languages").into());
    tr.set_settings_no_languages(t("settings_no_languages").into());
    tr.set_settings_floating_bar(t("settings_floating_bar").into());
    tr.set_settings_show_floating_bar(t("settings_show_floating_bar").into());
    tr.set_settings_safety(t("settings_safety").into());
    tr.set_settings_corner_stop(t("settings_corner_stop").into());
    tr.set_settings_target_window(t("settings_target_window").into());
    tr.set_settings_any_window(t("settings_any_window").into());
    tr.set_settings_run_background(t("settings_run_background").into());
    tr.set_settings_window(t("settings_window").into());
    tr.set_settings_keep_running(t("settings_keep_running").into());
    tr.set_settings_start_menu(t("settings_start_menu").into());
    tr.set_settings_feel(t("settings_feel").into());
    tr.set_settings_effects(t("settings_effects").into());
    tr.set_settings_sounds(t("settings_sounds").into());
    tr.set_settings_shortcuts(t("settings_shortcuts").into());
    tr.set_settings_hk_clicker(t("settings_hk_clicker").into());
    tr.set_settings_hk_record(t("settings_hk_record").into());
    tr.set_settings_hk_play(t("settings_hk_play").into());
    tr.set_settings_hk_trigger(t("settings_hk_trigger").into());
    tr.set_settings_hk_stop(t("settings_hk_stop").into());
    tr.set_settings_one_key_title(t("settings_one_key_title").into());
    tr.set_settings_one_key_desc(t("settings_one_key_desc").into());
    tr.set_settings_one_key_hint(t("settings_one_key_hint").into());
    tr.set_settings_whats_new(t("settings_whats_new").into());
    tr.set_settings_github_source(t("settings_github_source").into());
    tr.set_settings_update_notifications(t("settings_update_notifications").into());
    tr.set_settings_show_whats_new_after(t("settings_show_whats_new_after").into());

    tr.set_nav_themes(t("nav_themes").into());
    tr.set_nav_scheduler(t("nav_scheduler").into());
    tr.set_nav_plugins(t("nav_plugins").into());
    tr.set_plugins_title(t("plugins_title").into());
    tr.set_plugins_subtitle(t("plugins_subtitle").into());
    tr.set_plugins_search(t("plugins_search").into());
    tr.set_plugins_empty(t("plugins_empty").into());

    tr.set_hud_bar_title(t("hud_bar_title").into());
    let clicks_raw = t("common_clicks");
    let mut chars = clicks_raw.chars();
    let hud_clicks = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    tr.set_hud_clicks_label(hud_clicks.into());
    tr.set_hud_preview_metrics(t("hud_preview_metrics").into());
    tr.set_hud_preview_clicks(t("hud_preview_clicks").into());

    tr.set_welcome_title(t("welcome_title").into());
    tr.set_welcome_subtitle(t("welcome_subtitle").into());
    tr.set_welcome_lang_change(t("welcome_lang_change").into());
    tr.set_welcome_get_started(t("welcome_get_started").into());
    tr.set_welcome_skip(t("welcome_skip").into());
    tr.set_welcome_mouse_label(t("welcome_mouse_label").into());
    tr.set_welcome_interval_fixed(t("welcome_interval_fixed").into());
    tr.set_welcome_steps_count(t("welcome_steps_count").into());
    tr.set_welcome_step_click(t("welcome_step_click").into());
    tr.set_welcome_step_wait(t("welcome_step_wait").into());
    tr.set_welcome_step_key(t("welcome_step_key").into());
    tr.set_welcome_guide_title(t("welcome_guide_title").into());
    tr.set_welcome_guide_subtitle(t("welcome_guide_subtitle").into());
    tr.set_welcome_guide_mouse_desc(t("welcome_guide_mouse_desc").into());
    tr.set_welcome_guide_macro_desc(t("welcome_guide_macro_desc").into());
    tr.set_welcome_guide_stop_title(t("welcome_guide_stop_title").into());
    tr.set_welcome_guide_stop_desc(t("welcome_guide_stop_desc").into());
    tr.set_welcome_status_mouse(t("welcome_status_mouse").into());
    tr.set_welcome_status_macro(t("welcome_status_macro").into());
    tr.set_welcome_status_stopped(t("welcome_status_stopped").into());
    tr.set_welcome_bg_title(t("welcome_bg_title").into());
    tr.set_welcome_bg_subtitle(t("welcome_bg_subtitle").into());
    tr.set_welcome_theme_stock(t("welcome_theme_stock").into());
    tr.set_welcome_theme_sunset(t("welcome_theme_sunset").into());
    tr.set_welcome_theme_rain(t("welcome_theme_rain").into());
    tr.set_welcome_theme_snow(t("welcome_theme_snow").into());
    tr.set_welcome_theme_thunder(t("welcome_theme_thunder").into());
    tr.set_welcome_theme_aurora(t("welcome_theme_aurora").into());
    tr.set_welcome_preview_rate(t("welcome_preview_rate").into());
    tr.set_welcome_plugins_title(t("welcome_plugins_title").into());
    tr.set_welcome_plugins_subtitle(t("welcome_plugins_subtitle").into());
    tr.set_welcome_plugins_enabled(t("welcome_plugins_enabled").into());
    tr.set_welcome_back(t("welcome_back").into());
    tr.set_welcome_continue(t("welcome_continue").into());
    tr.set_welcome_open_relay(t("welcome_open_relay").into());

    tr.set_plugin_screen_trigger_name(t("plugin_screen_trigger_name").into());
    tr.set_plugin_screen_trigger_desc(t("plugin_screen_trigger_desc").into());
    tr.set_plugin_floating_bar_name(t("plugin_floating_bar_name").into());
    tr.set_plugin_floating_bar_desc(t("plugin_floating_bar_desc").into());
    tr.set_plugin_multi_spot_name(t("plugin_multi_spot_name").into());
    tr.set_plugin_multi_spot_desc(t("plugin_multi_spot_desc").into());
    tr.set_plugin_humanize_name(t("plugin_humanize_name").into());
    tr.set_plugin_humanize_desc(t("plugin_humanize_desc").into());
    tr.set_plugin_themes_name(t("plugin_themes_name").into());
    tr.set_plugin_themes_desc(t("plugin_themes_desc").into());
    tr.set_plugin_scheduler_name(t("plugin_scheduler_name").into());
    tr.set_plugin_scheduler_desc(t("plugin_scheduler_desc").into());

    tr.set_common_cancel(t("common_cancel").into());
    tr.set_common_clear(t("common_clear").into());
    tr.set_common_close(t("common_close").into());
    tr.set_common_delete(t("common_delete").into());
    tr.set_common_save(t("common_save").into());
    tr.set_btn_left(t("common_left").into());
    tr.set_btn_middle(t("common_middle").into());
    tr.set_btn_right(t("common_right").into());
    tr.set_press_any_key(t("common_press_key_dots").into());

    tr.set_clicker_mode_click(t("clicker_mode_click").into());
    tr.set_clicker_mode_scroll(t("clicker_mode_scroll").into());
    tr.set_clicker_scroll_label(t("clicker_scroll_label").into());
    tr.set_clicker_scroll_up(t("clicker_scroll_up").into());
    tr.set_clicker_scroll_down(t("clicker_scroll_down").into());
    tr.set_macro_add_screen(t("macro_add_screen").into());

    tr.set_plugins_back(t("plugins_back").into());
    tr.set_plugins_open_tab(t("plugins_open_tab").into());
    tr.set_plugins_mock_ready(t("plugins_mock_ready").into());
    tr.set_plugins_mock_clicks(t("plugins_mock_clicks").into());
    tr.set_plugins_mock_rec(t("plugins_mock_rec").into());
    tr.set_plugins_mock_start_mouse(t("plugins_mock_start_mouse").into());


    tr.set_themes_title(t("themes_title").into());
    tr.set_themes_section_builtin(t("themes_section_builtin").into());
    tr.set_themes_section_motion(t("themes_section_motion").into());
    tr.set_themes_section_custom(t("themes_section_custom").into());
    tr.set_themes_custom_none(t("themes_custom_none").into());
    tr.set_themes_custom_formats(t("themes_custom_formats").into());
    tr.set_themes_choose_file(t("themes_choose_file").into());
    tr.set_themes_framing(t("themes_framing").into());
    tr.set_themes_fit_fill(t("themes_fit_fill").into());
    tr.set_themes_fit_original(t("themes_fit_original").into());
    tr.set_themes_dim(t("themes_dim").into());
    tr.set_themes_zoom(t("themes_zoom").into());
    tr.set_themes_pan_x(t("themes_pan_x").into());
    tr.set_themes_pan_y(t("themes_pan_y").into());
    tr.set_themes_share_setup(t("themes_share_setup").into());
    tr.set_themes_export(t("themes_export").into());
    tr.set_themes_import(t("themes_import").into());

    tr.set_scheduler_title(t("scheduler_title").into());
    tr.set_scheduler_add_section(t("scheduler_add_section").into());
    tr.set_scheduler_action(t("scheduler_action").into());
    tr.set_scheduler_start_mouse(t("scheduler_start_mouse").into());
    tr.set_scheduler_stop_all(t("scheduler_stop_all").into());
    tr.set_scheduler_start_macro(t("scheduler_start_macro").into());
    tr.set_scheduler_start_trigger(t("scheduler_start_trigger").into());
    tr.set_scheduler_repeat(t("scheduler_repeat").into());
    tr.set_scheduler_add(t("scheduler_add").into());
    tr.set_scheduler_list_section(t("scheduler_list_section").into());
    tr.set_scheduler_empty(t("scheduler_empty").into());
    tr.set_scheduler_delete(t("scheduler_delete").into());

    tr.set_settings_data_backups(t("settings_data_backups").into());
    tr.set_settings_data_folder(t("settings_data_folder").into());
    tr.set_settings_open_folder(t("settings_open_folder").into());
    tr.set_settings_backup_label(t("settings_backup_label").into());
    tr.set_settings_export_backup(t("settings_export_backup").into());
    tr.set_settings_import_relay(t("settings_import_relay").into());

    tr.set_spot_title(t("spot_title").into());
    tr.set_spot_key(t("spot_key").into());
    tr.set_spot_keybind(t("spot_keybind").into());
    tr.set_spot_delay_ms(t("spot_delay_ms").into());
    tr.set_spot_order(t("spot_order").into());

    tr.set_import_modal_title(t("import_modal_title").into());
    tr.set_import_modal_subtitle(t("import_modal_subtitle").into());
    tr.set_import_modal_legacy_note(t("import_modal_legacy_note").into());
    tr.set_import_modal_replace(t("import_modal_replace").into());
    tr.set_import_modal_keep_both(t("import_modal_keep_both").into());
    tr.set_import_modal_skip(t("import_modal_skip").into());
    tr.set_import_modal_update_import(t("import_modal_update_import").into());
    tr.set_import_modal_import(t("import_modal_import").into());

    tr.set_settings_reset_label(t("settings_reset_label").into());
    tr.set_settings_reset_btn(t("settings_reset_btn").into());
    tr.set_reset_modal_title(t("reset_modal_title").into());
    tr.set_reset_modal_subtitle(t("reset_modal_subtitle").into());
    tr.set_reset_select_all(t("reset_select_all").into());
    tr.set_reset_select_none(t("reset_select_none").into());
    tr.set_reset_opt_settings(t("reset_opt_settings").into());
    tr.set_reset_opt_settings_hint(t("reset_opt_settings_hint").into());
    tr.set_reset_opt_macros(t("reset_opt_macros").into());
    tr.set_reset_opt_macros_hint(t("reset_opt_macros_hint").into());
    tr.set_reset_opt_mouse(t("reset_opt_mouse").into());
    tr.set_reset_opt_mouse_hint(t("reset_opt_mouse_hint").into());
    tr.set_reset_opt_plugins(t("reset_opt_plugins").into());
    tr.set_reset_opt_plugins_hint(t("reset_opt_plugins_hint").into());
    tr.set_reset_opt_themes(t("reset_opt_themes").into());
    tr.set_reset_opt_themes_hint(t("reset_opt_themes_hint").into());
    tr.set_reset_opt_windows_app(t("reset_opt_windows_app").into());
    tr.set_reset_opt_windows_app_hint(t("reset_opt_windows_app_hint").into());
    tr.set_reset_confirm_fresh(t("reset_confirm_fresh").into());
    tr.set_reset_confirm_selected(t("reset_confirm_selected").into());

    tr.set_clicker_pacing(t("clicker_pacing").into());
    tr.set_themes_share_section(t("themes_share_section").into());
    tr.set_themes_reset_sliders(t("themes_reset_sliders").into());
    tr.set_scheduler_countdown(t("scheduler_countdown").into());
    tr.set_scheduler_clock_time(t("scheduler_clock_time").into());
    tr.set_scheduler_label_placeholder(t("scheduler_label_placeholder").into());
    tr.set_plugins_filter_all(t("plugins_filter_all").into());
    tr.set_plugins_filter_active(t("plugins_filter_active").into());
    tr.set_plugins_filter_off(t("plugins_filter_off").into());
    tr.set_plugins_card_details(t("plugins_card_details").into());
    tr.set_plugins_status_on(t("plugins_status_on").into());
    tr.set_plugins_install(t("plugins_install").into());
    tr.set_plugins_installing(t("plugins_installing").into());
    tr.set_plugins_update(t("plugins_update").into());
    tr.set_plugins_remove(t("plugins_remove").into());
    tr.set_plugins_remove_body(t("plugins_remove_body").into());
    tr.set_plugins_keep_data(t("plugins_keep_data").into());
    tr.set_plugins_delete_data(t("plugins_delete_data").into());
    tr.set_plugins_offline(t("plugins_offline").into());
    tr.set_plugins_retry(t("plugins_retry").into());
    tr.set_plugins_view_github(t("plugins_view_github").into());
    tr.set_settings_discord_desc(t("settings_discord_desc").into());
    tr.set_settings_discord_join(t("settings_discord_join").into());
    tr.set_macro_undo(t("macro_undo").into());
    tr.set_a11y_move_up(t("a11y_move_up").into());
    tr.set_a11y_move_down(t("a11y_move_down").into());
    tr.set_a11y_minimize(t("a11y_minimize").into());
    tr.set_a11y_use_step(t("a11y_use_step").into());
    tr.set_plugins_status_off(t("plugins_status_off").into());
    tr.set_plugins_detail_what_title(t("plugins_detail_what_title").into());
    tr.set_plugins_detail_how_title(t("plugins_detail_how_title").into());
    tr.set_plugins_enable_btn(t("plugins_enable_btn").into());
    tr.set_plugins_mock_fixed(t("plugins_mock_fixed").into());
    tr.set_plugins_mock_natural(t("plugins_mock_natural").into());

    tr.set_themes_cat_all(t("themes_cat_all").into());
    tr.set_themes_cat_classic(t("themes_cat_classic").into());
    tr.set_themes_cat_weather(t("themes_cat_weather").into());
    tr.set_themes_cat_pixel(t("themes_cat_pixel").into());
    tr.set_themes_cat_ambient(t("themes_cat_ambient").into());
    tr.set_themes_preview_stock(t("themes_preview_stock").into());
}

pub fn hud_text() -> HudText {
    let code = current_code();
    HudText {
        font_family: font_for_code(code).into(),
        font_scale: font_scale_for_code(code),
        font_weight: ui_weight_for_code(code),
        stop: t("common_stop").into(),
        click: t("common_click").into(),
        play: t("common_play").into(),
        rec: t("common_rec").into(),
        open: t("common_open").into(),
        title: t("hud_bar_title").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract_placeholders(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(rel) = bytes[i + 1..].iter().position(|&b| b == b'}') {
                    let inner = &s[i + 1..i + 1 + rel];
                    if !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit()) {
                        out.push(format!("{{{inner}}}"));
                    }
                    i += rel + 2;
                    continue;
                }
            }
            i += 1;
        }
        out.sort();
        out.dedup();
        out
    }

    #[test]
    fn all_29_languages_match_english_keys_and_placeholders() {
        assert_eq!(LANGUAGES.len(), 29);
        assert_eq!(I18N_LANG_CODES.len(), LANGUAGES.len());
        assert!(!I18N_KEYS.is_empty());
        assert_eq!(I18N_LANG_RANGES.len(), LANGUAGES.len());
        for (idx, lang) in LANGUAGES.iter().enumerate() {
            assert_eq!(
                I18N_LANG_CODES[idx], lang.code,
                "build.rs LANG_CODES order mismatch at index {idx}"
            );
            for (key_idx, k) in I18N_KEYS.iter().enumerate() {
                let en_val = value_at(0, key_idx);
                let val = value_at(idx, key_idx);
                assert!(
                    !val.trim().is_empty(),
                    "language {} key {k} is empty",
                    lang.code
                );
                let ep = extract_placeholders(en_val);
                let vp = extract_placeholders(val);
                assert_eq!(
                    ep, vp,
                    "language {} key {k} placeholder mismatch: expected {ep:?}, got {vp:?}",
                    lang.code
                );
            }
        }
    }

    #[test]
    fn format_template_is_single_pass() {
        assert_eq!(format_template("{0} -> {1}", &["{1}", "X"]), "{1} -> X");
        assert_eq!(format_template("{0} and {0}", &["ok"]), "ok and ok");
        assert_eq!(format_template("{0} {9}", &["a"]), "a {9}");
        assert_eq!(format_template("{{0}}", &["a"]), "{a}");
        assert_eq!(format_template("{abc}", &["a"]), "{abc}");
    }

    #[test]
    fn filter_languages_supports_english_native_code_alias_and_flag() {
        assert_eq!(filter_languages("").len(), 29);
        assert_eq!(filter_languages("ger").first().map(|l| l.code), Some("de"));
        assert_eq!(
            filter_languages("deutsch").first().map(|l| l.code),
            Some("de")
        );
        assert_eq!(filter_languages("中文").len(), 2);
        assert_eq!(
            filter_languages("рус").first().map(|l| l.code),
            Some("ru")
        );
        assert_eq!(
            filter_languages("pt").first().map(|l| l.code),
            Some("pt")
        );
        assert_eq!(
            filter_languages("\u{1F1F5}\u{1F1F1}")
                .first()
                .map(|l| l.code),
            Some("pl")
        );
        assert!(filter_languages("zzzz-nonexistent").is_empty());
    }

    #[test]
    fn all_29_flags_render_valid_rgba() {
        for lang in LANGUAGES {
            let rgba = flags::flag_rgba(lang.code);
            assert_eq!(rgba.len(), 40 * 28 * 4, "bad buffer size for {}", lang.code);
            let center = (14 * 40 + 20) * 4;
            assert_eq!(rgba[center + 3], 255, "center alpha missing for {}", lang.code);
            assert_eq!(rgba[3], 0, "rounded corner should be transparent for {}", lang.code);
        }
    }

    #[test]
    fn font_scale_and_weight_valid_for_all_29_languages() {
        for lang in LANGUAGES {
            let scale = font_scale_for_code(lang.code);
            assert!(
                (scale - 1.0).abs() < f32::EPSILON,
                "expected uniform font scale 1.0 for {}: {scale}",
                lang.code
            );
            let w = ui_weight_for_code(lang.code);
            assert!(
                w == 500 || w == 600,
                "unexpected ui weight for {}: {w}",
                lang.code
            );
        }
    }

    #[test]
    fn map_locale_handles_windows_region_tags() {
        assert_eq!(map_locale_to_language("nl-NL"), "nl");
        assert_eq!(map_locale_to_language("en-US"), "en");
        assert_eq!(map_locale_to_language("zh-TW"), "zh-TW");
        assert_eq!(map_locale_to_language("zh-HK"), "zh-TW");
        assert_eq!(map_locale_to_language("zh-CN"), "zh-CN");
        assert_eq!(map_locale_to_language("zh-SG"), "zh-CN");
        assert_eq!(map_locale_to_language("pt-BR"), "pt");
        assert_eq!(map_locale_to_language("nb-NO"), "no");
        assert_eq!(map_locale_to_language("nn-NO"), "no");
        assert_eq!(map_locale_to_language("de-AT"), "de");
        assert_eq!(map_locale_to_language("fr-CA"), "fr");
        assert_eq!(map_locale_to_language("ja-JP"), "ja");
        assert_eq!(map_locale_to_language("xx-ZZ"), "en");
        assert_eq!(map_locale_to_language(""), "en");
    }
}
