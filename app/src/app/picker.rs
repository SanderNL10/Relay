//! Picking points and areas on screen: the banner, the markers and the clicks.

use crate::app::*;
use crate::system::input::current_modifiers;
use crate::system::pick_overlay::PickEvent;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    /// The engine's hotkey switch while a pick holds it, so every end path can give it back.
    static HELD_HOTKEYS: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

fn hold_hotkeys(e: &Engine) {
    e.suppress_hotkeys.store(true, Ordering::Relaxed);
    HELD_HOTKEYS.with_borrow_mut(|held| *held = Some(e.suppress_hotkeys.clone()));
}

fn release_hotkeys(still_capturing: bool) {
    if let Some(flag) = HELD_HOTKEYS.take() {
        flag.store(still_capturing, Ordering::Relaxed);
    }
}

/// Overlay banner line and the spots to mark for a pick mode.
pub(crate) fn pick_overlay_content(e: &Engine, mode: PickMode, placed: usize) -> (String, Vec<(i32, i32)>) {
    let c = e.config.lock().unwrap();
    let with_hint = |line: &str| format!("{line}{}{}", pick_overlay::BANNER_SPLIT, i18n::t("pick_finish_hint"));
    match mode {
        PickMode::FixedClick if c.clicker.target_mode == 1 => (
            with_hint(i18n::t("pick_fixed_set")),
            vec![(c.clicker.fixed_x, c.clicker.fixed_y)],
        ),
        PickMode::FixedClick => (with_hint(i18n::t("pick_fixed_empty")), vec![]),
        PickMode::MultiClick => {
            let n = c.clicker.multi_points.len();
            let line = if n == 0 {
                i18n::t("pick_multi_empty").to_string()
            } else {
                let unit = if n == 1 {
                    i18n::t("common_spot_one")
                } else {
                    i18n::t("common_spot_many")
                };
                i18n::tf("pick_multi_set", &[&n.to_string(), unit])
            };
            (line, c.clicker.multi_points.clone())
        }
        PickMode::MacroClick if placed > 0 => {
            let unit = if placed == 1 {
                i18n::t("common_click_one")
            } else {
                i18n::t("common_clicks")
            };
            // Only the clicks added in this session, numbered from 1.
            drop(c);
            let doc = lock_or_recover(&e.macro_doc);
            let steps = &doc.steps;
            let added = steps[steps.len().saturating_sub(placed)..].iter().map(|st| (st.x, st.y)).collect();
            (with_hint(&i18n::tf("pick_macro_set", &[&placed.to_string(), unit])), added)
        }
        PickMode::MacroClick => (with_hint(i18n::t("pick_macro_empty")), vec![]),
        PickMode::TriggerArea => (i18n::t("pick_color_area").into(), vec![]),
        PickMode::TriggerImage => (i18n::t("pick_color_image").into(), vec![]),
        _ => (i18n::t("pick_default").into(), vec![]),
    }
}

/// Returns the index of the closest spot within `radius` pixels of `(x, y)`.
pub(crate) fn find_spot_near(spots: &[(i32, i32)], x: i32, y: i32, radius: i32) -> Option<usize> {
    let r2 = i64::from(radius) * i64::from(radius);
    spots
        .iter()
        .enumerate()
        .filter_map(|(i, &(sx, sy))| {
            let dx = i64::from(sx - x);
            let dy = i64::from(sy - y);
            let d2 = dx * dx + dy * dy;
            (d2 <= r2).then_some((i, d2))
        })
        .min_by_key(|&(_, d2)| d2)
        .map(|(i, _)| i)
}

pub(crate) fn start_pick(u: &MainWindow, e: &Engine, s: &mut UiState, mode: PickMode) {
    // A running clicker, macro, or color watcher injects input that the picker
    // would read as real user clicks; stop everything before picking.
    e.stop_all();
    // Every picker also cancels key capture/rebind so typed keys cannot edit macro steps.
    crate::app::callbacks::macro_editor::cancel_capture(s, e);
    hold_hotkeys(e);
    pick_overlay::clear_events();
    s.capture_gen = s.capture_gen.wrapping_add(1);
    s.pick_mode = mode;
    s.pick_armed = false;
    s.pick_r_armed = false;
    s.pick_r_closing = false;
    s.pick_pulse = None;
    s.pick_placed = 0;
    s.color_area_first = None;
    s.color_drag_cur = None;
    s.color_hover_pt = None;
    s.color_hover_rect = None;
    s.pick_minimized = true;
    s.pick_hid_main = false;
    u.window().set_minimized(true);
    if s.pick_overlay.is_none() {
        s.pick_overlay = pick_overlay::PickOverlay::show();
    }
    refresh_pick_overlay(e, s);
}

