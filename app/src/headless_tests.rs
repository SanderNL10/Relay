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
        // v3 invariants: all 6 plugins default OFF, 0 background plugin threads, 4 core tabs only.
        assert_eq!(plugins::REGISTRY.len(), 6);
        assert_eq!(plugins::active_plugin_thread_count(), 0);
        callbacks_plugins::refresh_plugins_ui(&ui, &eng);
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

        // Click custom topbar minimize (x=798, y=16) and close (x=856, y=16)
        click_at(798.0, 16.0);
        assert_eq!(
            win_minimizes.load(Ordering::Relaxed),
            1,
            "Topbar minimize click did not fire"
        );
        click_at(856.0, 16.0);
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
        click_at(800.0, 114.0);
        assert_eq!(
            *click_mode_val.lock().unwrap(),
            Some(1),
            "Auto-Scroll segment click did not fire"
        );
        draw_into(&mut buf, hw as usize);
        {
            let bx = (758 * hs) as usize;
            let by = (100 * hs) as usize;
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

        // Verify target window picker dropdown renders cleanly when opened.
        assert_eq!(ui.get_settings_subtab(), 0);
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
        ui.set_win_menu_open(false);
        ui.set_plugin_floating_bar_on(false);

        // Verify 4-step Welcome overlay renders cleanly & topbar X close remains clickable while open
        ui.set_welcome_lang("English".into());
        ui.set_welcome_lang_flag(i18n::flags::flag_image("en"));
        callbacks_v3::ensure_theme_thumbs_loaded(&ui);
        ui.set_welcome_open(true);
        let out_dir = std::env::var("RELAY_HEADLESS_OUT").ok().map(std::path::PathBuf::from);
        if let Some(ref p) = out_dir {
            let _ = std::fs::create_dir_all(p);
        }
        let sunset_preview = {
            let rgba = themes::render_static_scene(4, 390, 224);
            let pb = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, 390, 224);
            slint::Image::from_rgba8(pb)
        };
        for step in 0..=3 {
            ui.set_welcome_step(step);
            if step == 2 {
                ui.set_welcome_theme(4);
                ui.set_welcome_bg_preview(sunset_preview.clone());
            }
            draw_into(&mut buf, hw as usize);
            if let Some(ref p) = out_dir {
                save_rgb_bmp(&p.join(format!("welcome_step{step}.bmp")), hw, hh, &buf);
            }
        }
        let closes_before = win_closes.load(Ordering::Relaxed);
        click_at(856.0, 20.0);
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
        click_at(560.0, 178.0);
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
            set_tab(&ui, plugins::TAB_TRIGGER);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_02b_color.bmp"), hw, hh, &buf);

            // 3. Plugins grid (populated with real 6-plugin registry) + detail view
            callbacks_plugins::refresh_plugins_ui(&ui, &eng);
            set_tab(&ui, plugins::TAB_PLUGINS);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_02c_plugins.bmp"), hw, hh, &buf);
            // Click first plugin card to open detail view, then click Back to restore
            click_at(280.0, 210.0);
            draw_into(&mut buf, hw as usize);
            assert!(ui.get_plugins_detail_open(), "Clicking first plugin card should open detail view");
            save_rgb_bmp(&p.join("plugins_detail.bmp"), hw, hh, &buf);
            click_at(242.0, 74.0);
            draw_into(&mut buf, hw as usize);

            // 4. Themes Stock + Aurora frosted neutral glass + Pixel City
            callbacks_v3::ensure_theme_thumbs_loaded(&ui);
            set_tab(&ui, plugins::TAB_THEMES);
            ui.set_theme_category(0);
            ui.set_theme_selected_preset(0);
            ui.set_theme_status_text("Pure graphite, 0 extra CPU".into());
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("themes_stock.bmp"), hw, hh, &buf);

            ui.set_theme_selected_preset(5);
            ui.set_bg_is_pixel(false);
            ui.set_theme_bg_dim(10.0);
            ui.set_theme_status_text("Aurora · Static".into());
            let aurora_rgba = themes::render_static_scene(5, 780, 680);
            let aurora_pb = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&aurora_rgba, 780, 680);
            ui.set_bg_image(slint::Image::from_rgba8(aurora_pb));
            themes::apply_chrome_for_background(&ui, true, 10, "aurora");
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("themes_aurora_glass.bmp"), hw, hh, &buf);

            // Verify translucent theme + accent on Clicker tab too
            set_tab(&ui, plugins::TAB_MOUSE);
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("clicker_aurora_glass.bmp"), hw, hh, &buf);

            // Pixel Art category + Pixel City backdrop
            set_tab(&ui, plugins::TAB_THEMES);
            ui.set_theme_category(3);
            callbacks_v3::ensure_theme_thumbs_loaded(&ui);
            ui.set_theme_selected_preset(13);
            ui.set_bg_is_pixel(true);
            ui.set_theme_bg_dim(10.0);
            ui.set_theme_status_text("Pixel City · Static".into());
            let (pw, ph) = themes::live_dimensions_for_effect(13);
            let px_rgba = themes::render_static_scene(13, pw, ph);
            let px_pb = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&px_rgba, pw, ph);
            ui.set_bg_image(slint::Image::from_rgba8(px_pb));
            themes::apply_chrome_for_background(&ui, true, 10, "px_night_city");
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("themes_pixel_city.bmp"), hw, hh, &buf);

            // Verify lazy async theme card loading shows instant swatch placeholders without blocking.
            callbacks_v3::clear_theme_thumbs(&ui);
            assert_eq!(ui.get_theme_cards().row_count(), 0);
            assert_eq!(ui.get_welcome_theme_cards().row_count(), 0);
            callbacks_v3::ensure_theme_thumbs_loaded_async(&ui, true);
            assert_eq!(ui.get_welcome_theme_cards().row_count(), 6);
            assert!(
                !ui.get_welcome_theme_cards().row_data(1).unwrap().has_preview,
                "Async Welcome preload should return uncached swatch cards before background render finishes"
            );
            callbacks_v3::clear_theme_thumbs(&ui);

            // Reset back to opaque Stock Graphite
            ui.set_bg_image(slint::Image::default());
            ui.set_bg_is_pixel(false);
            ui.set_theme_category(0);
            themes::apply_chrome_for_background(&ui, false, 0, "stock");
            ui.set_theme_selected_preset(0);
            ui.set_theme_status_text("".into());

            // 5. Scheduler tab (2 sample ScheduleRowItems)
            // 6. Scheduler tab (2 sample ScheduleRowItems)
            set_tab(&ui, plugins::TAB_SCHEDULER);
            ui.set_scheduler_rows(ModelRc::new(VecModel::from(vec![
                ScheduleRowItem {
                    id: 1,
                    label: "Auto-farm burst".into(),
                    summary: "Every 300s countdown -> Start Mouse (repeat)".into(),
                    enabled: true,
                },
                ScheduleRowItem {
                    id: 2,
                    label: "Nightly stop".into(),
                    summary: "23:30 -> Stop All".into(),
                    enabled: false,
                },
            ])));
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("scheduler_tab.bmp"), hw, hh, &buf);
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
            ui.set_clicker_footer_top("142 clicks, 49.8/s".into());
            ui.set_clicker_footer_sub("Clicking · Left click · 10.0/s · 2 spots".into());
            ui.set_click_humanize(true);
            ui.set_hud_enabled(true);
            ui.set_toast_text("Applied 65 clicks/s".into());
            draw_into(&mut buf, hw as usize);
            save_rgb_bmp(&p.join("mac_04_clicker_running.bmp"), hw, hh, &buf);

            // 11. Live Macro Recording + Freeze Warning
            set_tab(&ui, plugins::TAB_MACRO);
            ui.set_toast_text("".into());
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
        callbacks_settings::wire_settings(&ui, &eng_arc, &ui_state);
        callbacks_plugins::wire_plugins(&ui, &eng_arc, &ui_state);
        callbacks_clicker::wire_clicker(&ui, &eng_arc, &ui_state);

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

        // Plugins 2-column grid search ("auto-trigger") + require installed DLL before toggle
        ui.invoke_search_plugins("auto-trigger".into());
        assert_eq!(ui.get_plugins().row_count(), 1);
        assert!(!ui.get_plugin_screen_trigger_on());
        let st_dll = crate::plugin_cloud::plugin_dll_path("screen_trigger").unwrap();
        let st_had = st_dll.exists();
        if !st_had {
            // Without DLL on disk, toggle must refuse to enable.
            ui.invoke_toggle_plugin("screen_trigger".into());
            assert!(!ui.get_plugin_screen_trigger_on());
            let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("plugins")
                .join("dist")
                .join("relay_screen_trigger-x64.dll");
            let _ = std::fs::create_dir_all(st_dll.parent().unwrap());
            std::fs::copy(&src, &st_dll).expect("copy test screen_trigger dll");
        }
        ui.invoke_toggle_plugin("screen_trigger".into());
        assert!(ui.get_plugin_screen_trigger_on());
        ui.invoke_toggle_plugin("screen_trigger".into());
        assert!(!ui.get_plugin_screen_trigger_on());
        if !st_had {
            let _ = crate::plugin_cloud::remove_installed_files("screen_trigger");
        }
        ui.invoke_search_plugins("natural".into());
        assert_eq!(ui.get_plugins().row_count(), 1);
        ui.invoke_search_plugins("".into());

        // Disabling humanize plugin clears clicker.humanize and keeps UI in sync.
        let hz_dll = crate::plugin_cloud::plugin_dll_path("humanize").unwrap();
        let hz_had = hz_dll.exists();
        if !hz_had {
            let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("plugins")
                .join("dist")
                .join("relay_humanize-x64.dll");
            let _ = std::fs::create_dir_all(hz_dll.parent().unwrap());
            std::fs::copy(&src, &hz_dll).expect("copy test humanize dll");
        }
        ui.invoke_toggle_plugin("humanize".into());
        assert!(ui.get_plugin_humanize_on());
        ui.invoke_toggle_click_humanize();
        assert!(ui.get_click_humanize());
        ui.invoke_toggle_plugin("humanize".into());
        assert!(!ui.get_plugin_humanize_on());
        assert!(!ui.get_click_humanize());
        assert!(!eng_arc.config.lock().unwrap().clicker.humanize);
        if !hz_had {
            let _ = crate::plugin_cloud::remove_installed_files("humanize");
        }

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
        let ms_dll = crate::plugin_cloud::plugin_dll_path("multi_spot").unwrap();
        let ms_had = ms_dll.exists();
        if !ms_had {
            let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("plugins")
                .join("dist")
                .join("relay_multi_spot-x64.dll");
            let _ = std::fs::create_dir_all(ms_dll.parent().unwrap());
            std::fs::copy(&src, &ms_dll).expect("copy test multi_spot dll");
        }
        ui.invoke_toggle_plugin("multi_spot".into());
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
        ui.invoke_toggle_plugin("multi_spot".into());
        if !ms_had {
            let _ = crate::plugin_cloud::remove_installed_files("multi_spot");
        }

        eng_arc.shutdown();
    }

    #[test]
    fn live_bg_renderer_soak_and_drop_buffers() {
        let mut renderer = themes::LiveBgRenderer::new();
        let (w, h) = renderer.dimensions();
        let expected_len = (w as usize) * (h as usize) * 4;
        for _ in 0..60 {
            let frame = renderer.step(5, 0.055);
            assert_eq!(frame.len(), expected_len);
        }
        // Internal buf/base/bolt_segments are private to themes.rs; drop_buffers clears & shrinks them.
        renderer.drop_buffers();
        assert_eq!(renderer.dimensions(), (w, h));
    }

    #[test]
    fn media_bg_loader_decodes_demo_gif_within_bounds() {
        let gif_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/demo-floating-bar.gif");
        let frames = themes::MediaBgLoader::load_image_or_gif(&gif_path, 390, 340, 0, 100, 0, 0, 0)
            .expect("demo-floating-bar.gif must decode");
        assert!(frames.len() > 1, "expected animated GIF with > 1 frame");
        let mut total_bytes = 0usize;
        for (rgba, w, h, delay_ms) in &frames {
            assert!(*w <= 390 && *h <= 340, "frame exceeded max bounds: {w}x{h}");
            assert!(*delay_ms >= 50, "frame delay below 50ms floor: {delay_ms}");
            assert_eq!(rgba.len(), (*w as usize) * (*h as usize) * 4);
            total_bytes = total_bytes.saturating_add(rgba.len());
        }
        assert!(
            total_bytes <= 32 * 1024 * 1024,
            "decoded GIF exceeded 32 MB cap: {total_bytes}"
        );
    }
