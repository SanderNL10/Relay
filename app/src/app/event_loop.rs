//! The timer that polls input, updates live numbers and moves animations.

use crate::app::*;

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
    let mut cached_hz: u32 = detect_monitor_hz();
    let mut last_hz_check = Instant::now();
    let mut last_motion_check: Option<Instant> = None;
    let mut last_admin_check = Instant::now();
    let mut admin_warned = false;
    let mut save_warned = false;
    let mut last_draft_check = Instant::now();
    let mut draft_sig = String::new();
    // 1 ms Windows timer, held only while something on screen can animate.
    let mut hi_res: Option<input::HighResTimerGuard> = Some(input::HighResTimerGuard::new());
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
                        callbacks::themes::restore_background();
                        let _ = u.show();
                        u.window().set_minimized(false);
                        input::bring_own_window_to_front();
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
                            h.hide();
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
                    u.set_toast_open(false);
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
                                        Note::Info,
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
                                    show_toast(&u, &mut s, Note::Done, i18n::t("update_toast_latest"));
                                }
                            }
                            Err(err) => {
                                if manual {
                                    s.update_status = Some(err.clone());
                                    show_toast(&u, &mut s, Note::Error, err);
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
                                            h.hide();
                                        }
                                        tr.shutdown();
                                        let _ = slint::quit_event_loop();
                                        return;
                                    }
                                    Err(err) => {
                                        s.update_status = Some(err.clone());
                                        show_toast(&u, &mut s, Note::Error, err);
                                    }
                                }
                            }
                            Err(err) => {
                                s.update_status = Some(err.clone());
                                show_toast(&u, &mut s, Note::Error, err);
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                }
            }

            // 1c. Cloud DLL plugin background events
            let cloud_events: Vec<_> = s.cloud_rx.try_iter().collect();
            if !cloud_events.is_empty() {
                drop(s);
                for ev in cloud_events {
                    callbacks::plugins::on_cloud_event(ev, &u, &e, &st);
                }
                s = st.borrow_mut();
            }

            // 1d. Messages from background threads wait until the user looks at Relay.
            if u.window().is_visible() && input::is_own_window_foreground() {
                if let Some(message) = e.take_notice() {
                    show_toast(&u, &mut s, Note::Warning, message);
                }
                // One toast per failure streak.
                if !storage::SAVE_FAILED.load(Ordering::Relaxed) {
                    save_warned = false;
                } else if !save_warned {
                    save_warned = true;
                    show_toast(&u, &mut s, Note::Error, i18n::t("toast_save_failed"));
                }
            }
            if !matches!(
                e.state.load(Ordering::Relaxed),
                STATE_CLICKING | STATE_BURST | STATE_PLAYING | STATE_WATCHING
            ) {
                admin_warned = false;
            } else if !admin_warned && last_admin_check.elapsed() >= Duration::from_secs(1) {
                last_admin_check = Instant::now();
                if input::is_input_blocked_by_admin() {
                    admin_warned = true;
                    e.notify(i18n::t("admin_app_blocked").to_string());
                }
            }

            // 2. Picking on screen and capturing keys
            let Some(mut s) = poll_picker(&u, &e, &st, s) else { return };
            poll_key_capture(&u, &e, &mut s);

            // 3. Live stats & engine dirty updates (diff-cached + idle throttle)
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
            if win_visible && last_motion_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                themes::refresh_system_motion();
                last_motion_check = Some(Instant::now());
            }
            // Backgrounds move only if Relay, the Themes switch and Windows all say so.
            let bg_moving = fx_on && s.theme_moving && themes::system_motion();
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
            // Drop live backdrop buffers if Welcome navigated away from Step 2 or window is hidden/minimized.
            if (!win_visible || (welcome_open && (u.get_welcome_step() != 2))) && s.live_bg.is_some() {
                s.live_bg = None;
                input::trim_working_set();
            }
            // In the tray (not merely minimized) the pictures on screen can go too.
            let in_tray = !u.window().is_visible() && s.pick_mode == PickMode::None && !s.pick_hid_main;
            if in_tray && !welcome_open && (!s.bg_released || !s.media_frames.is_empty()) {
                callbacks::themes::release_background(&u, &mut s);
            } else if win_visible && s.bg_released && u.window().size().width > 0 {
                // Shown by a path that did not restore first, or for the first time.
                drop(s);
                callbacks::themes::restore_background();
                s = st.borrow_mut();
            }
            // Re-create live_bg lazily when window becomes visible again on a live scenic/pixel theme or Welcome Step 2.
            if win_visible && bg_moving && s.live_bg.is_none() {
                if welcome_open {
                    if u.get_welcome_step() == 2 {
                        let fx = u.get_welcome_theme() as u8;
                        if fx != 0 {
                            s.live_bg = themes::LiveBgRenderer::for_effect(fx);
                        }
                    }
                } else if s.media_frames.is_empty() {
                    let fx = {
                        let c = lock_or_recover(&e.config);
                        if c.plugins.is_enabled(plugins::PLUGIN_THEMES)
                            && c.theme.bg_media_path.trim().is_empty()
                        {
                            themes::find_preset(&c.theme.active_id).effect_id
                        } else {
                            0
                        }
                    };
                    if fx != 0 {
                        s.live_bg = themes::LiveBgRenderer::for_effect(fx);
                    }
                }
            }
            // Moving themes run at up to 24 FPS, slower if frames are costly, and pause when Relay is not foreground.
            let win_focused = win_visible && input::is_own_window_foreground();
            let live_interval_ms = (1000u64 / cached_hz.max(30) as u64).max(4);
            if win_focused && bg_moving {
                let now = Instant::now();
                let due = s.live_bg_next_at.is_none_or(|t| now >= t);
                let mut stepped_live = false;
                if s.media_frames.is_empty() && s.live_bg.is_some() {
                    let still = s.frame_governor.interval().is_none() && !welcome_open;
                    if let (true, false, Some(live)) = (due, still, s.live_bg.as_mut()) {
                        let live_dt_s = last_live_bg_step
                            .map_or(dt_s, |t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1));
                        if welcome_open && u.get_welcome_step() == 2 {
                            let fx = u.get_welcome_theme() as u8;
                            if fx != 0 {
                                if let Some(img) = live.step(fx, live_dt_s, 0) {
                                    u.set_welcome_bg_preview(img);
                                }
                                stepped_live = true;
                            }
                        } else if !welcome_open {
                            let fx = u.get_theme_selected_preset().max(0) as u8;
                            if fx != 0 {
                                let dim_pct = u.get_theme_bg_dim().round().clamp(0.0, 80.0) as u32;
                                if let Some(shown) = live.draw(fx, live_dt_s, dim_pct, u.window().size(), true) {
                                    themes::show_background(&u, shown);
                                }
                                stepped_live = true;
                            }
                        }
                    }
                } else if s.media_frames.len() > 1 {
                    if let Some(next_at) = s.media_next_at {
                        if now >= next_at {
                            s.media_frame_idx = (s.media_frame_idx + 1) % s.media_frames.len();
                            let delay = s.media_frames[s.media_frame_idx].3;
                            callbacks::themes::show_media_frame(&u, &mut s, u.get_theme_bg_dim().round().clamp(0.0, 80.0) as u32);
                            s.media_next_at = Some(now + Duration::from_millis(delay.max(16) as u64));
                        }
                    }
                }
                if stepped_live {
                    last_live_bg_step = Some(now);
                    // Welcome and demo animations share the thread, so only the main window is measured.
                    if !welcome_open && !plugins_demo_open {
                        s.frame_governor.frame_done();
                    }
                    let interval = s.frame_governor.interval().unwrap_or(Duration::from_millis(42));
                    // A little early, or the timer's own jitter skips every other frame.
                    s.live_bg_next_at = Some(now + interval.saturating_sub(Duration::from_millis(3)));
                }
            }
            // How often the background needs the timer; `None` when nothing of it moves.
            let bg_interval_ms = if !bg_moving {
                None
            } else if s.media_frames.len() > 1 {
                Some(55)
            } else if s.live_bg.is_some() && s.media_frames.is_empty() {
                s.frame_governor.interval().map(|d| d.as_millis() as u64)
            } else {
                None
            };
            let anim_active = win_visible && fx_on && (welcome_open || plugins_demo_open);
            let cursor = input::get_cursor_pos();
            // shortcut: hover animations of an unfocused window are noticed on the next tick (up to 250 ms).
            let need_hi_res = s.pick_mode != PickMode::None
                || input::is_point_in_own_window(cursor.0, cursor.1)
                || (fx_on && s.hud.as_ref().is_some_and(|h| h.is_visible()))
                || (win_visible && (win_focused || anim_active || u.window().has_active_animations()));
            if need_hi_res != hi_res.is_some() {
                hi_res = need_hi_res.then(input::HighResTimerGuard::new);
            }
            // Nothing on screen to update, so engine progress needs no fast refresh.
            let off_screen = !win_visible && s.pick_mode == PickMode::None && s.hud.is_none();
            // Monitor-Hz interval for Welcome/plugin demos, 33ms active, the background's own rate when focused, 250ms idle, 400ms hidden (200ms while busy).
            let want = if anim_active {
                live_interval_ms
            } else if off_screen && (active || s.update_downloading || s.cloud_downloading_id.is_some()) {
                200
            } else if active
                || bench_running
                || s.pick_mode != PickMode::None
                || s.is_capturing_any_key()
                || s.toast_until.is_some()
                || s.pending_macro_load.is_some()
                || s.update_checking
                || s.update_downloading
                || s.cloud_downloading_id.is_some()
            {
                33
            } else if let (true, Some(ms)) = (win_focused, bg_interval_ms) {
                ms
            } else if win_visible {
                250
            } else {
                400
            };
            drop(s);
            // A crash, shutdown or "End task" gives no chance to save, so keep the draft up to date.
            if last_draft_check.elapsed() >= Duration::from_secs(2) {
                last_draft_check = Instant::now();
                let sig = macro_signature(&lock_or_recover(&e.macro_doc));
                if sig != draft_sig {
                    draft_sig = sig;
                    callbacks::macro_library::persist_draft(&e, &st.borrow());
                }
            }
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