pub(crate) fn refresh_pick_overlay(e: &Engine, s: &UiState) {
    if let Some(o) = &s.pick_overlay {
        let (mut title, spots) = pick_overlay_content(e, s.pick_mode, s.pick_placed);
        let mut drag_rect = None;
        if matches!(s.pick_mode, PickMode::TriggerArea | PickMode::TriggerImage) {
            if let (Some((x0, y0)), Some((x1, y1))) = (s.color_area_first, s.color_drag_cur) {
                let (l, t, r, b) = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
                let (w, h) = (r - l, b - t);
                if s.pick_mode == PickMode::TriggerImage && w < 8 && h < 8 {
                    drag_rect = s.color_hover_rect;
                    if let Some((hl, ht, hr, hb)) = drag_rect {
                        title = i18n::tf("pick_color_hover", &[&(hr - hl).to_string(), &(hb - ht).to_string()]);
                    }
                } else {
                    title = i18n::tf("pick_drag_size", &[&w.to_string(), &h.to_string()]);
                    drag_rect = Some((l, t, r, b));
                }
            } else if s.pick_mode == PickMode::TriggerImage {
                drag_rect = s.color_hover_rect;
                if let Some((hl, ht, hr, hb)) = drag_rect {
                    title = i18n::tf("pick_color_hover", &[&(hr - hl).to_string(), &(hb - ht).to_string()]);
                }
            }
        }
        let selected_spot = if s.pick_mode == PickMode::MultiClick && s.dragging_spot.is_none() {
            s.selected_spot
        } else {
            None
        };
        let pulse = s.pick_pulse.and_then(|(at, since)| {
            let t = since.elapsed().as_secs_f32() / pick_overlay::PULSE_TIME.as_secs_f32();
            (t < 1.0).then_some((at, t))
        });
        o.update_with_spot_bar(&title, &spots, drag_rect, selected_spot, pulse);
    }
}

pub(crate) struct PickCleanup {
    overlay: Option<pick_overlay::PickOverlay>,
    spot_gear: Option<SpotGearWindow>,
    restore_hud: bool,
    show_main: bool,
    unminimize_main: bool,
}

impl PickCleanup {
    /// Runs Win32/Slint window teardown & restore AFTER any `RefCell<UiState>` borrow is dropped.
    pub(crate) fn finish(self, u: &MainWindow, st: &RefCell<UiState>) {
        if let Some(sg) = self.spot_gear {
            let _ = sg.hide();
        }
        drop(self.overlay);
        if self.restore_hud {
            if let Some(h) = st.borrow().hud.as_ref() {
                h.show();
            }
        }
        if self.show_main {
            let _ = u.show();
            input::set_own_windows_transitions_disabled(false);
        } else if self.unminimize_main {
            u.window().set_minimized(false);
            let _ = u.show();
        }
    }
}

pub(crate) fn take_pick_cleanup(s: &mut UiState) -> PickCleanup {
    s.capture_gen = s.capture_gen.wrapping_add(1);
    s.pick_mode = PickMode::None;
    s.pick_armed = false;
    s.pick_r_armed = false;
    s.pick_r_closing = false;
    s.pick_pulse = None;
    s.color_area_first = None;
    s.color_drag_cur = None;
    s.color_hover_pt = None;
    s.color_hover_rect = None;
    s.selected_spot = None;
    s.dragging_spot = None;
    release_hotkeys(s.is_capturing_any_key());
    pick_overlay::clear_events();
    let spot_gear = s.spot_gear.take();
    let overlay = s.pick_overlay.take();
    s.color_snapshot.take();
    let restore_hud = std::mem::replace(&mut s.pick_hid_hud, false);
    let show_main = std::mem::replace(&mut s.pick_hid_main, false);
    let unminimize_main = std::mem::replace(&mut s.pick_minimized, false);
    PickCleanup {
        overlay,
        spot_gear,
        restore_hud,
        show_main,
        unminimize_main,
    }
}

