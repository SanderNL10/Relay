//! Update checks and the What's new screen.

use crate::app::*;

pub(crate) fn wire_updates(ui: &MainWindow, eng: &Arc<Engine>, state: &Rc<RefCell<UiState>>) {
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_update_notify(move || {
            sounds::play(sounds::Sound::Tap);
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.update_notifications = !c.safety.update_notifications;
                storage::save_config(&c);
                c.safety.update_notifications
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    Note::Done,
                    if enabled {
                        i18n::t("settings_toast_update_notify_on")
                    } else {
                        i18n::t("settings_toast_update_notify_off")
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let e = eng.clone();
        let st = state.clone();
        ui.on_toggle_whats_new_after_update(move || {
            sounds::play(sounds::Sound::Tap);
            let enabled = {
                let mut c = e.config.lock().unwrap();
                c.safety.show_whats_new_after_update = !c.safety.show_whats_new_after_update;
                storage::save_config(&c);
                c.safety.show_whats_new_after_update
            };
            if let Some(u) = uw.upgrade() {
                let mut s = st.borrow_mut();
                show_toast(
                    &u,
                    &mut s,
                    Note::Done,
                    if enabled {
                        i18n::t("settings_toast_whats_new_on")
                    } else {
                        i18n::t("settings_toast_whats_new_off")
                    },
                );
                sync_all(&u, &e, &s, false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_open_whats_new(move || {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                sync_update_ui(&u, &st.borrow());
                u.set_whats_new_open(true);
            }
        });
    }
    {
        let uw = ui.as_weak();
        ui.on_close_whats_new(move || {
            sounds::play(sounds::Sound::Tap);
            if let Some(u) = uw.upgrade() {
                u.set_whats_new_open(false);
            }
        });
    }
    {
        let uw = ui.as_weak();
        let st = state.clone();
        ui.on_update_action(move || {
            sounds::play(sounds::Sound::Tap);
            let Some(u) = uw.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();
            if s.update_checking || s.update_downloading {
                return;
            }
            if let Some(info) = s.update_available.clone() {
                let now = Instant::now();
                let armed = matches!(s.update_confirm_until, Some(until) if now < until);
                if !armed {
                    s.update_confirm_until = Some(now + Duration::from_secs(6));
                    show_toast(
                        &u,
                        &mut s,
                        Note::Question,
                        i18n::tf("update_toast_confirm", &[&info.tag]),
                    );
                    sync_update_ui(&u, &s);
                    return;
                }
                s.update_confirm_until = None;
                s.update_downloading = true;
                s.update_status = Some(i18n::tf("update_status_downloading", &[&info.tag]));
                u.set_update_progress(0.0);
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let tx_p = tx.clone();
                        let res = updater::download_and_stage_update(&info, move |dl, tot| {
                            let pct = if tot > 0 {
                                (dl as f32 / tot as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let _ = tx_p.send(UpdateEvent::Progress {
                                pct,
                                downloaded_bytes: dl,
                                total_bytes: tot,
                            });
                        });
                        let _ = tx.send(UpdateEvent::DownloadDone(res));
                    });
            } else {
                s.update_checking = true;
                s.update_status = Some(i18n::t("update_status_checking").to_string());
                sync_update_ui(&u, &s);
                let tx = s.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let res = updater::check_latest_release();
                        let _ = tx.send(UpdateEvent::CheckDone {
                            manual: true,
                            result: res,
                        });
                    });
            }
        });
    }
}
