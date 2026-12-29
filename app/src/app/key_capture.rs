//! Reads the next key press for a new macro step, a changed step or a new hotkey.

use crate::app::*;

pub(crate) fn is_cancel_key(vk: u32, mods: u32) -> bool {
    vk == 0x1B && mods == 0
}

pub(crate) fn poll_key_capture(u: &MainWindow, e: &Arc<Engine>, s: &mut UiState) {
    if !s.is_capturing_any_key() {
        return;
    }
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
                    show_toast(u, s, Note::Info, i18n::t("settings_toast_rebind_cancelled"));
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
                            u,
                            s,
                            Note::Warning,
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
                                u,
                                s,
                                Note::Done,
                                i18n::tf("settings_toast_hotkey_set", &[&hk_name]),
                            );
                        }
                    }
                }
                sync_all(u, e, &s, false);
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
                sync_all(u, e, &s, false);
                break;
            } else if s.capture_keys {
                if is_cancel_key(vk, mods) {
                    s.capture_keys = false;
                    e.suppress_hotkeys.store(false, Ordering::Relaxed);
                    sync_all(u, e, &s, false);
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
                sounds::play(sounds::Sound::Success);
                sync_all(u, e, &s, true);
                break;
            }
        }
    }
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