pub(crate) fn end_pick(u: &MainWindow, s: &mut UiState) {
    let c = take_pick_cleanup(s);
    if let Some(sg) = c.spot_gear {
        let _ = sg.hide();
    }
    drop(c.overlay);
    if c.restore_hud {
        if let Some(h) = s.hud.as_ref() {
            h.show();
        }
    }
    if c.show_main {
        let _ = u.show();
        input::set_own_windows_transitions_disabled(false);
    } else if c.unminimize_main {
        u.window().set_minimized(false);
        let _ = u.show();
    }
}

/// Reads the clicks while a picker is open. It stays open for more picks until Enter, Esc or
/// right-click; with Multi-Spot, right-clicking a spot deletes that spot instead.
/// Returns `None` when the picker closed and the window was already refreshed.
pub(crate) fn poll_picker<'a>(
    u: &MainWindow,
    e: &Arc<Engine>,
    st: &'a Rc<RefCell<UiState>>,
    mut s: RefMut<'a, UiState>,
) -> Option<RefMut<'a, UiState>> {
    if s.pick_mode == PickMode::None {
        return Some(s);
    }
    // Every tick: other code may have switched hotkeys back on, and the image pick skips `start_pick`.
    hold_hotkeys(e);
    // The hotkey thread is paused, so the emergency stop is read here.
    let stop_key = lock_or_recover(&e.config).hotkeys.emergency_stop;
    let mut finish = stop_key.vk != 0
        && is_vk_down(stop_key.vk as i32)
        && current_modifiers() & stop_key.modifiers == stop_key.modifiers;
    if finish {
        e.stop_all();
    }
    if let Some((_, since)) = s.pick_pulse {
        // The last refresh runs after the pulse ended and wipes it.
        if since.elapsed() >= pick_overlay::PULSE_TIME {
            s.pick_pulse = None;
        }
        refresh_pick_overlay(e, &s);
    }
    pick_overlay::set_typing_window(gear_rect(&s).is_some());
    let has_overlay = s.pick_overlay.as_ref().is_some_and(|o| o.takes_clicks());
    let has_key_hook = s.pick_overlay.as_ref().is_some_and(|o| o.takes_keys());
    // Taken even without clicks: a hidden overlay's hook still swallows Enter and Esc.
    let mut events = pick_overlay::take_events();
    if !has_overlay {
        events.extend(poll_mouse(&mut s));
    }
    if !has_key_hook && (is_vk_down(0x1B) || is_vk_down(0x0D)) {
        events.push_back(PickEvent::Finish);
    }
    for event in events {
        if finish || s.pick_mode == PickMode::None {
            break;
        }
        match handle_event(u, e, st, &mut s, event) {
            Step::Stay => {}
            Step::Finish => finish = true,
            Step::Close { cleanup, sync } => {
                drop(s);
                cleanup.finish(u, st);
                if sync {
                    sync_all(u, e, &st.borrow(), true);
                }
                return None;
            }
        }
    }
    if finish {
        let (mode, placed) = (s.pick_mode, s.pick_placed);
        let cleanup = take_pick_cleanup(&mut s);
        if placed > 0 {
            sounds::play(sounds::Sound::Success);
        }
        let msg = match (mode, placed) {
            (PickMode::TriggerImage | PickMode::TriggerArea, _) => {
                i18n::t("trigger_toast_capture_cancelled").to_string()
            }
            (_, 0) => i18n::t("pick_closed").to_string(),
            (PickMode::FixedClick, _) => i18n::t("pick_saved").to_string(),
            (mode, n) => {
                let unit = i18n::t(match (mode, n) {
                    (PickMode::MacroClick, 1) => "common_click_one",
                    (PickMode::MacroClick, _) => "common_clicks",
                    (_, 1) => "common_spot_one",
                    _ => "common_spot_many",
                });
                i18n::tf("pick_added", &[&n.to_string(), unit])
            }
        };
        show_toast(u, &mut s, Note::Done, msg);
        drop(s);
        cleanup.finish(u, st);
        sync_all(u, e, &st.borrow(), true);
        return None;
    }
    track_pointer(e, &mut s);
    Some(s)
}

/// What one click or key does to the picker.
enum Step {
    Stay,
    Finish,
    /// The pick is over and its windows still need tearing down.
    Close { cleanup: PickCleanup, sync: bool },
}

