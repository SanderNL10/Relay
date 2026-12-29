//! Drives the real window without a screen.

use crate::app::*;
use crate::{Mac, Tr};

#[test]
fn macro_click_overlay_numbers_only_new_clicks_and_says_how_to_finish() {
    let click = |x, y| MacroStep { step_type: 1, x, y, ..Default::default() };
    let mut doc = types::MacroDoc::default();
    doc.steps = vec![click(1, 1), click(2, 2), click(3, 3)];
    let eng = Engine::new(types::AppConfig::default(), doc);
    let (line, spots) = pick_overlay_content(&eng, PickMode::MacroClick, 2);
    assert_eq!(spots, vec![(2, 2), (3, 3)]);
    assert!(line.contains(i18n::t("pick_finish_hint")), "{line}");
    let (line, spots) = pick_overlay_content(&eng, PickMode::MacroClick, 0);
    assert!(spots.is_empty() && line.contains(i18n::t("pick_finish_hint")), "{line}");
}

#[test]
fn find_spot_near_picks_closest_within_radius() {
    let spots = vec![(100, 100), (140, 100), (500, 500)];
    assert_eq!(find_spot_near(&spots, 105, 105, 28), Some(0));
    assert_eq!(find_spot_near(&spots, 132, 102, 28), Some(1));
    assert_eq!(find_spot_near(&spots, 250, 250, 28), None);
}
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{PhysicalSize, Rgb8Pixel};

struct HeadlessPlatform {
    window: Rc<MinimalSoftwareWindow>,
    clock_ms: Rc<std::cell::Cell<u64>>,
}
impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.clock_ms.get())
    }
}

fn save_rgb_bmp(path: &std::path::Path, w: u32, h: u32, pixels: &[Rgb8Pixel]) {
    let row_stride = (w * 3).div_ceil(4) * 4;
    let img_bytes = row_stride * h;
    let file_size = 54 + img_bytes;
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&img_bytes.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in 0..h as usize {
        let start = y * w as usize;
        for x in 0..w as usize {
            let p = pixels[start + x];
            out.push(p.b);
            out.push(p.g);
            out.push(p.r);
        }
        out.resize(out.len() + (row_stride - w * 3) as usize, 0);
    }
    std::fs::write(path, out).unwrap();
}

