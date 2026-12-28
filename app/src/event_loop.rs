use crate::engine::lock_or_recover;
use crate::*;

pub(crate) fn is_cancel_key(vk: u32, mods: u32) -> bool {
    vk == 0x1B && mods == 0
}

pub(crate) fn detect_monitor_hz() -> u32 {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
    let mut dm: DEVMODEW = unsafe { std::mem::zeroed() };
    dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) };
    if ok != 0 && dm.dmDisplayFrequency > 1 {
        dm.dmDisplayFrequency.clamp(30, 360)
    } else {
        60
    }
}

pub(crate) fn start_periodic_timer(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>, tray: &Rc<TrayHandle>) -> Rc<Timer> {
    let timer = Rc::new(Timer::default());
    let mut last_anim_tick = Instant::now();
    let mut last_live_bg_step: Option<Instant> = None;
    let mut last_live_fx: u8 = 0;
    let mut cached_hz: u32 = detect_monitor_hz();
    let mut last_hz_check = Instant::now();
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        let tr = tray.clone();
        let tw = Rc::downgrade(&timer);
        timer.start(TimerMode::Repeated, Duration::from_millis(25), move || {
            let Some(u) = uw.upgrade() else {
                return;
            };

            // 0. Process system tray events without holding RefCell<UiState> across UI/window calls
            let tray_events: Vec<TrayEvent> = tr.rx.try_iter().collect();
            for ev in tray_events {
                match ev {
                    TrayEvent::Open => {
                        if u.global::<Fx>().get_on() {
                            u.set_win_reveal(0.0);
                            let uw2 = uw.clone();
                            Timer::single_shot(Duration::from_millis(20), move || {
                                if let Some(u2) = uw2.upgrade() {
                                    u2.set_win_reveal(1.0);
                                }
                            });
                        } else {
                            u.set_win_reveal(1.0);
                        }
                        let _ = u.show();
                        let hud_on = {
                            let c = lock_or_recover(&e.config);
                            c.safety.hud_enabled && c.plugins.is_enabled(plugins::PLUGIN_FLOATING_BAR)
                        };
                        if hud_on {
                            ensure_hud(uw.clone(), e.clone(), &mut st.borrow_mut(), true);
                        }
                    }
                    TrayEvent::ToggleClicker => e.toggle_clicker(),
                    TrayEvent::ToggleHud => {
                        let allowed = e
                            .config
                            .lock()
                            .unwrap()
                            .plugins
                            .is_enabled(plugins::PLUGIN_FLOATING_BAR);
                        if !allowed {
                            continue;
                        }
                        let show = {
                            let mut c = e.config.lock().unwrap();
                            c.safety.hud_enabled = !c.safety.hud_enabled;
                            storage::save_config(&c);
                            c.safety.hud_enabled
                        };
                        ensure_hud(uw.clone(), e.clone(), &mut st.borrow_mut(), show);
                        sync_all(&u, &e, &st.borrow(), false);
                    }
                    TrayEvent::Exit => {
                        if let Some(h) = st.borrow().hud.as_ref() {
                            let _ = h.hide();
                        }
                        tr.shutdown();
                        let _ = slint::quit_event_loop();
                        return;
                    }
                }
            }

            let mut s = st.borrow_mut();

            // 1. Toast & confirm timer expiration
            let now_t = Instant::now();
            if let Some(until) = s.toast_until {
                if now_t >= until {
                    s.toast_until = None;
                    u.set_toast_text("".into());
                }
            }
            if let Some(until) = s.clear_confirm_until {
                if now_t >= until {
                    s.clear_confirm_until = None;
                    u.set_clear_macro_armed(false);
                }
            }
            if let Some((_, until)) = s.delete_preset_confirm {
                if now_t >= until {
                    s.delete_preset_confirm = None;
                }
            }
            if let Some((_, until)) = s.pending_macro_load {
                if now_t >= until {
                    s.pending_macro_load = None;
                    u.set_macro_pending_load(-2);
                }
            }
            if let Some(until) = s.update_confirm_until {
                if now_t >= until {
                    s.update_confirm_until = None;
                    sync_update_ui(&u, &s);
                }
            }
            // 1b. Updater background events
            while let Ok(ev) = s.update_rx.try_recv() {
                match ev {
                    UpdateEvent::CheckDone { manual, result } => {
                        if manual {
                            s.update_checking = false;
                        } else if s.update_checking || s.update_downloading {
                            // A manual check or download is running; ignore this background result.
                            continue;
                        }
                        match result {
                            Ok(Some(info)) => {
                                s.update_status = Some(i18n::tf("update_status_out", &[&info.tag]));
                                let tag = info.tag.clone();
                                s.update_available = Some(info);
                                if manual {
                                    show_toast(
                                        &u,
                                        &mut s,
                                        i18n::tf("update_toast_available", &[&tag]),
                                    );
                                }
                            }
                            Ok(None) => {
                                s.update_available = None;
                                s.update_status = Some(i18n::tf(
                                    "update_status_up_to_date_ver",
                                    &[updater::CURRENT_VERSION],
                                ));
                                if manual {
                                    show_toast(&u, &mut s, i18n::t("update_toast_latest"));
                                }
                            }
                            Err(err) => {
                                if manual {
                                    s.update_status = Some(err.clone());
                                    show_toast(&u, &mut s, err);
                                }
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                    UpdateEvent::Progress {
                        pct,
                        downloaded_bytes,
                        total_bytes,
                    } => {
                        u.set_update_progress(pct);
                        let dl_mb = format!("{:.1}", downloaded_bytes as f64 / (1024.0 * 1024.0));
                        let msg = if total_bytes > 0 {
                            let tot_mb = format!("{:.1}", total_bytes as f64 / (1024.0 * 1024.0));
                            let pct_s = format!("{:.0}", (pct * 100.0).round());
                            i18n::tf("update_status_dl_progress", &[&dl_mb, &tot_mb, &pct_s])
                        } else {
                            i18n::tf("update_status_dl_bytes", &[&dl_mb])
                        };
                        u.set_update_status_text(msg.as_str().into());
                        s.update_status = Some(msg);
                    }
                    UpdateEvent::DownloadDone(res) => {
                        s.update_downloading = false;
                        u.set_update_progress(0.0);
                        match res {
                            Ok(staged) => {
                                match updater::apply_staged_update_and_relaunch(&staged) {
                                    Ok(()) => {
                                        if let Some(h) = s.hud.as_ref() {
                                            let _ = h.hide();
                                        }
                                        tr.shutdown();
                                        let _ = slint::quit_event_loop();
                                        return;
                                    }
                                    Err(err) => {
                                        s.update_status = Some(err.clone());
                                        show_toast(&u, &mut s, err);
                                    }
                                }
                            }
                            Err(err) => {
                                s.update_status = Some(err.clone());
                                show_toast(&u, &mut s, err);
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                }
            }

            // 1c. Cloud DLL plugin background events
            let mut newly_enabled_plugins: Vec<String> = Vec::new();
            while let Ok(ev) = s.cloud_rx.try_recv() {
                match ev {
                    callbacks_plugins::CloudPluginEvent::CatalogLoaded(res) => {
                        s.cloud_loading = false;
                        match res {
                            Ok(cat) => {
                                s.cloud_offline = false;
                                let count = cat.plugins.len();
                                s.cloud_catalog = cat.plugins;
                                s.cloud_status = format!("Online · {count} available");
                            }
                            Err(_) => {
                                s.cloud_offline = true;
                                s.cloud_catalog.clear();
                                s.cloud_status = "Offline".to_string();
                            }
                        }
                        callbacks_plugins::refresh_cloud_plugins_ui(&u, &s);
                    }
                    callbacks_plugins::CloudPluginEvent::InstallDone { id, result } => {
                        s.cloud_downloading_id = None;
                        match result {
                            Ok(mut meta) => {
                                let load_res =
                                    plugin_cloud::plugin_dll_path(&meta.id).and_then(|dll| {
                                        s.plugin_host.seed_settings(&meta.id, &meta.settings);
                                        s.plugin_host.load_and_enable(&meta.id, &dll)
                                    });
                                match load_res {
                                    Ok(_) => {
                                        meta.enabled = true;
                                        let _ = plugin_cloud::save_installed_meta(&meta);
                                        if let Some(pos) =
                                            s.cloud_installed.iter().position(|m| m.id == meta.id)
                                        {
                                            s.cloud_installed[pos] = meta.clone();
                                        } else {
                                            s.cloud_installed.push(meta.clone());
                                        }
                                        let snap = {
                                            let mut c = e.config.lock().unwrap();
                                            c.plugins.set_enabled(&meta.id, true);
                                            c.clone()
                                        };
                                        storage::save_config(&snap);
                                        newly_enabled_plugins.push(meta.id.clone());
                                        show_toast(&u, &mut s, format!("Installed {}", meta.name));
                                    }
                                    Err(err) => {
                                        meta.enabled = false;
                                        let _ = plugin_cloud::save_installed_meta(&meta);
                                        if let Some(pos) =
                                            s.cloud_installed.iter().position(|m| m.id == meta.id)
                                        {
                                            s.cloud_installed[pos] = meta;
                                        } else {
                                            s.cloud_installed.push(meta);
                                        }
                                        show_toast(
                                            &u,
                                            &mut s,
                                            format!("Installed, failed to load {id}: {err}"),
                                        );
                                    }
                                }
                            }
                            Err(err) => {
                                show_toast(&u, &mut s, format!("Install failed ({id}): {err}"));
                            }
                        }
                        callbacks_plugins::refresh_plugins_ui_with_state(
                            &u,
                            &e,
                            &s.cloud_installed,
                            s.cloud_downloading_id.as_deref(),
                        );
                        callbacks_plugins::refresh_cloud_plugins_ui(&u, &s);
                    }
                }
            }
            if !newly_enabled_plugins.is_empty() {
                drop(s);
                for pid in newly_enabled_plugins {
                    callbacks_plugins::apply_plugin_toggle_side_effects(&pid, true, &u, &e, &st);
                }
                let s_ref = st.borrow();
                callbacks_plugins::refresh_plugins_ui_with_state(
                    &u,
                    &e,
                    &s_ref.cloud_installed,
                    s_ref.cloud_downloading_id.as_deref(),
                );
                callbacks_plugins::refresh_cloud_plugins_ui(&u, &s_ref);
                drop(s_ref);
                s = st.borrow_mut();
            }

            // 2. Coordinate picking: stays active for repeated picks until Enter, Esc or right-click
            // (in MultiClick, right-clicking an existing spot deletes that spot instead of closing).
            if s.pick_mode != PickMode::None {
                let rdown = is_vk_down(0x02);
                let mut finish = is_vk_down(0x1B) || is_vk_down(0x0D);
                if s.pick_mode == PickMode::MultiClick {
                    if !s.pick_r_armed {
                        if !rdown {
                            s.pick_r_armed = true;
                        }
                    } else if rdown {
                        s.pick_r_armed = false;
                        let (px, py) = get_cursor_pos();
                        let removed = {
                            let mut c = e.config.lock().unwrap();
                            if let Some(idx) = find_spot_near(&c.clicker.multi_points, px, py, 28) {
                                c.clicker.ensure_multi_spots();
                                if idx < c.clicker.multi_spots.len() {
                                    c.clicker.multi_spots.remove(idx);
                                }
                                c.clicker.sync_multi_points_from_spots();
                                storage::save_config(&c);
                                Some(idx)
                            } else {
                                None
                            }
                        };
                        if let Some(idx) = removed {
                            if s.selected_spot == Some(idx) {
                                s.selected_spot = None;
                            } else if let Some(sel) = s.selected_spot {
                                if sel > idx {
                                    s.selected_spot = Some(sel - 1);
                                }
                            }
                            sfx::play(sfx::Sound::Stop);
                            refresh_pick_overlay(&e, &s);
                        } else {
                            finish = true;
                        }
                    }
                } else if rdown {
                    finish = true;
                }
                if finish {
                    let (mode, placed) = (s.pick_mode, s.pick_placed);
                    let cleanup = take_pick_cleanup(&mut s);
                    if placed > 0 {
                        sfx::play(sfx::Sound::Success);
                    }
                    let msg = match (mode, placed) {
                        (PickMode::ColorImage | PickMode::ColorArea, _) => {
                            i18n::t("trigger_toast_capture_cancelled").to_string()
                        }
                        (_, 0) => i18n::t("pick_closed").to_string(),
                        (PickMode::FixedClick, _) => i18n::t("pick_saved").to_string(),
                        (_, n) => {
                            let unit = if n == 1 {
                                i18n::t("common_spot_one")
                            } else {
                                i18n::t("common_spot_many")
                            };
                            i18n::tf("pick_added", &[&n.to_string(), unit])
                        }
                    };
                    show_toast(&u, &mut s, msg);
                    drop(s);
                    cleanup.finish(&u, &st);
                    sync_all(&u, &e, &st.borrow(), true);
                    return;
                } else if matches!(s.pick_mode, PickMode::ColorArea | PickMode::ColorImage) {
                    // Frozen screenshot: hover auto-selects objects, click captures them, drag draws a custom box.
                    let down = is_vk_down(0x01);
                    if !s.pick_armed {
                        if !down {
                            s.pick_armed = true;
                        }
                    } else if down {
                        let (px, py) = get_cursor_pos();
                        if s.color_area_first.is_none() {
                            s.color_area_first = Some((px, py));
                            s.color_drag_cur = Some((px, py));
                            refresh_pick_overlay(&e, &s);
                        } else if s.color_drag_cur != Some((px, py)) {
                            s.color_drag_cur = Some((px, py));
                            refresh_pick_overlay(&e, &s);
                        }
                    } else if let Some((x0, y0)) = s.color_area_first.take() {
                        let (px, py) = s.color_drag_cur.take().unwrap_or_else(get_cursor_pos);
                        let ax = x0.min(px);
                        let ay = y0.min(py);
                        let aw = (px - x0).abs();
                        let ah = (py - y0).abs();
                        if s.pick_mode == PickMode::ColorArea {
                            if aw < 8 || ah < 8 {
                                show_toast(&u, &mut s, i18n::t("trigger_toast_area_too_small"));
                                refresh_pick_overlay(&e, &s);
                            } else {
                                {
                                    let mut c = e.config.lock().unwrap();
                                    c.color.area_x = ax;
                                    c.color.area_y = ay;
                                    c.color.area_w = aw;
                                    c.color.area_h = ah;
                                    c.color.area_picked = true;
                                    storage::save_config(&c);
                                }
                                let cleanup = take_pick_cleanup(&mut s);
                                sfx::play(sfx::Sound::Success);
                                show_toast(
                                    &u,
                                    &mut s,
                                    i18n::tf(
                                        "trigger_toast_area_set",
                                        &[&aw.to_string(), &ah.to_string()],
                                    ),
                                );
                                drop(s);
                                cleanup.finish(&u, &st);
                                sync_all(&u, &e, &st.borrow(), true);
                                return;
                            }
                        } else if aw < 8 && ah < 8 {
                            // Single click on frozen screen: auto-select & cut out the object under cursor.
                            let auto_rect = s.color_hover_rect.or_else(|| {
                                s.color_snapshot
                                    .as_ref()
                                    .and_then(|snap| snap.auto_select_at(x0, y0))
                            });
                            if let Some((l, t, r, b)) = auto_rect {
                                if let Some(tmpl) = s
                                    .color_snapshot
                                    .as_ref()
                                    .and_then(|snap| snap.crop_template_exact(l, t, r - l, b - t))
                                {
                                    let (tw, th) = (tmpl.w, tmpl.h);
                                    let _ = color_scan::save_template(&tmpl);
                                    *e.color_template.lock().unwrap() = Some(Arc::new(tmpl));
                                    let cleanup = take_pick_cleanup(&mut s);
                                    sfx::play(sfx::Sound::Success);
                                    show_toast(
                                        &u,
                                        &mut s,
                                        i18n::tf(
                                            "trigger_toast_cutout",
                                            &[&tw.to_string(), &th.to_string()],
                                        ),
                                    );
                                    drop(s);
                                    cleanup.finish(&u, &st);
                                    sync_all(&u, &e, &st.borrow(), true);
                                    return;
                                } else {
                                    refresh_pick_overlay(&e, &s);
                                }
                            } else {
                                show_toast(&u, &mut s, i18n::t("trigger_toast_no_object"));
                                refresh_pick_overlay(&e, &s);
                            }
                        } else if aw < color_scan::MIN_TEMPLATE_DIM as i32
                            || ah < color_scan::MIN_TEMPLATE_DIM as i32
                        {
                            show_toast(&u, &mut s, i18n::t("trigger_toast_box_too_small"));
                            refresh_pick_overlay(&e, &s);
                        } else if let Some((tmpl, cutout)) = s
                            .color_snapshot
                            .as_ref()
                            .and_then(|snap| snap.crop_template_auto_trim(ax, ay, aw, ah))
                        {
                            let (tw, th) = (tmpl.w, tmpl.h);
                            let _ = color_scan::save_template(&tmpl);
                            *e.color_template.lock().unwrap() = Some(Arc::new(tmpl));
                            let cleanup = take_pick_cleanup(&mut s);
                            sfx::play(sfx::Sound::Success);
                            let tw_s = tw.to_string();
                            let th_s = th.to_string();
                            let msg = if cutout {
                                i18n::tf("trigger_toast_cutout", &[&tw_s, &th_s])
                            } else {
                                i18n::tf("trigger_toast_captured", &[&tw_s, &th_s])
                            };
                            show_toast(&u, &mut s, msg);
                            drop(s);
                            cleanup.finish(&u, &st);
                            sync_all(&u, &e, &st.borrow(), true);
                            return;
                        } else {
                            let cleanup = take_pick_cleanup(&mut s);
                            show_toast(&u, &mut s, i18n::t("trigger_toast_capture_image_failed"));
                            drop(s);
                            cleanup.finish(&u, &st);
                            return;
                        }
                    } else if s.pick_mode == PickMode::ColorImage {
                        // Live hover auto-select preview on frozen screenshot.
                        let (px, py) = get_cursor_pos();
                        let moved = match s.color_hover_pt {
                            None => true,
                            Some((lx, ly)) => (px - lx).abs() >= 3 || (py - ly).abs() >= 3,
                        };
                        if moved {
                            s.color_hover_pt = Some((px, py));
                            let next = s
                                .color_snapshot
                                .as_ref()
                                .and_then(|snap| snap.auto_select_at(px, py));
                            if next != s.color_hover_rect {
                                s.color_hover_rect = next;
                                refresh_pick_overlay(&e, &s);
                            }
                        }
                    }
                } else {
                    let down = is_vk_down(0x01);
                    if let Some(drag_idx) = s.dragging_spot {
                        let (px, py) = get_cursor_pos();
                        if down {
                            let moved = {
                                let mut c = e.config.lock().unwrap();
                                c.clicker.ensure_multi_spots();
                                if let Some(pt) = c.clicker.multi_points.get_mut(drag_idx) {
                                    if *pt != (px, py) {
                                        *pt = (px, py);
                                        if let Some(ms) = c.clicker.multi_spots.get_mut(drag_idx) {
                                            ms.x = px;
                                            ms.y = py;
                                        }
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            };
                            if moved {
                                refresh_pick_overlay(&e, &s);
                            }
                        } else {
                            // Drop: keep spot selected so the 5-icon bar reappears above it.
                            {
                                let c = e.config.lock().unwrap();
                                storage::save_config(&c);
                            }
                            s.dragging_spot = None;
                            s.selected_spot = Some(drag_idx);
                            s.pick_armed = true;
                            refresh_pick_overlay(&e, &s);
                        }
                    } else if !s.pick_armed {
                        if !down {
                            s.pick_armed = true;
                        }
                    } else if down {
                        let (px, py) = get_cursor_pos();
                        s.pick_armed = false;
                        // The overlay is our own window; without it, ignore clicks on Relay itself.
                        if s.pick_overlay.is_some() || !is_point_in_own_window(px, py) {
                            match s.pick_mode {
                                PickMode::FixedClick => {
                                    s.pick_placed += 1;
                                    sfx::play(sfx::Sound::Tap);
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 1;
                                    c.clicker.fixed_x = px;
                                    c.clicker.fixed_y = py;
                                    storage::save_config(&c);
                                }
                                PickMode::MultiClick => {
                                    let bar_hit = s.selected_spot.and_then(|idx| {
                                        let ov = s.pick_overlay.as_ref()?;
                                        let (vx, vy, vw, vh) = ov.bounds();
                                        let dpi = ov.dpi();
                                        let c = e.config.lock().unwrap();
                                        let &(sx, sy) = c.clicker.multi_points.get(idx)?;
                                        let rect = overlay::compute_spot_bar_rect_for_dpi(
                                            sx, sy, vx, vy, vw, vh, dpi,
                                        );
                                        overlay::hit_test_spot_bar(rect, px, py)
                                            .map(|act| (idx, act))
                                    });
                                    if let Some((idx, act)) = bar_hit {
                                        sfx::play(sfx::Sound::Tap);
                                        match act {
                                            overlay::SpotBarAction::Gear => {
                                                let (cur_spot, max_order) = {
                                                    let mut c = e.config.lock().unwrap();
                                                    c.clicker.ensure_multi_spots();
                                                    (
                                                        c.clicker.multi_spots.get(idx).cloned(),
                                                        c.clicker.multi_spots.len().max(1),
                                                    )
                                                };
                                                if let Some(sp) = cur_spot {
                                                    let e2 = e.clone();
                                                    let st2 = st.clone();
                                                    if s.spot_gear.is_none() {
                                                        if let Ok(sg) = SpotGearWindow::new() {
                                                            let sg_w = sg.as_weak();
                                                            sg.on_close_window(move || {
                                                                if let Some(w) = sg_w.upgrade() {
                                                                    let _ = w.hide();
                                                                }
                                                            });
                                                            let sg_w2 = sg.as_weak();
                                                            sg.on_apply_settings(move |input_k, btn, s_idx, delay_s, order_s| {
                                                                let delay = delay_s.trim().parse::<u32>().unwrap_or(0);
                                                                let order = order_s.trim().parse::<u32>().unwrap_or(1).max(1);
                                                                {
                                                                    let mut c = lock_or_recover(&e2.config);
                                                                    c.clicker.ensure_multi_spots();
                                                                    let i = s_idx as usize;
                                                                    if let Some(ms) = c.clicker.multi_spots.get_mut(i) {
                                                                        ms.input_kind = if input_k == 1 { 1 } else { 0 };
                                                                        ms.button = btn.clamp(0, 4) as u8;
                                                                        ms.delay_ms = delay;
                                                                    }
                                                                    overlay::apply_spot_order(&mut c.clicker.multi_spots, i, order);
                                                                    c.clicker.multi_points = c.clicker.multi_spots.iter().map(|m| (m.x, m.y)).collect();
                                                                    storage::save_config(&c);
                                                                }
                                                                if let Some(w) = sg_w2.upgrade() {
                                                                    let _ = w.hide();
                                                                }
                                                                refresh_pick_overlay(&e2, &st2.borrow());
                                                            });
                                                            s.spot_gear = Some(sg);
                                                        }
                                                    }
                                                    if let Some(sg) = s.spot_gear.as_ref() {
                                                        sg.set_spot_index(idx as i32);
                                                        sg.set_spot_order(sp.order as i32);
                                                        sg.set_spot_max_order(max_order as i32);
                                                        sg.set_input_kind(sp.input_kind as i32);
                                                        sg.set_button_idx(sp.button as i32);
                                                        sg.set_delay_text(sp.delay_ms.to_string().into());
                                                        sg.set_order_text(sp.order.to_string().into());
                                                        let _ = sg.show();
                                                    }
                                                }
                                            }
                                            overlay::SpotBarAction::Copy => {
                                                let mut c = lock_or_recover(&e.config);
                                                c.clicker.ensure_multi_spots();
                                                s.copied_spot = c.clicker.multi_spots.get(idx).cloned();
                                                show_toast(&u, &mut s, i18n::t("spot_copied"));
                                            }
                                            overlay::SpotBarAction::Paste => {
                                                if let Some(mut cp) = s.copied_spot.clone() {
                                                    let mut c = e.config.lock().unwrap();
                                                    c.clicker.ensure_multi_spots();
                                                    cp.x += 28;
                                                    cp.y += 28;
                                                    cp.order = (c.clicker.multi_spots.len() + 1) as u32;
                                                    let new_idx = c.clicker.multi_spots.len();
                                                    c.clicker.multi_points.push((cp.x, cp.y));
                                                    c.clicker.multi_spots.push(cp);
                                                    storage::save_config(&c);
                                                    s.selected_spot = Some(new_idx);
                                                    s.pick_placed += 1;
                                                    show_toast(&u, &mut s, "Spot pasted");
                                                }
                                            }
                                            overlay::SpotBarAction::Move => {
                                                s.dragging_spot = Some(idx);
                                            }
                                            overlay::SpotBarAction::Trash => {
                                                let mut c = e.config.lock().unwrap();
                                                c.clicker.ensure_multi_spots();
                                                if idx < c.clicker.multi_spots.len() {
                                                    c.clicker.multi_spots.remove(idx);
                                                    for (i, ms) in c.clicker.multi_spots.iter_mut().enumerate() {
                                                        ms.order = (i + 1) as u32;
                                                    }
                                                    c.clicker.multi_points = c.clicker.multi_spots.iter().map(|m| (m.x, m.y)).collect();
                                                    storage::save_config(&c);
                                                }
                                                s.selected_spot = None;
                                                sfx::play(sfx::Sound::Stop);
                                            }
                                        }
                                    } else {
                                        let mut c = e.config.lock().unwrap();
                                        c.clicker.ensure_multi_spots();
                                        if let Some(hit_idx) = find_spot_near(&c.clicker.multi_points, px, py, 24) {
                                            sfx::play(sfx::Sound::Tap);
                                            s.selected_spot = Some(hit_idx);
                                        } else {
                                            s.pick_placed += 1;
                                            sfx::play(sfx::Sound::Tap);
                                            c.clicker.target_mode = 2;
                                            let order = (c.clicker.multi_spots.len() + 1) as u32;
                                            c.clicker.multi_points.push((px, py));
                                            c.clicker.multi_spots.push(types::MultiSpot {
                                                x: px,
                                                y: py,
                                                order,
                                                ..Default::default()
                                            });
                                            storage::save_config(&c);
                                            s.selected_spot = None;
                                        }
                                    }
                                }
                                PickMode::MacroClick => {
                                    let mut d = e.macro_doc.lock().unwrap();
                                    d.steps.push(MacroStep {
                                        step_type: 1,
                                        enabled: true,
                                        button: 0,
                                        x: px,
                                        y: py,
                                        delay_after_ms: -1,
                                        repeat_count: 1,
                                        ..Default::default()
                                    });
                                    s.selected_step = Some(d.steps.len() - 1);
                                }
                                PickMode::EditStepClick => {
                                    if let Some(idx) = s.selected_step {
                                        let mut d = e.macro_doc.lock().unwrap();
                                        if let Some(step) = d.steps.get_mut(idx) {
                                            step.x = px;
                                            step.y = py;
                                        }
                                    }
                                    // Moving one step is a single pick.
                                    end_pick(&u, &mut s);
                                    show_toast(
                                        &u,
                                        &mut s,
                                        i18n::tf(
                                            "macro_toast_updated_step_click",
                                            &[&px.to_string(), &py.to_string()],
                                        ),
                                    );
                                    sync_all(&u, &e, &s, true);
                                }
                                PickMode::ColorArea | PickMode::ColorImage | PickMode::None => {}
                            }
                            refresh_pick_overlay(&e, &s);
                        }
                    }
                }
            }

            // 3. Key capture / hotkey rebind polling
            if s.is_capturing_any_key() {
                let mods = current_modifiers();
                for vk in 1..255u32 {
                    if matches!(vk, 0x01 | 0x02 | 0x04 | 0x10..=0x12 | 0xA0..=0xA5) {
                        continue;
                    }
                    let down = is_vk_down(vk as i32);
                    let was = s.prev_keys[vk as usize];
                    s.prev_keys[vk as usize] = down;
                    if down && !was {
                        if let Some(slot) = s.rebinding_slot {
                            s.rebinding_slot = None;
                            e.suppress_hotkeys.store(false, Ordering::Relaxed);
                            if is_cancel_key(vk, mods) {
                                show_toast(&u, &mut s, i18n::t("settings_toast_rebind_cancelled"));
                            } else {
                                let bind = HotkeyBind {
                                    vk,
                                    modifiers: mods,
                                };
                                let dup = {
                                    let c = e.config.lock().unwrap();
                                    let slots = [
                                        c.hotkeys.clicker_toggle,
                                        c.hotkeys.macro_record,
                                        c.hotkeys.macro_play,
                                        c.hotkeys.emergency_stop,
                                        c.hotkeys.color_toggle,
                                    ];
                                    slot < 5
                                        && slots.iter().enumerate().any(|(i, b)| {
                                            i as u8 != slot
                                                && b.vk == bind.vk
                                                && b.modifiers == bind.modifiers
                                        })
                                };
                                if dup {
                                    let hk_name = format_hotkey(vk, mods);
                                    show_toast(
                                        &u,
                                        &mut s,
                                        i18n::tf("settings_toast_hotkey_dup", &[&hk_name]),
                                    );
                                } else {
                                    let saved = {
                                        let mut c = e.config.lock().unwrap();
                                        let valid = match slot {
                                            0 => {
                                                c.hotkeys.clicker_toggle = bind;
                                                true
                                            }
                                            1 => {
                                                c.hotkeys.macro_record = bind;
                                                true
                                            }
                                            2 => {
                                                c.hotkeys.macro_play = bind;
                                                true
                                            }
                                            3 => {
                                                c.hotkeys.emergency_stop = bind;
                                                true
                                            }
                                            4 => {
                                                c.hotkeys.color_toggle = bind;
                                                true
                                            }
                                            _ => false,
                                        };
                                        if valid {
                                            storage::save_config(&c);
                                        }
                                        valid
                                    };
                                    if saved {
                                        let hk_name = format_hotkey(vk, mods);
                                        show_toast(
                                            &u,
                                            &mut s,
                                            i18n::tf("settings_toast_hotkey_set", &[&hk_name]),
                                        );
                                    }
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.rebind_step_key {
                            s.rebind_step_key = false;
                            e.suppress_hotkeys.store(false, Ordering::Relaxed);
                            if !is_cancel_key(vk, mods) {
                                if let Some(idx) = s.selected_step {
                                    let mut d = e.macro_doc.lock().unwrap();
                                    if let Some(step) = d.steps.get_mut(idx) {
                                        step.vk_code = vk;
                                        step.modifiers = mods;
                                    }
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.capture_keys {
                            if is_cancel_key(vk, mods) {
                                s.capture_keys = false;
                                e.suppress_hotkeys.store(false, Ordering::Relaxed);
                                sync_all(&u, &e, &s, false);
                                break;
                            }
                            let idx = {
                                let mut d = e.macro_doc.lock().unwrap();
                                d.steps.push(MacroStep {
                                    step_type: 2,
                                    enabled: true,
                                    vk_code: vk,
                                    modifiers: mods,
                                    delay_after_ms: -1,
                                    repeat_count: 1,
                                    ..Default::default()
                                });
                                d.steps.len() - 1
                            };
                            s.selected_step = Some(idx);
                            sync_all(&u, &e, &s, true);
                            break;
                        }
                    }
                }
            }

            // 4. Live stats & engine dirty updates (diff-cached + idle throttle)
            let cur_state = e.state.load(Ordering::Relaxed);
            let cur_clicks = e.click_count.load(Ordering::Relaxed);
            let cur_cps_x10 = e.actual_cps_x10.load(Ordering::Relaxed);
            let active = cur_state != STATE_IDLE;
            let (bench_running, bench_rem) = e
                .bench
                .lock()
                .map(|b| (b.running, if b.running { b.live_remaining_sec() } else { 0.0 }))
                .unwrap_or((false, 0.0));
            let dirty = e.dirty_ui.swap(false, Ordering::Relaxed);
            let live_changed = cur_state != s.last_synced_state
                || cur_clicks != s.last_synced_clicks
                || cur_cps_x10 != s.last_synced_cps_x10;
            if live_changed {
                s.last_synced_state = cur_state;
                s.last_synced_clicks = cur_clicks;
                s.last_synced_cps_x10 = cur_cps_x10;
            }

            // Real elapsed delta drives Welcome, Plugin Detail Demos, and Live Themes at current Windows display Hz.
            let win_visible = u.window().is_visible() && !u.window().is_minimized();
            let welcome_open = u.get_welcome_open();
            let fx_on = u.global::<Fx>().get_on();
            let plugins_demo_open = u.get_active_tab() == plugins::TAB_PLUGINS && u.get_plugins_detail_open();
            if win_visible
                && fx_on
                && (welcome_open || plugins_demo_open || s.live_bg.is_some())
                && last_hz_check.elapsed() >= Duration::from_secs(5)
            {
                cached_hz = detect_monitor_hz();
                last_hz_check = Instant::now();
            }
            let now_anim = Instant::now();
            let dt_s = now_anim.duration_since(last_anim_tick).as_secs_f32().clamp(0.001, 0.1);
            last_anim_tick = now_anim;

            if welcome_open && win_visible && fx_on {
                let next_t = (u.get_welcome_anim_t() + dt_s) % 1000.0;
                u.set_welcome_anim_t(next_t);
            }
            if plugins_demo_open && win_visible && fx_on {
                let next_t = (u.get_demo_anim_t() + dt_s) % 1000.0;
                u.set_demo_anim_t(next_t);
            }
            // Drop live backdrop buffers if Welcome navigated away from Step 2 live mode or window is hidden/minimized.
            if (!win_visible || (welcome_open && (u.get_welcome_step() != 2 || !u.get_welcome_live_mode()))) && s.live_bg.is_some() {
                if let Some(mut live) = s.live_bg.take() {
                    live.drop_buffers();
                    win32_input::trim_working_set();
                }
            }
            // Re-create live_bg lazily when window becomes visible again on a live scenic/pixel theme or Welcome Step 2.
            if win_visible && fx_on && s.live_bg.is_none() {
                if welcome_open {
                    if u.get_welcome_step() == 2 && u.get_welcome_live_mode() {
                        let fx = u.get_welcome_theme() as u8;
                        if fx != 0 {
                            s.live_bg = Some(themes::LiveBgRenderer::for_effect(fx));
                            last_live_fx = fx;
                        }
                    }
                } else if s.media_frames.is_empty() {
                    let fx = {
                        let c = lock_or_recover(&e.config);
                        if c.plugins.is_enabled(plugins::PLUGIN_THEMES)
                            && c.theme.live_enabled
                            && c.theme.bg_media_path.trim().is_empty()
                        {
                            themes::find_preset(&c.theme.active_id).effect_id
                        } else {
                            0
                        }
                    };
                    if fx != 0 {
                        s.live_bg = Some(themes::LiveBgRenderer::for_effect(fx));
                        u.set_bg_is_pixel(themes::preset_is_pixel(fx));
                        last_live_fx = fx;
                    }
                }
            }
            // Live backdrop stepping capped to 55ms (~18 FPS) and paused when Relay is not foreground.
            let has_live_bg = s.live_bg.is_some();
            let win_focused = win_visible && win32_input::is_own_window_foreground();
            let live_interval_ms = (1000u64 / cached_hz.max(30) as u64).max(4);
            let live_bg_interval_ms: u64 = 55;
            if win_focused && fx_on {
                let now = Instant::now();
                let due = s.live_bg_next_at.is_none_or(|t| now >= t);
                let mut stepped_live = false;
                if let Some(live) = s.live_bg.as_mut() {
                    if due {
                        let live_dt_s = last_live_bg_step
                            .map_or(dt_s, |t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1));
                        if welcome_open && u.get_welcome_step() == 2 && u.get_welcome_live_mode() {
                            let fx = u.get_welcome_theme() as u8;
                            if fx != 0 {
                                let want_dims = themes::live_dimensions_for_effect(fx);
                                if live.dimensions() != want_dims {
                                    *live = themes::LiveBgRenderer::for_effect(fx);
                                }
                                let (w, h) = live.dimensions();
                                let rgba = live.step(fx, live_dt_s);
                                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, w, h);
                                u.set_welcome_bg_preview(slint::Image::from_rgba8(buf));
                                stepped_live = true;
                            }
                        } else if !welcome_open {
                            let fx = u.get_theme_selected_preset().max(0) as u8;
                            if fx != 0 {
                                let want_dims = themes::live_dimensions_for_effect(fx);
                                if live.dimensions() != want_dims {
                                    *live = themes::LiveBgRenderer::for_effect(fx);
                                }
                                if fx != last_live_fx {
                                    u.set_bg_is_pixel(themes::preset_is_pixel(fx));
                                    last_live_fx = fx;
                                }
                                let dim_pct = u.get_theme_bg_dim().round().clamp(0.0, 80.0) as u32;
                                let (w, h) = live.dimensions();
                                let rgba = live.step_dimmed(fx, live_dt_s, dim_pct);
                                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, w, h);
                                u.set_bg_image(slint::Image::from_rgba8(buf));
                                stepped_live = true;
                            }
                        }
                    }
                } else if s.media_frames.len() > 1 {
                    if let Some(next_at) = s.media_next_at {
                        if now >= next_at {
                            s.media_frame_idx = (s.media_frame_idx + 1) % s.media_frames.len();
                            let (rgba, w, h, delay) = &s.media_frames[s.media_frame_idx];
                            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, *w, *h);
                            u.set_bg_image(slint::Image::from_rgba8(buf));
                            s.media_next_at = Some(now + Duration::from_millis((*delay).max(16) as u64));
                        }
                    }
                }
                if stepped_live {
                    last_live_bg_step = Some(now);
                    s.live_bg_next_at = Some(now + Duration::from_millis(live_bg_interval_ms));
                }
            }
            let has_media_anim = s.media_frames.len() > 1;
            let anim_active = win_visible && fx_on && (welcome_open || plugins_demo_open);
            // Monitor-Hz interval for Welcome/plugin demos, 33ms active, 55ms focused live backdrop, 250ms idle, 400ms hidden.
            let want = if anim_active {
                live_interval_ms
            } else if active
                || bench_running
                || s.pick_mode != PickMode::None
                || s.is_capturing_any_key()
                || s.toast_until.is_some()
                || s.pending_macro_load.is_some()
                || s.update_checking
                || s.update_downloading
            {
                33
            } else if win_focused && fx_on && (has_live_bg || has_media_anim) {
                live_bg_interval_ms
            } else if win_visible {
                250
            } else {
                400
            };
            drop(s);
            if dirty {
                sync_all(&u, &e, &st.borrow(), false);
            } else if (active && live_changed) || bench_running {
                sync_live(&u, &e, &st.borrow(), bench_running, bench_rem);
            }
            if let Some(t) = tw.upgrade() {
                if t.interval() != Duration::from_millis(want) {
                    t.set_interval(Duration::from_millis(want));
                }
            }
        });
    }

    timer
}

#[cfg(test)]
mod tests {
    use super::is_cancel_key;

    #[test]
    fn cancel_key_requires_unmodified_esc() {
        assert!(is_cancel_key(0x1B, 0));
        assert!(!is_cancel_key(0x1B, 1));
        assert!(!is_cancel_key(0x1B, 2));
        assert!(!is_cancel_key(0x41, 0));
    }
}