/// Edge detection for when no overlay can queue clicks.
fn poll_mouse(s: &mut UiState) -> VecDeque<PickEvent> {
    let mut events = VecDeque::new();
    let (x, y) = get_cursor_pos();
    let down = is_vk_down(pick_overlay::button_vk(true));
    if !down && !s.pick_armed {
        s.pick_armed = true;
        events.push_back(PickEvent::LeftUp(x, y));
    } else if down && s.pick_armed {
        s.pick_armed = false;
        events.push_back(PickEvent::LeftDown(x, y));
    }
    if !is_vk_down(pick_overlay::button_vk(false)) {
        if std::mem::replace(&mut s.pick_r_closing, false) {
            events.push_back(PickEvent::RightUp(x, y));
        }
        s.pick_r_armed = true;
    } else if std::mem::replace(&mut s.pick_r_armed, false) {
        s.pick_r_closing = true;
    }
    events
}

fn rect_contains((l, t, r, b): (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= l && x < r && y >= t && y < b
}

/// Screen rect of the spot settings window while it is shown.
fn gear_rect(s: &UiState) -> Option<(i32, i32, i32, i32)> {
    let w = s.spot_gear.as_ref()?.window();
    if !w.is_visible() {
        return None;
    }
    let (p, size) = (w.position(), w.size());
    Some((p.x, p.y, p.x + size.width as i32, p.y + size.height as i32))
}

fn handle_event(
    u: &MainWindow,
    e: &Arc<Engine>,
    st: &Rc<RefCell<UiState>>,
    s: &mut UiState,
    event: PickEvent,
) -> Step {
    let area_mode = matches!(s.pick_mode, PickMode::TriggerArea | PickMode::TriggerImage);
    match event {
        PickEvent::Finish => Step::Finish,
        PickEvent::RightUp(x, y) => {
            if gear_rect(s).is_some_and(|r| rect_contains(r, x, y)) {
                Step::Stay
            } else if s.pick_mode == PickMode::MultiClick && remove_spot_at(e, s, x, y) {
                Step::Stay
            } else {
                Step::Finish
            }
        }
        PickEvent::LeftDown(x, y) => {
            if gear_rect(s).is_some_and(|r| rect_contains(r, x, y)) {
                return Step::Stay;
            }
            if area_mode {
                // Frozen screenshot: press starts a box, release captures it.
                s.color_area_first = Some((x, y));
                s.color_drag_cur = Some((x, y));
                refresh_pick_overlay(e, s);
            } else if s.dragging_spot.is_none()
                // The overlay is our own window; without it, ignore clicks on Relay itself.
                && (s.pick_overlay.is_some() || !is_point_in_own_window(x, y))
            {
                return place_click(u, e, st, s, x, y);
            }
            Step::Stay
        }
        PickEvent::LeftUp(x, y) => {
            if area_mode {
                if let Some(first) = s.color_area_first.take() {
                    s.color_drag_cur = None;
                    return finish_area(u, e, s, first, (x, y));
                }
            } else if let Some(idx) = s.dragging_spot {
                // A plain click on the Move icon releases on the bar and leaves the spot alone.
                if !on_spot_bar(e, s, idx, x, y) {
                    move_spot(e, idx, x, y);
                }
                drop_spot(e, s, idx);
            }
            Step::Stay
        }
    }
}

/// Follows the cursor between clicks: spot dragging, box dragging and hover preview.
fn track_pointer(e: &Arc<Engine>, s: &mut UiState) {
    let (px, py) = get_cursor_pos();
    if let Some(idx) = s.dragging_spot {
        if !is_vk_down(pick_overlay::button_vk(true)) {
            drop_spot(e, s, idx);
        } else if move_spot(e, idx, px, py) {
            refresh_pick_overlay(e, s);
        }
    } else if s.color_area_first.is_some() {
        if s.color_drag_cur != Some((px, py)) {
            s.color_drag_cur = Some((px, py));
            refresh_pick_overlay(e, s);
        }
    } else if s.pick_mode == PickMode::TriggerImage {
        // Live hover auto-select preview on frozen screenshot.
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
                refresh_pick_overlay(e, s);
            }
        }
    }
}

/// Moves a Multi-Spot point; true when it changed.
fn move_spot(e: &Engine, idx: usize, x: i32, y: i32) -> bool {
    let mut c = e.config.lock().unwrap();
    c.clicker.ensure_multi_spots();
    match c.clicker.multi_points.get_mut(idx) {
        Some(pt) if *pt != (x, y) => *pt = (x, y),
        _ => return false,
    }
    if let Some(ms) = c.clicker.multi_spots.get_mut(idx) {
        ms.x = x;
        ms.y = y;
    }
    true
}