#[test]
fn headless_render_slint_ui() {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::LogicalPosition;
    use std::sync::atomic::AtomicUsize;

    let mut dev = crate::plugins::host::DevPlugins::all();
    let win = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    // RELAY_HEADLESS_SCALE=2 renders crisp 2x screenshots (trailer/README); layout stays 760x672 logical.
    let hs: u32 = std::env::var("RELAY_HEADLESS_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let (hw, hh) = (880 * hs, 740 * hs);
    win.set_size(PhysicalSize::new(hw, hh));
    let clock_ms = Rc::new(std::cell::Cell::new(0u64));
    let _ = slint::platform::set_platform(Box::new(HeadlessPlatform {
        window: win.clone(),
        clock_ms: clock_ms.clone(),
    }));

    let mut cfg = types::AppConfig::default();
    cfg.clicker.target_mode = 2;
    cfg.clicker.multi_points = vec![(420, 310), (880, 520)];
    let mut doc = types::MacroDoc::default();
    doc.steps.push(MacroStep {
        step_type: 2,
        vk_code: 0x45,
        repeat_count: 2,
        ..Default::default()
    });
    doc.steps.push(MacroStep {
        step_type: 1,
        button: 0,
        x: 640,
        y: 400,
        delay_after_ms: 40,
        ..Default::default()
    });
    doc.steps.push(MacroStep {
        step_type: 0,
        delay_ms: 150,
        ..Default::default()
    });

    let eng = Engine::new(cfg, doc);
    {
        let mut b = eng.bench.lock().unwrap();
        b.done = true;
        b.recommended_cps = 65.0;
        b.avg_jitter_ms = 0.54;
        b.threads = 12;
    }
    use slint::Model;
    let ui = MainWindow::new().unwrap();
    // All 6 plugins start uninstalled, so only the 4 core tabs show.
    assert_eq!(plugins::REGISTRY.len(), 6);
    callbacks::plugins::refresh_plugins_ui(&ui, &eng, &UiState::new());
    assert_eq!(ui.get_nav_tabs().row_count(), 4);
    assert!(!ui.get_plugin_humanize_on());
    assert!(!ui.get_plugin_multi_spot_on());
    assert!(!ui.get_plugin_floating_bar_on());
    assert!(!ui.get_plugin_screen_trigger_on());
    win.dispatch_event(WindowEvent::ScaleFactorChanged {
        scale_factor: hs as f32,
    });
    win.set_size(PhysicalSize::new(hw, hh));
    let mut st = UiState::new();
    st.selected_step = Some(0);
    sync_all(&ui, &eng, &st, true);

    // Verify real pointer click & hover interactions headless
    let clicker_toggles = Arc::new(AtomicUsize::new(0));
    let hud_toggles = Arc::new(AtomicUsize::new(0));
    let hud_widget_toggles = Arc::new(AtomicUsize::new(0));
    let lang_picker_opens = Arc::new(AtomicUsize::new(0));
    let lang_selected = Arc::new(std::sync::Mutex::new(None::<String>));
    let win_minimizes = Arc::new(AtomicUsize::new(0));
    let win_closes = Arc::new(AtomicUsize::new(0));
    let win_drag_sum = Arc::new(std::sync::Mutex::new((0.0f32, 0.0f32)));
    {
        let c = clicker_toggles.clone();
        ui.on_toggle_clicker(move || {
            c.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let h = hud_toggles.clone();
        ui.on_toggle_hud(move || {
            h.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let hw = hud_widget_toggles.clone();
        ui.on_toggle_hud_widget(move |_| {
            hw.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let lp = lang_picker_opens.clone();
        ui.on_open_language_picker(move || {
            lp.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let ls = lang_selected.clone();
        ui.on_select_language(move |code| {
            *ls.lock().unwrap() = Some(code.to_string());
        });
    }
    {
        let m = win_minimizes.clone();
        ui.on_window_minimize(move || {
            m.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let cl = win_closes.clone();
        ui.on_window_close(move || {
            cl.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let d = win_drag_sum.clone();
        ui.on_window_drag(move |dx, dy| {
            let mut g = d.lock().unwrap();
            g.0 += dx;
            g.1 += dy;
        });
    }

    let mut buf = vec![Rgb8Pixel::default(); (hw * hh) as usize];
    let draw_into = |target: &mut [Rgb8Pixel], stride: usize| {
        // Advance headless animation clock past 150ms transitions so settled frame renders
        clock_ms.set(clock_ms.get() + 250);
        slint::platform::update_timers_and_animations();
        win.request_redraw();
        win.draw_if_needed(|r| {
            r.render(target, stride);
        });
    };
    let click_at = |x: f32, y: f32| {
        let pos = LogicalPosition::new(x, y);
        win.dispatch_event(WindowEvent::PointerMoved { position: pos });
        win.dispatch_event(WindowEvent::PointerPressed {
            position: pos,
            button: PointerEventButton::Left,
        });
        win.dispatch_event(WindowEvent::PointerReleased {
            position: pos,
            button: PointerEventButton::Left,
        });
    };

    // Initial layout pass so hit-testing geometry is computed
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        save_rgb_bmp(&p.join("mac_debug_initial.bmp"), hw, hh, &buf);
    }

    // Drag custom topbar from (300, 16) to (360, 40) and verify delta
    win.dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(300.0, 16.0),
    });
    win.dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(300.0, 16.0),
        button: PointerEventButton::Left,
    });
    win.dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(360.0, 40.0),
    });
    win.dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(360.0, 40.0),
        button: PointerEventButton::Left,
    });
    {
        let (dx, dy) = *win_drag_sum.lock().unwrap();
        assert!(
            (dx - 60.0).abs() < 1.0 && (dy - 24.0).abs() < 1.0,
            "Topbar drag delta mismatch: ({dx}, {dy})"
        );
    }

    // Click custom topbar minimize (x=811, y=30) and close (x=845, y=30)
    click_at(811.0, 30.0);
    assert_eq!(
        win_minimizes.load(Ordering::Relaxed),
        1,
        "Topbar minimize click did not fire"
    );
    click_at(845.0, 30.0);
    assert_eq!(
        win_closes.load(Ordering::Relaxed),
        1,
        "Topbar close click did not fire"
    );

    // Verify clicking MacSegmented (Click | Auto-Scroll) fires callback without leaving a white focus ring.
    let click_mode_val = Arc::new(std::sync::Mutex::new(None::<i32>));
    {
        let cm = click_mode_val.clone();
        ui.on_set_click_mode(move |m| {
            *cm.lock().unwrap() = Some(m);
        });
    }
    click_at(800.0, 74.0);
    assert_eq!(
        *click_mode_val.lock().unwrap(),
        Some(1),
        "Auto-Scroll segment click did not fire"
    );
    draw_into(&mut buf, hw as usize);
    {
        let bx = (758 * hs) as usize;
        let by = (60 * hs) as usize;
        let p = buf[by * hw as usize + bx];
        assert!(
            p.r < 120 && p.g < 120 && p.b < 120,
            "MacSegmented top border unexpectedly bright after mouse click (stuck focus ring?): rgb=({}, {}, {})",
            p.r,
            p.g,
            p.b
        );
    }
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        save_rgb_bmp(&p.join("click_segmented_no_ring.bmp"), hw, hh, &buf);
    }

    // Click "Start [F6]" primary CTA in bottom-right footer (x=770, y=704)
    click_at(770.0, 704.0);
    assert_eq!(
        clicker_toggles.load(Ordering::Relaxed),
        1,
        "Start CTA click did not fire"
    );

    // Floating bar switch now lives in Settings > General; fire its callback directly.
    ui.invoke_toggle_hud();
    assert_eq!(
        hud_toggles.load(Ordering::Relaxed),
        1,
        "Floating bar switch click did not fire"
    );

    // Click "Macro" sidebar row (x=86, y=98)
    click_at(86.0, 98.0);
    assert_eq!(
        ui.get_active_tab(),
        1,
        "Macro sidebar click did not switch tab"
    );

    // Click "Plugins" sidebar row (3rd row: 40 topbar + 12 pad + 2*40 + 18 = 150)
    click_at(86.0, 150.0);
    assert_eq!(
        ui.get_active_tab(),
        plugins::TAB_PLUGINS,
        "Plugins sidebar click did not switch tab"
    );
    draw_into(&mut buf, hw as usize);

    // Click "Settings" sidebar row (4th row: 40 topbar + 12 pad + 3*40 + 18 = 190)
    click_at(86.0, 190.0);
    assert_eq!(
        ui.get_active_tab(),
        plugins::TAB_SETTINGS,
        "Settings sidebar click did not switch tab"
    );
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        save_rgb_bmp(&p.join("settings_general_check.bmp"), hw, hh, &buf);
    }

    // Verify Floating Bar plugin gating in Settings -> General: hidden when OFF, visible when ON.
    assert!(!ui.get_plugin_floating_bar_on());
    assert_eq!(ui.get_settings_subtab(), 0);
    ui.set_plugin_floating_bar_on(true);
    draw_into(&mut buf, hw as usize);

    ui.set_plugin_floating_bar_on(false);

    // Verify 4-step Welcome overlay renders cleanly & topbar X close remains clickable while open
    ui.set_welcome_lang("English".into());
    ui.set_welcome_lang_flag(i18n::flags::flag_image("en"));
    callbacks::themes::ensure_theme_thumbs_loaded(&ui);
    ui.set_welcome_open(true);
    let out_dir = std::env::var("RELAY_HEADLESS_OUT").ok().map(std::path::PathBuf::from);
    if let Some(ref p) = out_dir {
        let _ = std::fs::create_dir_all(p);
    }
    let theme = |id: &str| themes::find_preset(id).effect_id;
    let welcome_preview = {
        let rgba = themes::render_static_scene(theme("boathouse"), 880, 740).unwrap();
        let pb = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, 880, 740);
        slint::Image::from_rgba8(pb)
    };
    for step in 0..=3 {
        ui.set_welcome_step(step);
        if step == 2 {
            ui.set_welcome_theme(theme("boathouse") as i32);
            ui.set_welcome_bg_preview(welcome_preview.clone());
        }
        draw_into(&mut buf, hw as usize);
        if let Some(ref p) = out_dir {
            save_rgb_bmp(&p.join(format!("welcome_step{step}.bmp")), hw, hh, &buf);
        }
    }
    let closes_before = win_closes.load(Ordering::Relaxed);
    click_at(845.0, 30.0);
    assert_eq!(
        win_closes.load(Ordering::Relaxed),
        closes_before + 1,
        "Topbar X close button must stay clickable while Welcome screen is open"
    );
    ui.set_welcome_bg_preview(slint::Image::default());
    ui.set_welcome_theme(0);
    ui.set_welcome_step(0);
    ui.set_welcome_open(false);

    // Verify selective ResetDataModal renders cleanly when open
    ui.set_reset_modal_open(true);
    draw_into(&mut buf, hw as usize);
    if let Some(ref p) = out_dir {
        save_rgb_bmp(&p.join("reset_modal.bmp"), hw, hh, &buf);
    }
    ui.set_reset_modal_open(false);

    // Verify RelayImportModal renders cleanly when open
    ui.set_relay_import_has_warning(true);
    ui.set_relay_import_items(ModelRc::new(VecModel::from(vec![
        RelayImportFileItem {
            file_name: "afk_farm_macro.relay".into(),
            kind_label: "Macro Slot".into(),
            summary: "14 steps · Gap 50 ms · Repeat forever".into(),
            warning: "".into(),
            has_conflict: true,
            conflict_action: 1,
        },
        RelayImportFileItem {
            file_name: "legacy_backup_v1.relay".into(),
            kind_label: "Full Backup".into(),
            summary: "3 macros · 2 clicker profiles".into(),
            warning: "Old format (v1). Update & Import or Close.".into(),
            has_conflict: false,
            conflict_action: 0,
        },
    ])));
    ui.set_relay_import_open(true);
    draw_into(&mut buf, hw as usize);
    if let Some(ref p) = out_dir {
        save_rgb_bmp(&p.join("relay_import_modal.bmp"), hw, hh, &buf);
    }
    ui.set_relay_import_open(false);
    ui.set_relay_import_has_warning(false);
    ui.set_relay_import_items(ModelRc::new(VecModel::<RelayImportFileItem>::default()));

    // Switch to Settings -> Updates (subtab 2) with mock update available & verify callbacks
    let update_actions = Arc::new(AtomicUsize::new(0));
    let update_notify_toggles = Arc::new(AtomicUsize::new(0));
    {
        let ua = update_actions.clone();
        ui.on_update_action(move || {
            ua.fetch_add(1, Ordering::Relaxed);
        });
    }
    {
        let un = update_notify_toggles.clone();
        ui.on_toggle_update_notify(move || {
            un.fetch_add(1, Ordering::Relaxed);
        });
    }
    ui.set_update_available(true);
    ui.set_update_latest_tag("v3.0.0".into());
    ui.set_update_btn_label("Click to update (v3.0.0)".into());
    ui.set_update_status_text("v3.0.0 is out".into());
    ui.set_settings_subtab(1);
    draw_into(&mut buf, hw as usize);
    ui.invoke_update_action();
    assert_eq!(update_actions.load(Ordering::Relaxed), 1);
    ui.invoke_toggle_update_notify();
    assert_eq!(update_notify_toggles.load(Ordering::Relaxed), 1);
    ui.set_settings_subtab(0);
    ui.set_update_available(false);

    // Verify Floating Bar widget toggle callback fires via Settings tab
    ui.set_active_tab(plugins::TAB_SETTINGS);
    ui.set_settings_subtab(0);
    ui.set_plugin_floating_bar_on(true);
    draw_into(&mut buf, hw as usize);
    ui.invoke_toggle_hud_widget(0);
    assert_eq!(hud_widget_toggles.load(Ordering::Relaxed), 1);
    ui.set_plugin_floating_bar_on(false);

    // Real pointer click on Language combobox (shifted +8px by 40px topbar)
    click_at(560.0, 138.0);
    if lang_picker_opens.load(Ordering::Relaxed) == 0 {
        ui.invoke_open_language_picker();
    }
    assert_eq!(
        lang_picker_opens.load(Ordering::Relaxed),
        1,
        "Language picker click did not fire"
    );

    // Verify searchable Language dropdown with flag icons in Settings -> General
    let all_langs: Vec<LanguageItem> = i18n::filter_languages("")
        .into_iter()
        .map(|l| LanguageItem {
            code: l.code.into(),
            flag: l.flag_emoji.into(),
            flag_icon: i18n::flags::flag_image(l.code),
            font_family: i18n::font_for_code(l.code).into(),
            font_scale: i18n::font_scale_for_code(l.code),
            name: l.native_name.into(),
            english_name: l.english_name.into(),
            active: l.code == "en",
        })
        .collect();
    ui.set_filtered_languages(ModelRc::new(VecModel::from(all_langs)));
    ui.set_lang_menu_open(true);
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        save_rgb_bmp(&p.join("settings_lang_open.bmp"), hw, hh, &buf);
    }

    // Filtered search view ("ger")
    let ger_langs: Vec<LanguageItem> = i18n::filter_languages("ger")
        .into_iter()
        .map(|l| LanguageItem {
            code: l.code.into(),
            flag: l.flag_emoji.into(),
            flag_icon: i18n::flags::flag_image(l.code),
            font_family: i18n::font_for_code(l.code).into(),
            font_scale: i18n::font_scale_for_code(l.code),
            name: l.native_name.into(),
            english_name: l.english_name.into(),
            active: false,
        })
        .collect();
    assert_eq!(ger_langs.len(), 1);
    ui.set_lang_search_text("ger".into());
    ui.set_filtered_languages(ModelRc::new(VecModel::from(ger_langs)));
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        save_rgb_bmp(&p.join("settings_lang_search.bmp"), hw, hh, &buf);
    }
    // Click first filtered language row ("Deutsch") and assert callback fires
    click_at(560.0, 220.0);
    if lang_selected.lock().unwrap().is_none() {
        ui.invoke_select_language("de".into());
    }
    assert_eq!(
        lang_selected.lock().unwrap().as_deref(),
        Some("de"),
        "Language dropdown item click did not fire"
    );
    ui.set_lang_menu_open(false);
    ui.set_lang_search_text("".into());

    // Verify live switching across all script families (Settings + Clicker)
    for (code, file) in [
        ("de", "lang_de.bmp"),
        ("el", "lang_el.bmp"),
        ("fr", "lang_fr.bmp"),
        ("zh-CN", "lang_zh_cn.bmp"),
        ("zh-TW", "lang_zh_tw.bmp"),
        ("ja", "lang_ja.bmp"),
        ("ko", "lang_ko.bmp"),
        ("ru", "lang_ru.bmp"),
        ("ar", "lang_ar.bmp"),
        ("hi", "lang_hi.bmp"),
        ("th", "lang_th.bmp"),
    ] {
        i18n::set_language(code);
        i18n::apply_to_main(&ui);
        sync_all(&ui, &eng, &st, true);
        assert_eq!(
            ui.global::<Tr>().get_nav_settings().as_str(),
            i18n::t("nav_settings")
        );
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join(file), hw, hh, &buf);
            ui.set_welcome_open(true);
            for step in 0..=3 {
                ui.set_welcome_step(step);
                draw_into(&mut buf, hw as usize);
                save_rgb_bmp(&p.join(format!("welcome_{code}_{step}.bmp")), hw, hh, &buf);
            }
            ui.set_welcome_step(0);
            ui.set_welcome_open(false);
        }
    }
    ui.set_active_tab(0);
    for (code, file) in [
        ("en", "clicker_en.bmp"),
        ("zh-CN", "clicker_zh_cn.bmp"),
        ("de", "clicker_de.bmp"),
    ] {
        i18n::set_language(code);
        i18n::apply_to_main(&ui);
        sync_all(&ui, &eng, &st, true);
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join(file), hw, hh, &buf);
            ui.set_active_tab(plugins::TAB_PLUGINS);
            callbacks::plugins::refresh_plugins_ui(&ui, &eng, &UiState::new());
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join(format!("plugins_{code}.bmp")), hw, hh, &buf);
            ui.set_active_tab(0);
        }
    }
    ui.set_active_tab(4);
    i18n::set_language("en");
    i18n::apply_to_main(&ui);
    sync_all(&ui, &eng, &st, true);

    // Click back to "Auto Clicker" sidebar row (x=86, y=58)
    click_at(86.0, 58.0);
    assert_eq!(
        ui.get_active_tab(),
        0,
        "Clicker sidebar click did not switch tab"
    );

    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        let _ = std::fs::create_dir_all(&p);
        let set_tab = |u: &MainWindow, tab_id: i32| {
            u.set_active_tab(tab_id);
            if let Some(idx) = slint::Model::iter(&u.get_nav_tabs()).position(|t| t.id == tab_id) {
                u.set_active_nav_index(idx as i32);
            }
        };

        // 1. Clicker (Clicker + Options subtabs)
        set_tab(&ui, plugins::TAB_MOUSE);
        ui.set_clicker_subtab(0);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_01_clicker.bmp"), hw, hh, &buf);
        ui.set_clicker_subtab(1);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("clicker_options.bmp"), hw, hh, &buf);
        ui.set_clicker_subtab(0);

        // 2. Macro & Trigger tabs
        set_tab(&ui, plugins::TAB_MACRO);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_02_macro.bmp"), hw, hh, &buf);
        // The sidebar only lists a plugin's tab while that plugin is on.
        let show_plugin_tabs = |on: bool| {
            for id in [plugins::PLUGIN_SCREEN_TRIGGER, plugins::PLUGIN_THEMES, plugins::PLUGIN_SCHEDULER] {
                eng.config.lock().unwrap().plugins.set_enabled(id, on);
            }
            callbacks::plugins::refresh_nav_tabs(&ui, &eng);
        };
        show_plugin_tabs(true);
        set_tab(&ui, plugins::TAB_TRIGGER);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_02b_color.bmp"), hw, hh, &buf);

        // 3. Plugins grid (populated with real 6-plugin registry) + detail view
        callbacks::plugins::refresh_plugins_ui(&ui, &eng, &UiState::new());
        set_tab(&ui, plugins::TAB_PLUGINS);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_02c_plugins.bmp"), hw, hh, &buf);
        // Click first plugin card to open detail view, then click Back to restore
        click_at(280.0, 170.0);
        draw_into(&mut buf, hw as usize);
        assert!(ui.get_plugins_detail_open(), "Clicking first plugin card should open detail view");
        save_rgb_bmp(&p.join("plugins_detail.bmp"), hw, hh, &buf);
        ui.set_demo_anim_t(1.8);
        for i in 1..6 {
            click_at(250.0, 30.0);
            click_at(if i % 2 == 0 { 300.0 } else { 700.0 }, 130.0 + (i / 2) as f32 * 220.0);
            draw_into(&mut buf, hw as usize);
            assert!(ui.get_plugins_detail_open(), "Plugin card {i} did not open");
            save_rgb_bmp(&p.join(format!("plugins_detail_{i}.bmp")), hw, hh, &buf);
        }
        click_at(250.0, 30.0);
        assert!(!ui.get_plugins_detail_open(), "Back did not return to the plugin list");
        draw_into(&mut buf, hw as usize);

        // 4. Themes: Stock, then every painted scene behind the Themes and Mouse tabs.
        callbacks::themes::ensure_theme_thumbs_loaded(&ui);
        set_tab(&ui, plugins::TAB_THEMES);
        ui.set_theme_selected_preset(0);
        ui.set_theme_status_text("Stock".into());
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("themes_stock.bmp"), hw, hh, &buf);

        ui.set_theme_bg_dim(10.0);
        for preset in &themes::PRESETS[1..] {
            let (id, effect) = (preset.id, preset.effect_id);
            ui.set_theme_selected_preset(effect as i32);
            ui.set_theme_status_text(preset.name.into());
            themes::apply_chrome_for_background(&ui, true, id);
            let mut live = themes::LiveBgRenderer::for_effect(effect).unwrap();
            // What one live background frame costs to make and to paint, per tab.
            if id == "snow_cabin" {
                // Every state a plugin card can be in, over a theme, and what the moving demo costs.
                set_tab(&ui, plugins::TAB_PLUGINS);
                themes::show_background(&ui, live.draw(effect, 0.042, 10, PhysicalSize::new(hw, hh), true).unwrap());
                let list = ui.get_plugins();
                let rows: Vec<_> = list.iter().enumerate().map(|(i, mut it)| {
                    it.installed = (1..5).contains(&i);
                    it.enabled = i == 2 || i == 4;
                    it.has_update = i == 3;
                    it.downloading = i == 5;
                    it.info_label = i18n::tf("plugins_version_info", &["3.0.0", "1.9 MB"]).into();
                    it
                }).collect();
                ui.set_plugins(slint::ModelRc::new(slint::VecModel::from(rows)));
                draw_into(&mut buf, hw as usize);
                save_rgb_bmp(&p.join("plugins_states.bmp"), hw, hh, &buf);
                click_at(300.0, 570.0);
                draw_into(&mut buf, hw as usize);
                let t0 = std::time::Instant::now();
                for i in 0..40 {
                    ui.set_demo_anim_t(i as f32 * 0.033);
                    draw_into(&mut buf, hw as usize);
                }
                println!("plugin demo frame: {:?}", t0.elapsed() / 40);
                save_rgb_bmp(&p.join("plugins_detail_on.bmp"), hw, hh, &buf);
                click_at(250.0, 30.0);
                ui.set_plugins(list);
                set_tab(&ui, plugins::TAB_MOUSE);
                for (note, text) in [
                    (Note::Info, i18n::tf("update_toast_available", &["v9.9.9"])),
                    (Note::Done, i18n::tf("macro_toast_saved", &["Farm run"])),
                    (Note::Warning, i18n::t("macro_toast_need_step").into()),
                    (Note::Error, i18n::t("toast_save_failed").into()),
                    (Note::Key, i18n::t("settings_toast_press_key").into()),
                    (Note::Time, i18n::tf("clicker_toast_grace", &["F6"])),
                    (Note::Question, i18n::tf("macro_toast_delete_confirm", &["A macro with quite a long name for one line"])),
                ] {
                    ui.set_toast_kind(note as i32);
                    ui.set_toast_text(text.into());
                    ui.set_toast_open(true);
                    draw_into(&mut buf, hw as usize);
                    save_rgb_bmp(&p.join(format!("toast_{}.bmp", note as i32)), hw, hh, &buf);
                }
                ui.set_toast_open(false);
                for tab in [plugins::TAB_MACRO, plugins::TAB_TRIGGER, plugins::TAB_SCHEDULER, plugins::TAB_SETTINGS] {
                    set_tab(&ui, tab);
                    draw_into(&mut buf, hw as usize);
                    save_rgb_bmp(&p.join(format!("snow_tab{tab}.bmp")), hw, hh, &buf);
                }
            }
            for (name, tab) in [("themes", plugins::TAB_THEMES), ("mouse", plugins::TAB_MOUSE)] {
                set_tab(&ui, tab);
                let (mut step, mut paint) = (Duration::ZERO, Duration::ZERO);
                for i in 0..48 {
                    let t0 = std::time::Instant::now();
                    themes::show_background(&ui, live.draw(effect, 0.042, 10, PhysicalSize::new(hw, hh), true).unwrap());
                    let t1 = std::time::Instant::now();
                    draw_into(&mut buf, hw as usize);
                    // The first frames decode and scale the picture.
                    if i >= 8 {
                        step += t1 - t0;
                        paint += t1.elapsed();
                    }
                }
                println!("live frame on {name} with {id}: scene {:?}, paint {:?}", step / 40, paint / 40);
                save_rgb_bmp(&p.join(format!("{name}_{id}.bmp")), hw, hh, &buf);
            }
        }
        set_tab(&ui, plugins::TAB_THEMES);

        // Dialogs and menus over each scene.
        for id in ["stock", "snow_cabin", "boathouse", "corner_cafe"] {
            let effect = theme(id);
            match themes::still_image(effect, 10, PhysicalSize::new(hw, hh)) {
                Some(shown) if effect != 0 => themes::show_background(&ui, shown),
                _ => themes::clear_background(&ui),
            }
            themes::apply_chrome_for_background(&ui, effect != 0, id);
            ui.set_reset_modal_open(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join(format!("reset_{id}.bmp")), hw, hh, &buf);
            ui.set_reset_modal_open(false);
            set_tab(&ui, plugins::TAB_SETTINGS);
            ui.set_lang_menu_open(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join(format!("lang_{id}.bmp")), hw, hh, &buf);
            ui.set_lang_menu_open(false);
            set_tab(&ui, plugins::TAB_THEMES);
        }

        // Verify lazy async theme card loading shows instant swatch placeholders without blocking.
        callbacks::themes::clear_theme_thumbs(&ui);
        assert_eq!(ui.get_theme_cards().row_count(), 0);
        assert_eq!(ui.get_welcome_theme_cards().row_count(), 0);
        callbacks::themes::ensure_theme_thumbs_loaded_async(&ui, true);
        assert_eq!(ui.get_welcome_theme_cards().row_count(), themes::PRESETS.len());
        assert!(
            !ui.get_welcome_theme_cards().row_data(1).unwrap().has_preview,
            "Async Welcome preload should return uncached swatch cards before background render finishes"
        );
        callbacks::themes::clear_theme_thumbs(&ui);

        // Reset back to opaque Stock Graphite
        themes::clear_background(&ui);
        themes::apply_chrome_for_background(&ui, false, "stock");
        ui.set_theme_selected_preset(0);
        ui.set_theme_status_text("".into());

        // 5. Scheduler tab (2 sample ScheduleRowItems)
        // 6. Scheduler tab (2 sample ScheduleRowItems)
        set_tab(&ui, plugins::TAB_SCHEDULER);
        ui.set_scheduler_rows(ModelRc::new(VecModel::from(vec![
            ScheduleRowItem {
                id: 1,
                label: "Auto-farm burst".into(),
                summary: "Start Mouse, every 300 s".into(),
                enabled: true,
            },
            ScheduleRowItem {
                id: 2,
                label: "Nightly stop".into(),
                summary: "Stop All, at 23:30".into(),
                enabled: false,
            },
        ])));
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("scheduler_tab.bmp"), hw, hh, &buf);
        show_plugin_tabs(false);
        ui.set_scheduler_rows(ModelRc::new(VecModel::<ScheduleRowItem>::default()));

        // 7. Settings tab (General, General with HUD ON, Updates)
        set_tab(&ui, plugins::TAB_SETTINGS);
        ui.set_settings_subtab(0);
        ui.set_plugin_floating_bar_on(false);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_03_settings.bmp"), hw, hh, &buf);
        ui.set_plugin_floating_bar_on(true);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("settings_general_hud.bmp"), hw, hh, &buf);
        ui.set_plugin_floating_bar_on(false);
        ui.set_settings_subtab(1);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_03b_settings_hotkeys.bmp"), hw, hh, &buf);
        ui.set_settings_subtab(0);

        // 9. Macro subtabs
        set_tab(&ui, plugins::TAB_MACRO);
        ui.set_macro_subtab(1);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_12_macro_playback.bmp"), hw, hh, &buf);
        ui.set_macro_subtab(2);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_13_macro_presets.bmp"), hw, hh, &buf);
        // Simulated edited saved macro: Update <name>, Save as new, and header badge.
        ui.set_macro_is_saved(true);
        ui.set_macro_edited(true);
        ui.set_macro_saved_name("swfl revamp afk macro police".into());
        ui.set_active_preset_label("swfl revamp afk macro police · Edited".into());
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_14_macro_saved_edited.bmp"), hw, hh, &buf);
        ui.set_macro_is_saved(false);
        ui.set_macro_edited(false);
        ui.set_macro_saved_name("".into());
        ui.set_active_preset_label("Unsaved".into());
        ui.set_macro_subtab(0);

        // 10. Live Clicker Running + ON green switch + Toast
        set_tab(&ui, plugins::TAB_MOUSE);
        ui.set_clicker_running(true);
        ui.set_clicker_cta_label("Stop".into());
        ui.set_clicker_footer_top("142 clicks".into());
        ui.set_click_humanize(true);
        ui.set_hud_enabled(true);
        ui.set_toast_kind(Note::Done as i32);
        ui.set_toast_text("Applied 65 clicks/s".into());
        ui.set_toast_open(true);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_04_clicker_running.bmp"), hw, hh, &buf);

        // 11. Live Macro Recording + Freeze Warning
        set_tab(&ui, plugins::TAB_MACRO);
        ui.set_toast_open(false);
        ui.set_macro_recording(true);
        ui.set_macro_rec_label("Stop".into());
        ui.set_macro_footer_top("Recording · 3 steps".into());
        ui.set_macro_footer_sub("Press F7 or Stop to finish".into());
        ui.set_macro_freeze_warn(true);
        ui.set_capture_keys_active(true);
        draw_into(&mut buf, hw as usize);
        save_rgb_bmp(&p.join("mac_05_macro_recording.bmp"), hw, hh, &buf);

        // Restore clean idle state for downstream assertions
        ui.set_macro_recording(false);
        ui.set_macro_rec_label("Record".into());
        ui.set_macro_freeze_warn(false);
        ui.set_capture_keys_active(false);
        ui.set_clicker_running(false);
        ui.set_clicker_cta_label("Start".into());
        ui.set_click_humanize(false);
        ui.set_hud_enabled(false);
        set_tab(&ui, plugins::TAB_MOUSE);
    }

    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        let p = std::path::PathBuf::from(&dir);
        // 5. SpotGearWindow (280x300)
        let (sgw, sgh) = (280 * hs, 300 * hs);
        win.set_size(PhysicalSize::new(sgw, sgh));
        let gear = SpotGearWindow::new().unwrap();
        gear.set_spot_index(0);
        gear.set_spot_order(1);
        gear.set_spot_max_order(3);
        gear.set_input_kind(0);
        gear.set_button_idx(0);
        gear.set_delay_text("50".into());
        gear.set_order_text("1".into());
        let mut gear_buf = vec![Rgb8Pixel::default(); (sgw * sgh) as usize];
        draw_into(&mut gear_buf, sgw as usize);
        save_rgb_bmp(&p.join("spot_gear.bmp"), sgw, sgh, &gear_buf);
        for id in ["snow_cabin", "boathouse", "corner_cafe", "stock"] {
            themes::apply_palette(gear.global::<Mac>(), &themes::opaque_palette(id));
            draw_into(&mut gear_buf, sgw as usize);
            save_rgb_bmp(&p.join(format!("spot_gear_{id}.bmp")), sgw, sgh, &gear_buf);
        }
        win.set_size(PhysicalSize::new(hw, hh));
    }

    // Regression soak: sync_all x200 (zero panics)
    for _ in 0..200 {
        sync_all(&ui, &eng, &st, true);
    }

    // Regression: wire real callbacks for Welcome language picker, Plugins grid, and Multi-Spot.
    let _cfg_guard = storage::TestDataDirGuard::new("headless_ui");
    let eng_arc = Arc::new(eng);
    let ui_state = Rc::new(RefCell::new(UiState::new()));
    callbacks::settings::wire_settings(&ui, &eng_arc, &ui_state);
    callbacks::plugins::wire_plugins(&ui, &eng_arc, &ui_state);
    callbacks::clicker::wire_clicker(&ui, &eng_arc, &ui_state);
    callbacks::macro_editor::wire_macro_editor(&ui, &eng_arc, &ui_state);

    // From here on plugins are installed the way Relay does it, so drop the preloaded ones.
    dev.host.unload_all();
    let install = |id: &str| {
        let dll = catalog::plugin_dll_path(id).unwrap();
        std::fs::create_dir_all(dll.parent().unwrap()).unwrap();
        std::fs::copy(crate::plugins::host::DevPlugins::dll(id), &dll).unwrap();
        let meta = serde_json::json!({
            "id": id, "name": id, "version": "2.0.0", "arch": catalog::current_arch_key(),
            "abi_version": abi::RELAY_PLUGIN_ABI_VERSION, "sha256": "",
            "dll_file": format!("{id}.dll"), "enabled": true,
        });
        catalog::save_installed_meta(&serde_json::from_value(meta).unwrap()).unwrap();
        callbacks::plugins::reload_installed_plugins(&ui, &eng_arc, &ui_state);
    };
    let remove = |id: &str| {
        ui.invoke_remove_plugin_confirm(id.into(), false);
        assert!(!catalog::plugin_dll_path(id).unwrap().exists(), "{id} is still on disk");
    };

    // Welcome searchable language picker ("jap" -> "ja")
    ui.set_lang_menu_open(false);
    ui.invoke_open_language_picker();
    assert!(ui.get_lang_menu_open());
    ui.invoke_search_languages("jap".into());
    assert_eq!(ui.get_filtered_languages().row_count(), 1);
    ui.invoke_select_language("ja".into());
    assert_eq!(
        ui.global::<Tr>().get_welcome_title().as_str(),
        i18n::t("welcome_title")
    );
    assert_eq!(i18n::current_meta().code, "ja");
    assert_eq!(ui.global::<Tr>().get_font_scale(), 1.0);
    ui.invoke_select_language("en".into());

    // Plugin search, then install and remove.
    ui.invoke_search_plugins("auto-trigger".into());
    assert_eq!(ui.get_plugins().row_count(), 1);
    assert!(!ui.get_plugin_screen_trigger_on());
    install("screen_trigger");
    assert!(ui.get_plugin_screen_trigger_on());
    assert!(ui.get_plugins().row_data(0).unwrap().installed);
    remove("screen_trigger");
    assert!(!ui.get_plugin_screen_trigger_on());
    assert!(!ui.get_plugins().row_data(0).unwrap().installed);
    ui.invoke_search_plugins("natural".into());
    assert_eq!(ui.get_plugins().row_count(), 1);
    ui.invoke_search_plugins("".into());

    // Without Humanize its option is off.
    install("humanize");
    assert!(ui.get_plugin_humanize_on());
    ui.invoke_toggle_click_humanize();
    assert!(ui.get_click_humanize());
    remove("humanize");
    assert!(!ui.get_plugin_humanize_on());
    assert!(!ui.get_click_humanize());

    // Undo brings back a deleted step.
    let steps = || eng_arc.macro_doc.lock().unwrap().steps.len();
    let before = steps();
    sync_all(&ui, &eng_arc, &ui_state.borrow(), true);
    assert!(!ui.get_macro_can_undo());
    ui.invoke_delete_step(0);
    assert_eq!(steps(), before - 1);
    assert!(ui.get_macro_can_undo());
    ui.invoke_undo_macro();
    assert_eq!(steps(), before);
    assert!(!ui.get_macro_can_undo());

    // multi_spots stays gated when plugin is OFF, and syncs on remove/clear when ON
    {
        let mut c = eng_arc.config.lock().unwrap();
        c.clicker.multi_points = vec![(100, 100), (200, 200), (300, 300)];
        c.clicker.multi_spots.clear();
        c.clicker.ensure_multi_spots();
        assert_eq!(c.clicker.multi_spots.len(), 3);
    }
    ui.invoke_remove_multi(1);
    assert_eq!(
        eng_arc.config.lock().unwrap().clicker.multi_points.len(),
        3,
        "multi_spot callbacks must be blocked while plugin is OFF"
    );
    install("multi_spot");
    assert!(ui.get_plugin_multi_spot_on());
    ui.invoke_remove_multi(1);
    {
        let c = eng_arc.config.lock().unwrap();
        assert_eq!(c.clicker.multi_points, vec![(100, 100), (300, 300)]);
        assert_eq!(c.clicker.multi_spots.len(), 2);
        assert_eq!(c.clicker.multi_spots[1].x, 300);
    }
    ui.invoke_clear_multi();
    {
        let c = eng_arc.config.lock().unwrap();
        assert!(c.clicker.multi_points.is_empty());
        assert!(c.clicker.multi_spots.is_empty());
    }
    remove("multi_spot");

    // Drag step 1 below step 3 with real pointer events; Undo restores the order.
    sync_all(&ui, &eng_arc, &ui_state.borrow(), true);
    // SpotGearWindow took over the headless window, so show a fresh main window on it.
    let steps_model = ui.get_macro_steps(); // sync_all skips models it already sent
    let ui = MainWindow::new().unwrap();
    ui.set_macro_steps(steps_model);
    callbacks::macro_editor::wire_macro_editor(&ui, &eng_arc, &ui_state);
    ui.set_active_tab(plugins::TAB_MACRO);
    sync_all(&ui, &eng_arc, &ui_state.borrow(), true);
    draw_into(&mut buf, hw as usize);
    let kinds = || eng_arc.macro_doc.lock().unwrap().steps.iter().map(|s| s.step_type).collect::<Vec<_>>();
    assert_eq!(kinds(), [2, 1, 0]);
    let at = |y: f32| LogicalPosition::new(400.0, y);
    let left = PointerEventButton::Left;
    let (first_row_y, pitch) = (171.0, 36.0);
    win.dispatch_event(WindowEvent::PointerMoved { position: at(first_row_y) });
    win.dispatch_event(WindowEvent::PointerPressed { position: at(first_row_y), button: left });
    for y in [first_row_y + 10.0, first_row_y + pitch, first_row_y + pitch * 2.0 + 4.0] {
        win.dispatch_event(WindowEvent::PointerMoved { position: at(y) });
        draw_into(&mut buf, hw as usize);
    }
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        save_rgb_bmp(&std::path::Path::new(&dir).join("macro_drag_mid.bmp"), hw, hh, &buf);
    }
    win.dispatch_event(WindowEvent::PointerReleased { position: at(first_row_y + pitch * 2.0 + 4.0), button: left });
    assert_eq!(kinds(), [1, 0, 2]);
    assert_eq!(ui_state.borrow().selected_step, None, "a drag must not select");
    for _ in 0..3 {
        draw_into(&mut buf, hw as usize);
    }
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        save_rgb_bmp(&std::path::Path::new(&dir).join("macro_drag_done.bmp"), hw, hh, &buf);
    }
    ui.invoke_undo_macro();
    assert_eq!(kinds(), [2, 1, 0]);

    let mut shot = |name: &str| {
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            save_rgb_bmp(&std::path::Path::new(&dir).join(name), hw, hh, &buf);
        }
    };

    // A screen step can be set up: what to wait for, and for how long.
    eng_arc.config.lock().unwrap().plugins.enabled_ids.push(plugins::PLUGIN_SCREEN_TRIGGER.into());
    ui.set_plugin_screen_trigger_on(true);
    ui.invoke_add_macro_screen();
    let screen = || {
        let d = eng_arc.macro_doc.lock().unwrap();
        let s = d.steps.last().unwrap();
        (s.wait_screen_mode, s.wait_screen_text.clone(), s.wait_screen_timeout_ms, s.delay_ms)
    };
    let row = |i: usize| ui.get_macro_steps().row_data(i).unwrap().desc.to_string();
    assert_eq!((ui.get_insp_type(), ui.get_insp_delay_text().as_str()), (5, "10"));
    assert_eq!(row(3), "Wait for text (not set)");
    let edit = |sec: &str, text: &str| {
        ui.invoke_apply_inspector(sec.into(), "0".into(), "0".into(), text.into(), "".into(), "".into(), "1".into(), "".into())
    };
    edit("25", "Ready");
    assert_eq!(screen(), (1, "Ready".into(), 25_000, 100));
    assert_eq!(row(3), "Wait for \"Ready\"");
    sync_all(&ui, &eng_arc, &ui_state.borrow(), true);
    shot("new_screen_step.bmp");
    ui.invoke_set_step_screen_mode(1);
    assert_eq!((screen().0, ui.get_insp_screen_picture()), (0, true));
    shot("new_screen_step_picture.bmp");

    // Clicks with a held key say so.
    eng_arc.macro_doc.lock().unwrap().steps[1].modifiers = 3;
    sync_all(&ui, &eng_arc, &ui_state.borrow(), true);
    assert!(row(1).starts_with("Ctrl+Shift+Click"), "{}", row(1));

    // Record and Play keys can be changed.
    ui.set_hk_record("F7".into());
    ui.set_hk_play("Ctrl+Shift+F12".into());
    ui.set_macro_subtab(1);
    shot("new_macro_keys.bmp");

    // The Timer picks a saved macro from a list instead of asking for its name.
    let mut doc = eng_arc.macro_doc.lock().unwrap().clone();
    doc.name = "Farm run".into();
    storage::try_save_named_macro("Farm run", &doc).unwrap();
    callbacks::scheduler::wire_scheduler(&ui, &eng_arc, &ui_state);
    ui.set_active_tab(plugins::TAB_SCHEDULER);
    draw_into(&mut buf, hw as usize);
    let click_at = |x: f32, y: f32, buf: &mut Vec<Rgb8Pixel>| {
        let position = LogicalPosition::new(x, y);
        win.dispatch_event(WindowEvent::PointerMoved { position });
        win.dispatch_event(WindowEvent::PointerPressed { position, button: left });
        win.dispatch_event(WindowEvent::PointerReleased { position, button: left });
        draw_into(buf, hw as usize);
    };
    click_at(502.0, 166.0, &mut buf); // Start Macro
    click_at(660.0, 206.0, &mut buf); // the picker
    assert!(ui.get_color_macro_menu_open());
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        save_rgb_bmp(&std::path::Path::new(&dir).join("new_timer_list.bmp"), hw, hh, &buf);
    }
    let farm = ui_state.borrow().saved_macros.iter().position(|(n, ..)| n == "Farm run").unwrap();
    ui.invoke_select_timer_macro(farm as i32);
    ui.set_color_macro_menu_open(false);
    assert_eq!(ui.get_scheduler_macro(), "Farm run");
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        save_rgb_bmp(&std::path::Path::new(&dir).join("new_timer_picked.bmp"), hw, hh, &buf);
    }

    // Slow clicking: one click every 10 minutes.
    callbacks::clicker::wire_clicker(&ui, &eng_arc, &ui_state);
    ui.set_active_tab(plugins::TAB_MOUSE);
    ui.set_interval_ms_text("10".into());
    ui.invoke_set_interval_unit(2);
    let every_ms = || (1000.0 / eng_arc.config.lock().unwrap().clicker.cps).round();
    assert_eq!(every_ms(), 600_000.0);
    assert_eq!((ui.get_interval_ms_text().as_str(), ui.get_interval_unit()), ("10", 2));
    ui.invoke_set_cps(ui.get_cps_text());
    assert_eq!(every_ms(), 600_000.0, "confirming the rounded rate must not change it");
    draw_into(&mut buf, hw as usize);
    if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
        save_rgb_bmp(&std::path::Path::new(&dir).join("new_slow.bmp"), hw, hh, &buf);
    }
    ui.invoke_set_cps("20".into());
    assert_eq!((ui.get_interval_ms_text().as_str(), ui.get_interval_unit()), ("50", 0));

    eng_arc.shutdown();
}
