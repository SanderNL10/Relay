use crate::*;

pub(crate) fn start_periodic_timer(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>, tray: &Rc<TrayHandle>) -> Rc<Timer> {
    // Periodic timer (25ms): tray events, live stats, pulse animation, coordinate pick, key capture, toast
    let timer = Rc::new(Timer::default());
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
            let mut s = st.borrow_mut();

            // 0. Process system tray events
            while let Ok(ev) = tr.rx.try_recv() {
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
                        let hud_on = e.config.lock().unwrap().safety.hud_enabled;
                        if hud_on {
                            ensure_hud(uw.clone(), e.clone(), &mut s, true);
                        }
                    }
                    TrayEvent::ToggleClicker => e.toggle_clicker(),
                    TrayEvent::ToggleHud => {
                        let show = {
                            let mut c = e.config.lock().unwrap();
                            c.safety.hud_enabled = !c.safety.hud_enabled;
                            storage::save_config(&c);
                            c.safety.hud_enabled
                        };
                        ensure_hud(uw.clone(), e.clone(), &mut s, show);
                        sync_all(&u, &e, &s, false);
                    }
                    TrayEvent::Exit => {
                        if let Some(h) = s.hud.as_ref() {
                            let _ = h.hide();
                        }
                        tr.shutdown();
                        let _ = slint::quit_event_loop();
                        return;
                    }
                }
            }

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
            if let Some(until) = s.update_confirm_until {
                if now_t >= until {
                    s.update_confirm_until = None;
                    sync_update_ui(&u, &s);
                }
            }
            // Test pad stats are refreshed here at timer rate instead of per click.
            if s.test_pad_live {
                let cutoff = now_t
                    .checked_sub(Duration::from_secs(1))
                    .unwrap_or(now_t);
                while matches!(s.test_pad_times.front(), Some(&t) if t < cutoff) {
                    s.test_pad_times.pop_front();
                }
                let clicks = s.test_pad_clicks;
                let cps = s.test_pad_times.len() as f64;
                u.set_test_pad_clicks(clicks.min(i32::MAX as u32) as i32);
                u.set_test_pad_cps(format!("{:.1}", cps).into());
                let n = s.test_pad_times.len();
                if n >= 2 {
                    let last = s.test_pad_times[n - 1];
                    let prev = s.test_pad_times[n - 2];
                    let ms = last.duration_since(prev).as_secs_f64() * 1000.0;
                    let ms_str = if ms >= 100.0 {
                        format!("{:.0} ms", ms)
                    } else {
                        format!("{:.1} ms", ms)
                    };
                    u.set_test_pad_ms(ms_str.into());
                    s.test_pad_ms_shown = true;
                } else if n == 1 && s.test_pad_ms_shown {
                    s.test_pad_ms_shown = false;
                    u.set_test_pad_ms("".into());
                }
                if s.test_pad_times.is_empty() {
                    s.test_pad_live = false;
                    u.set_test_pad_cps("0.0".into());
                    if s.test_pad_ms_shown {
                        s.test_pad_ms_shown = false;
                        u.set_test_pad_ms("".into());
                    }
                }
            }
            let flash_active = s
                .test_pad_flash_until
                .map(|until| now_t < until)
                .unwrap_or(false);
            if flash_active {
                if !s.test_pad_flash_shown && u.global::<Fx>().get_on() {
                    s.test_pad_flash_shown = true;
                    u.set_test_pad_flash(true);
                }
            } else if s.test_pad_flash_shown || s.test_pad_flash_until.take().is_some() {
                s.test_pad_flash_shown = false;
                s.test_pad_flash_until = None;
                u.set_test_pad_flash(false);
            }

            // 1b. Updater background events
            while let Ok(ev) = s.update_rx.try_recv() {
                match ev {
                    UpdateEvent::CheckDone { manual, result } => {
                        s.update_busy = false;
                        match result {
                            Ok(Some(info)) => {
                                s.update_status = format!("{} is out", info.tag);
                                let tag = info.tag.clone();
                                s.update_available = Some(info);
                                if manual {
                                    show_toast(&u, &mut s, format!("Update available: {tag}"));
                                }
                            }
                            Ok(None) => {
                                s.update_available = None;
                                s.update_status =
                                    format!("Up to date (v{})", updater::CURRENT_VERSION);
                                if manual {
                                    show_toast(&u, &mut s, "You're on the latest version");
                                }
                            }
                            Err(err) => {
                                if manual {
                                    s.update_status = err.clone();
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
                        let dl_mb = downloaded_bytes as f64 / (1024.0 * 1024.0);
                        s.update_status = if total_bytes > 0 {
                            let tot_mb = total_bytes as f64 / (1024.0 * 1024.0);
                            format!(
                                "Downloading... {:.1} / {:.1} MB ({:.0}%)",
                                dl_mb,
                                tot_mb,
                                (pct * 100.0).round()
                            )
                        } else {
                            format!("Downloading... {:.1} MB", dl_mb)
                        };
                        u.set_update_status_text(s.update_status.as_str().into());
                    }
                    UpdateEvent::DownloadDone(res) => {
                        s.update_busy = false;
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
                                        s.update_status = err.clone();
                                        show_toast(&u, &mut s, err);
                                    }
                                }
                            }
                            Err(err) => {
                                s.update_status = err.clone();
                                show_toast(&u, &mut s, err);
                            }
                        }
                        sync_update_ui(&u, &s);
                    }
                }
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
                                c.clicker.multi_points.remove(idx);
                                storage::save_config(&c);
                                true
                            } else {
                                false
                            }
                        };
                        if removed {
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
                        (PickMode::ColorImage | PickMode::ColorArea, _) => "Capture cancelled".to_string(),
                        (_, 0) => "Spot select closed".to_string(),
                        (PickMode::FixedClick, _) => "Spot saved".to_string(),
                        (_, n) => format!("Added {n} {}", if n == 1 { "spot" } else { "spots" }),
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
                                show_toast(&u, &mut s, "Drag a bigger area");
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
                                show_toast(&u, &mut s, format!("Area set: {aw}x{ah}"));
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
                                    show_toast(&u, &mut s, format!("Cut out object ({tw}×{th})"));
                                    drop(s);
                                    cleanup.finish(&u, &st);
                                    sync_all(&u, &e, &st.borrow(), true);
                                    return;
                                } else {
                                    refresh_pick_overlay(&e, &s);
                                }
                            } else {
                                show_toast(&u, &mut s, "No object here — drag a box");
                                refresh_pick_overlay(&e, &s);
                            }
                        } else if aw < color_scan::MIN_TEMPLATE_DIM as i32
                            || ah < color_scan::MIN_TEMPLATE_DIM as i32
                        {
                            show_toast(&u, &mut s, "Drag a bigger box (min 10x10)");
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
                            let msg = if cutout {
                                format!("Cut out object ({tw}×{th})")
                            } else {
                                format!("Captured {tw}×{th} image")
                            };
                            show_toast(&u, &mut s, msg);
                            drop(s);
                            cleanup.finish(&u, &st);
                            sync_all(&u, &e, &st.borrow(), true);
                            return;
                        } else {
                            let cleanup = take_pick_cleanup(&mut s);
                            show_toast(&u, &mut s, "Couldn't capture image");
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
                    if !s.pick_armed {
                        if !down {
                            s.pick_armed = true;
                        }
                    } else if down {
                        let (px, py) = get_cursor_pos();
                        s.pick_armed = false;
                        // The overlay is our own window; without it, ignore clicks on Relay itself.
                        if s.pick_overlay.is_some() || !is_point_in_own_window(px, py) {
                            s.pick_placed += 1;
                            sfx::play(sfx::Sound::Tap);
                            match s.pick_mode {
                                PickMode::FixedClick => {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 1;
                                    c.clicker.fixed_x = px;
                                    c.clicker.fixed_y = py;
                                    storage::save_config(&c);
                                }
                                PickMode::MultiClick => {
                                    let mut c = e.config.lock().unwrap();
                                    c.clicker.target_mode = 2;
                                    c.clicker.multi_points.push((px, py));
                                    storage::save_config(&c);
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
                                    storage::save_last_macro(&d);
                                    s.selected_step = Some(d.steps.len() - 1);
                                }
                                PickMode::EditStepClick => {
                                    if let Some(idx) = s.selected_step {
                                        let mut d = e.macro_doc.lock().unwrap();
                                        if let Some(step) = d.steps.get_mut(idx) {
                                            step.x = px;
                                            step.y = py;
                                        }
                                        storage::save_last_macro(&d);
                                    }
                                    // Moving one step is a single pick.
                                    end_pick(&u, &mut s);
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!("Updated step click ({px}, {py})"),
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
                            if vk == 0x1B && mods == 0 {
                                show_toast(&u, &mut s, "Hotkey rebind cancelled");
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
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!(
                                            "{} is already bound to another action",
                                            format_hotkey(vk, mods)
                                        ),
                                    );
                                } else {
                                    {
                                        let mut c = e.config.lock().unwrap();
                                        match slot {
                                            0 => c.hotkeys.clicker_toggle = bind,
                                            1 => c.hotkeys.macro_record = bind,
                                            2 => c.hotkeys.macro_play = bind,
                                            4 => c.hotkeys.color_toggle = bind,
                                            _ => c.hotkeys.emergency_stop = bind,
                                        }
                                        storage::save_config(&c);
                                    }
                                    show_toast(
                                        &u,
                                        &mut s,
                                        format!("Hotkey set to {}", format_hotkey(vk, mods)),
                                    );
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.rebind_step_key {
                            s.rebind_step_key = false;
                            e.suppress_hotkeys.store(false, Ordering::Relaxed);
                            if vk != 0x1B {
                                if let Some(idx) = s.selected_step {
                                    let mut d = e.macro_doc.lock().unwrap();
                                    if let Some(step) = d.steps.get_mut(idx) {
                                        step.vk_code = vk;
                                        step.modifiers = mods;
                                    }
                                    storage::save_last_macro(&d);
                                }
                            }
                            sync_all(&u, &e, &s, false);
                            break;
                        } else if s.capture_keys {
                            if vk == 0x1B && mods == 0 {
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
                                storage::save_last_macro(&d);
                                d.steps.len() - 1
                            };
                            s.selected_step = Some(idx);
                            sync_all(&u, &e, &s, true);
                            break;
                        }
                    }
                }
            }

            // 4. Live stats & engine dirty updates
            let active = e.state.load(Ordering::Relaxed) != STATE_IDLE;
            let bench_running = e.bench.lock().map(|b| b.running).unwrap_or(false);
            let dirty = e.dirty_ui.swap(false, Ordering::Relaxed);
            if dirty {
                sync_all(&u, &e, &s, false);
            } else if active || bench_running {
                sync_live(&u, &e, &s);
            }

            // Idle in the tray: wake 10x/s instead of 40x/s (tray clicks still feel instant).
            let want = if active || bench_running || u.window().is_visible() {
                25
            } else {
                100
            };
            if let Some(t) = tw.upgrade() {
                if t.interval() != Duration::from_millis(want) {
                    t.set_interval(Duration::from_millis(want));
                }
            }
        });
    }

    timer
}