/// Ends a drag and keeps the spot selected so the 5-icon bar reappears above it.
fn drop_spot(e: &Engine, s: &mut UiState, idx: usize) {
    storage::save_config(&e.config.lock().unwrap());
    s.dragging_spot = None;
    s.selected_spot = Some(idx);
    refresh_pick_overlay(e, s);
}

fn on_spot_bar(e: &Engine, s: &UiState, idx: usize, x: i32, y: i32) -> bool {
    let Some(ov) = s.pick_overlay.as_ref() else { return false };
    let (vx, vy, vw, vh) = ov.bounds();
    let Some(&(sx, sy)) = e.config.lock().unwrap().clicker.multi_points.get(idx) else { return false };
    let rect = pick_overlay::compute_spot_bar_rect_for_dpi(sx, sy, vx, vy, vw, vh, ov.dpi());
    rect_contains(rect, x, y)
}

/// Deletes the spot under a right-click; false when there is none.
fn remove_spot_at(e: &Engine, s: &mut UiState, x: i32, y: i32) -> bool {
    let removed = {
        let mut c = e.config.lock().unwrap();
        find_spot_near(&c.clicker.multi_points, x, y, 28).inspect(|&idx| {
            c.clicker.ensure_multi_spots();
            if idx < c.clicker.multi_spots.len() {
                c.clicker.multi_spots.remove(idx);
            }
            c.clicker.sync_multi_points_from_spots();
            storage::save_config(&c);
        })
    };
    let Some(idx) = removed else { return false };
    if s.selected_spot == Some(idx) {
        s.selected_spot = None;
    } else if let Some(sel) = s.selected_spot {
        if sel > idx {
            s.selected_spot = Some(sel - 1);
        }
    }
    sounds::play(sounds::Sound::Stop);
    refresh_pick_overlay(e, s);
    true
}

/// Saves the box dragged (or the object clicked) on the frozen screenshot.
fn finish_area(
    u: &MainWindow,
    e: &Arc<Engine>,
    s: &mut UiState,
    (x0, y0): (i32, i32),
    (px, py): (i32, i32),
) -> Step {
    let ax = x0.min(px);
    let ay = y0.min(py);
    let aw = (px - x0).abs();
    let ah = (py - y0).abs();
    if s.pick_mode == PickMode::TriggerArea {
        if aw < 8 || ah < 8 {
            show_toast(u, s, Note::Warning, i18n::t("trigger_toast_area_too_small"));
            refresh_pick_overlay(e, s);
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
            let cleanup = take_pick_cleanup(s);
            sounds::play(sounds::Sound::Success);
            show_toast(
                u,
                s,
                Note::Done,
                i18n::tf(
                    "trigger_toast_area_set",
                    &[&aw.to_string(), &ah.to_string()],
                ),
            );
            return Step::Close { cleanup, sync: true };
        }
    } else if aw < 8 && ah < 8 {
        // Single click on frozen screen: auto-select & cut out the object under cursor.
        // A tap can land before the hover preview followed it.
        let hover = s.color_hover_rect.filter(|&r| rect_contains(r, x0, y0));
        let auto_rect = hover.or_else(|| {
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
                let _ = screen_trigger::save_template(&tmpl);
                *e.color_template.lock().unwrap() = Some(Arc::new(tmpl));
                let cleanup = take_pick_cleanup(s);
                sounds::play(sounds::Sound::Success);
                show_toast(
                    u,
                    s,
                    Note::Done,
                    i18n::tf(
                        "trigger_toast_cutout",
                        &[&tw.to_string(), &th.to_string()],
                    ),
                );
                return Step::Close { cleanup, sync: true };
            } else {
                refresh_pick_overlay(e, s);
            }
        } else {
            show_toast(u, s, Note::Warning, i18n::t("trigger_toast_no_object"));
            refresh_pick_overlay(e, s);
        }
    } else if aw < screen_trigger::MIN_TEMPLATE_DIM as i32
        || ah < screen_trigger::MIN_TEMPLATE_DIM as i32
    {
        show_toast(u, s, Note::Warning, i18n::t("trigger_toast_box_too_small"));
        refresh_pick_overlay(e, s);
    } else if let Some((tmpl, cutout)) = s
        .color_snapshot
        .as_ref()
        .and_then(|snap| snap.crop_template_auto_trim(ax, ay, aw, ah))
    {
        let (tw, th) = (tmpl.w, tmpl.h);
        let _ = screen_trigger::save_template(&tmpl);
        *e.color_template.lock().unwrap() = Some(Arc::new(tmpl));
        let cleanup = take_pick_cleanup(s);
        sounds::play(sounds::Sound::Success);
        let tw_s = tw.to_string();
        let th_s = th.to_string();
        let msg = if cutout {
            i18n::tf("trigger_toast_cutout", &[&tw_s, &th_s])
        } else {
            i18n::tf("trigger_toast_captured", &[&tw_s, &th_s])
        };
        show_toast(u, s, Note::Done, msg);
        return Step::Close { cleanup, sync: true };
    } else {
        let cleanup = take_pick_cleanup(s);
        show_toast(u, s, Note::Error, i18n::t("trigger_toast_capture_image_failed"));
        return Step::Close { cleanup, sync: false };
    }
    Step::Stay
}

