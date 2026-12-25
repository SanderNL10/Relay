    use super::*;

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

        let win = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        // RELAY_HEADLESS_SCALE=2 renders crisp 2x screenshots (trailer/README); layout stays 760x672 logical.
        let hs: u32 = std::env::var("RELAY_HEADLESS_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let (hw, hh) = (760 * hs, 672 * hs);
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
        let ui = MainWindow::new().unwrap();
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
        let win_picker_opens = Arc::new(AtomicUsize::new(0));
        let win_selected = Arc::new(std::sync::Mutex::new(None::<i32>));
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
            let wp = win_picker_opens.clone();
            ui.on_open_window_picker(move || {
                wp.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let ws = win_selected.clone();
            ui.on_select_target_window(move |idx| {
                *ws.lock().unwrap() = Some(idx);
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

        // Click custom topbar minimize (x=698, y=16) and close (x=738, y=16)
        click_at(698.0, 16.0);
        assert_eq!(
            win_minimizes.load(Ordering::Relaxed),
            1,
            "Topbar minimize click did not fire"
        );
        click_at(738.0, 16.0);
        assert_eq!(
            win_closes.load(Ordering::Relaxed),
            1,
            "Topbar close click did not fire"
        );

        // Click "Start [F6]" primary CTA in bottom-right footer (x=670, y=644)
        click_at(670.0, 644.0);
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

        // Click "Color" sidebar row (x=86, y=138)
        click_at(86.0, 138.0);
        assert_eq!(
            ui.get_active_tab(),
            2,
            "Color sidebar click did not switch tab"
        );
        draw_into(&mut buf, hw as usize);

        // Click "Settings" sidebar row (x=86, y=218 — shifted by Plugins row at y=178)
        click_at(86.0, 218.0);
        assert_eq!(
            ui.get_active_tab(),
            4,
            "Settings sidebar click did not switch tab"
        );
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("settings_general_check.bmp"), hw, hh, &buf);
        }

        // Verify searchable Language dropdown with flag icons in Settings -> General
        // Click Target window button (after 44px Language card, y ≈ 496)
        assert_eq!(ui.get_settings_subtab(), 0);
        let (tx, item_y) = (470.0f32, 567.0f32);
        click_at(tx, 496.0);
        assert_eq!(
            win_picker_opens.load(Ordering::Relaxed),
            1,
            "Target window picker click did not fire"
        );

        // Open Target window dropdown with mock windows, render, and click first window item
        ui.set_open_windows(ModelRc::new(VecModel::from(vec![
            WindowItem {
                title: "Roblox".into(),
                active: false,
            },
            WindowItem {
                title: "Minecraft".into(),
                active: false,
            },
        ])));
        ui.set_win_menu_open(true);
        draw_into(&mut buf, hw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_08_win_dropdown.bmp"), hw, hh, &buf);
        }
        click_at(tx, item_y);
        assert_eq!(
            *win_selected.lock().unwrap(),
            Some(0),
            "Target window dropdown item click did not fire"
        );
        assert!(
            !ui.get_win_menu_open(),
            "Target window dropdown did not close after selection"
        );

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
        ui.set_update_latest_tag("v2.4.0".into());
        ui.set_update_btn_label("Click to update (v2.4.0)".into());
        ui.set_update_status_text("v2.4.0 is out".into());
        ui.set_settings_subtab(2);
        draw_into(&mut buf, hw as usize);
        click_at(280.0, 204.0);
        assert_eq!(
            update_actions.load(Ordering::Relaxed),
            1,
            "Update button click did not fire"
        );
        click_at(700.0, 588.0);
        assert_eq!(
            update_notify_toggles.load(Ordering::Relaxed),
            1,
            "Update notify switch click did not fire"
        );
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_09_settings_updates.bmp"), hw, hh, &buf);

            // Render What's New modal in Advanced mode
            ui.set_changelog_detail_mode(1);
            sync_update_ui(&ui, &st);
            ui.set_whats_new_open(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_11_whats_new_modal.bmp"), hw, hh, &buf);
            ui.set_whats_new_open(false);
            ui.set_changelog_detail_mode(0);
            sync_update_ui(&ui, &st);
        }
        ui.set_settings_subtab(0);
        ui.set_update_available(false);

        // Floating Bar widget toggles live in Settings -> General (subtab 0).
        ui.set_active_tab(4);
        ui.set_settings_subtab(0);
        draw_into(&mut buf, hw as usize);
        click_at(230.0, 304.0);
        assert_eq!(
            hud_widget_toggles.load(Ordering::Relaxed),
            1,
            "Floating bar widget toggle did not fire"
        );

        // Real pointer click on Language combobox (x=560, y=170)
        click_at(560.0, 170.0);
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
        click_at(560.0, 212.0);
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

            // 1. Idle tabs
            for (tab, name) in [
                (0, "mac_01_clicker.bmp"),
                (1, "mac_02_macro.bmp"),
                (2, "mac_02b_color.bmp"),
                (3, "mac_02c_plugins.bmp"),
            ] {
                ui.set_active_tab(tab);
                draw_into(&mut buf, hw as usize);
                save_rgb_bmp(&p.join(name), hw, hh, &buf);
            }
            ui.set_active_tab(4);
            ui.set_settings_subtab(0);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_03_settings.bmp"), hw, hh, &buf);
            ui.set_settings_subtab(1);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_03b_settings_hotkeys.bmp"), hw, hh, &buf);
            ui.set_settings_subtab(0);
            ui.set_active_tab(1);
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

            // 2. Live Clicker Running + ON green switch + Toast
            ui.set_active_tab(0);
            ui.set_clicker_running(true);
            ui.set_clicker_cta_label("Stop".into());
            ui.set_clicker_footer_top("142 clicks, 49.8/s".into());
            ui.set_clicker_footer_sub("Clicking · Left click · 10.0/s · 2 spots".into());
            ui.set_click_humanize(true);
            ui.set_hud_enabled(true);
            ui.set_toast_text("Applied 65 clicks/s".into());
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_04_clicker_running.bmp"), hw, hh, &buf);

            // 3. Live Macro Recording + Freeze Warning
            ui.set_active_tab(1);
            ui.set_toast_text("".into());
            ui.set_macro_recording(true);
            ui.set_macro_rec_label("Stop".into());
            ui.set_macro_footer_top("Recording · 3 steps".into());
            ui.set_macro_footer_sub("Press F7 or Stop to finish".into());
            ui.set_macro_freeze_warn(true);
            ui.set_capture_keys_active(true);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_05_macro_recording.bmp"), hw, hh, &buf);
        }

        // 4. FloatingBarWindow: always test click, drag_delta, and drag_end headless
        let bw = types::HudConfig::default().bar_width() as u32;
        win.set_size(PhysicalSize::new(bw, 44));
        let bar = FloatingBarWindow::new().unwrap();
        bar.set_bar_width(bw as f32);
        let bar_clicks = Arc::new(AtomicUsize::new(0));
        let bar_drag_sum = Arc::new(std::sync::Mutex::new((0.0f32, 0.0f32)));
        let bar_drag_ends = Arc::new(AtomicUsize::new(0));
        {
            let bc = bar_clicks.clone();
            bar.on_toggle_clicker(move || {
                bc.fetch_add(1, Ordering::Relaxed);
            });
        }
        {
            let bd = bar_drag_sum.clone();
            bar.on_drag_delta(move |dx, dy| {
                let mut g = bd.lock().unwrap();
                g.0 += dx;
                g.1 += dy;
            });
        }
        {
            let be = bar_drag_ends.clone();
            bar.on_drag_end(move || {
                be.fetch_add(1, Ordering::Relaxed);
            });
        }
        let mut bar_buf = vec![Rgb8Pixel::default(); (bw * 44) as usize];

        bar.set_metrics_text("11 clicks, 0.0/s".into());
        draw_into(&mut bar_buf, bw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_06_bar_idle.bmp"), bw, 44, &bar_buf);
        }

        // Drag FloatingBar grip from (12, 22) to (52, 34) and verify delta + drag_end
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(12.0, 22.0),
        });
        win.dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(12.0, 22.0),
            button: PointerEventButton::Left,
        });
        win.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(52.0, 34.0),
        });
        win.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(52.0, 34.0),
            button: PointerEventButton::Left,
        });
        {
            let (dx, dy) = *bar_drag_sum.lock().unwrap();
            assert!(
                (dx - 40.0).abs() < 1.0 && (dy - 12.0).abs() < 1.0,
                "FloatingBar drag delta mismatch: ({dx}, {dy})"
            );
        }
        assert_eq!(
            bar_drag_ends.load(Ordering::Relaxed),
            1,
            "FloatingBar drag_end did not fire"
        );

        click_at(260.0, 22.0);
        assert_eq!(
            bar_clicks.load(Ordering::Relaxed),
            1,
            "FloatingBar Start click did not fire"
        );

        bar.set_status_kind(1);
        bar.set_is_running(true);
        bar.set_metrics_text("142 clicks, 49.8/s".into());
        draw_into(&mut bar_buf, bw as usize);
        if let Ok(dir) = std::env::var("RELAY_HEADLESS_OUT") {
            let p = std::path::PathBuf::from(&dir);
            let _ = std::fs::create_dir_all(&p);
            save_rgb_bmp(&p.join("mac_07_bar_running.bmp"), bw, 44, &bar_buf);
        }
        eng.shutdown();
    }