/// One left click in a click-placing mode.
fn place_click(
    u: &MainWindow,
    e: &Arc<Engine>,
    st: &Rc<RefCell<UiState>>,
    s: &mut UiState,
    px: i32,
    py: i32,
) -> Step {
    match s.pick_mode {
        PickMode::FixedClick => {
            s.pick_placed += 1;
            sounds::play(sounds::Sound::Tap);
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
                let rect = pick_overlay::compute_spot_bar_rect_for_dpi(
                    sx, sy, vx, vy, vw, vh, dpi,
                );
                pick_overlay::hit_test_spot_bar(rect, px, py)
                    .map(|act| (idx, act))
            });
            if let Some((idx, act)) = bar_hit {
                sounds::play(sounds::Sound::Tap);
                match act {
                    pick_overlay::SpotBarAction::Gear => {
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
                                            pick_overlay::apply_spot_order(&mut c.clicker.multi_spots, i, order);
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
                                crate::plugins::themes::apply_palette(sg.global::<crate::Mac>(), &crate::plugins::themes::active_palette(&lock_or_recover(&e.config)));
                                let _ = sg.show();
                            }
                        }
                    }
                    pick_overlay::SpotBarAction::Copy => {
                        let mut c = lock_or_recover(&e.config);
                        c.clicker.ensure_multi_spots();
                        s.copied_spot = c.clicker.multi_spots.get(idx).cloned();
                        show_toast(u, s, Note::Done, i18n::t("spot_copied"));
                    }
                    pick_overlay::SpotBarAction::Paste => {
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
                            show_toast(u, s, Note::Done, i18n::t("spot_pasted"));
                        }
                    }
                    pick_overlay::SpotBarAction::Move => {
                        s.dragging_spot = Some(idx);
                    }
                    pick_overlay::SpotBarAction::Trash => {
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
                        sounds::play(sounds::Sound::Stop);
                    }
                }
            } else {
                let mut c = e.config.lock().unwrap();
                c.clicker.ensure_multi_spots();
                if let Some(hit_idx) = find_spot_near(&c.clicker.multi_points, px, py, 24) {
                    sounds::play(sounds::Sound::Tap);
                    s.selected_spot = Some(hit_idx);
                } else {
                    s.pick_placed += 1;
                    sounds::play(sounds::Sound::Tap);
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
            drop(d);
            s.pick_placed += 1;
            sounds::play(sounds::Sound::Success);
            if lock_or_recover(&e.config).safety.effects {
                s.pick_pulse = Some(((px, py), Instant::now()));
            }
        }
        PickMode::EditStepClick => {
            sounds::play(sounds::Sound::Success);
            if let Some(idx) = s.selected_step {
                let mut d = e.macro_doc.lock().unwrap();
                if let Some(step) = d.steps.get_mut(idx) {
                    step.x = px;
                    step.y = py;
                }
            }
            // Moving one step is a single pick.
            end_pick(u, s);
            show_toast(
                u,
                s,
                Note::Done,
                i18n::tf(
                    "macro_toast_updated_step_click",
                    &[&px.to_string(), &py.to_string()],
                ),
            );
            sync_all(u, e, s, true);
        }
        PickMode::TriggerArea | PickMode::TriggerImage | PickMode::None => {}
    }
    refresh_pick_overlay(e, s);
    Step::Stay
}

#[cfg(test)]
mod tests {
    #[test]
    fn rect_contains_is_half_open_and_handles_negative_screens() {
        let r = (-1920, -100, -1640, 200);
        assert!(super::rect_contains(r, -1920, -100));
        assert!(!super::rect_contains(r, -1640, 0));
        assert!(!super::rect_contains(r, -1700, 200));
    }
}
