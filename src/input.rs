use eframe::egui;

use crate::scrcpy_protocol::{
    AMETA_CTRL_ON, AMETA_NONE, AMETA_SHIFT_ON, AMOTION_EVENT_ACTION_DOWN,
    AMOTION_EVENT_ACTION_MOVE, AMOTION_EVENT_ACTION_UP, KEYCODE_A, KEYCODE_C, KEYCODE_DEL,
    KEYCODE_DPAD_DOWN, KEYCODE_DPAD_LEFT, KEYCODE_DPAD_RIGHT, KEYCODE_DPAD_UP, KEYCODE_ENTER,
    KEYCODE_FORWARD_DEL, KEYCODE_MOVE_END, KEYCODE_MOVE_HOME, KEYCODE_PAGE_DOWN, KEYCODE_PAGE_UP,
    KEYCODE_TAB, KEYCODE_X,
};
use crate::session::CastSession;

/// Tracks active touch-drag state so we never leave a stuck finger down on Android.
#[derive(Debug, Default, Clone)]
pub struct TouchInputState {
    pub is_down: bool,
    pub last_device_pos: Option<(i32, i32, u16, u16)>,
}

/// Maps a screen pointer position strictly inside `dest_rect` to raw Android video pixel
/// coordinates `(x, y, raw_w, raw_h)`, applying the exact inverse GPU UV rotation of
/// `paint_rotated_texture`.
///
/// Returns `None` if `pos` is outside `dest_rect` (e.g. black letterbox margins) or if
/// video dimensions are invalid.
pub fn map_screen_pos_to_device(
    pos: egui::Pos2,
    dest_rect: egui::Rect,
    raw_w: u32,
    raw_h: u32,
    quarter_turns: u8,
) -> Option<(i32, i32, u16, u16)> {
    if !dest_rect.contains(pos) {
        return None;
    }
    map_screen_pos_clamped(pos, dest_rect, raw_w, raw_h, quarter_turns)
}

/// Maps a screen pointer position clamped to `dest_rect` bounds to raw Android pixel
/// coordinates, used while dragging so edge swipes stay smooth and release cleanly.
pub fn map_screen_pos_clamped(
    pos: egui::Pos2,
    dest_rect: egui::Rect,
    raw_w: u32,
    raw_h: u32,
    quarter_turns: u8,
) -> Option<(i32, i32, u16, u16)> {
    if raw_w == 0 || raw_h == 0 || dest_rect.width() <= 0.0 || dest_rect.height() <= 0.0 {
        return None;
    }

    let nx = ((pos.x - dest_rect.min.x) / dest_rect.width()).clamp(0.0, 1.0);
    let ny = ((pos.y - dest_rect.min.y) / dest_rect.height()).clamp(0.0, 1.0);

    let (u, v) = match quarter_turns % 4 {
        1 => (ny, 1.0 - nx),
        2 => (1.0 - nx, 1.0 - ny),
        3 => (1.0 - ny, nx),
        _ => (nx, ny),
    };

    let max_x = (raw_w - 1) as f32;
    let max_y = (raw_h - 1) as f32;
    let x = (u * raw_w as f32).round().clamp(0.0, max_x) as i32;
    let y = (v * raw_h as f32).round().clamp(0.0, max_y) as i32;
    let sw = raw_w.min(u16::MAX as u32) as u16;
    let sh = raw_h.min(u16::MAX as u32) as u16;

    Some((x, y, sw, sh))
}

/// Releases any active touch drag cleanly (e.g. when streaming pauses or disconnects).
pub fn release_if_down(touch_state: &mut TouchInputState, session: &CastSession) {
    if touch_state.is_down {
        if let Some((x, y, w, h)) = touch_state.last_device_pos {
            session.send_touch(AMOTION_EVENT_ACTION_UP, x, y, w, h);
        }
        touch_state.is_down = false;
        touch_state.last_device_pos = None;
    }
}

/// Processes live mouse (tap, drag, right-click Back, middle-click Home, scroll wheel) and
/// keyboard (printable text, navigation keycodes, Android shortcuts) input on the cast canvas.
#[allow(clippy::too_many_arguments)]
pub fn handle_canvas_input(
    ctx: &egui::Context,
    dest_rect: egui::Rect,
    raw_w: u32,
    raw_h: u32,
    quarter_turns: u8,
    pointer_blocked_by_chrome: bool,
    allow_keyboard: bool,
    clean_feed: bool,
    turn_screen_off: bool,
    touch_state: &mut TouchInputState,
    session: &CastSession,
) {
    if raw_w == 0 || raw_h == 0 || dest_rect.width() <= 0.0 || dest_rect.height() <= 0.0 {
        release_if_down(touch_state, session);
        return;
    }

    let (
        window_focused,
        hover_pos,
        interact_pos,
        primary_pressed,
        primary_down,
        primary_released,
        secondary_pressed,
        middle_pressed,
        scroll_delta,
        modifiers,
        events,
    ) = ctx.input(|i| {
        (
            i.focused,
            i.pointer.hover_pos(),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.button_released(egui::PointerButton::Primary),
            i.pointer.button_pressed(egui::PointerButton::Secondary),
            i.pointer.button_pressed(egui::PointerButton::Middle),
            i.raw_scroll_delta,
            i.modifiers,
            i.events.clone(),
        )
    });

    // Subtle pointer affordance on live video canvas (omitted in Clean Feed Mode & letterbox bars).
    if !pointer_blocked_by_chrome && !clean_feed {
        if let Some(pos) = hover_pos {
            if dest_rect.contains(pos) {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }

    // 1. Primary button: Tap & Click-and-Drag (ACTION_DOWN / ACTION_MOVE / ACTION_UP)
    if primary_pressed && !pointer_blocked_by_chrome {
        if let Some(pos) = interact_pos {
            if let Some(mapped) =
                map_screen_pos_to_device(pos, dest_rect, raw_w, raw_h, quarter_turns)
            {
                session.send_touch(
                    AMOTION_EVENT_ACTION_DOWN,
                    mapped.0,
                    mapped.1,
                    mapped.2,
                    mapped.3,
                );
                touch_state.is_down = true;
                touch_state.last_device_pos = Some(mapped);
            }
        }
    } else if touch_state.is_down {
        if primary_released || !primary_down || !window_focused {
            let up_pos = interact_pos
                .and_then(|p| map_screen_pos_clamped(p, dest_rect, raw_w, raw_h, quarter_turns))
                .or(touch_state.last_device_pos);
            if let Some((x, y, w, h)) = up_pos {
                session.send_touch(AMOTION_EVENT_ACTION_UP, x, y, w, h);
            }
            touch_state.is_down = false;
            touch_state.last_device_pos = None;
        } else if let Some(pos) = interact_pos {
            if let Some(mapped) =
                map_screen_pos_clamped(pos, dest_rect, raw_w, raw_h, quarter_turns)
            {
                if touch_state.last_device_pos != Some(mapped) {
                    session.send_touch(
                        AMOTION_EVENT_ACTION_MOVE,
                        mapped.0,
                        mapped.1,
                        mapped.2,
                        mapped.3,
                    );
                    touch_state.last_device_pos = Some(mapped);
                }
            }
        }
    }

    // 2. Right-click = Android Back (screen-off safe)
    if secondary_pressed && !pointer_blocked_by_chrome {
        if let Some(pos) = interact_pos {
            if dest_rect.contains(pos) {
                session.send_back(turn_screen_off);
            }
        }
    }

    // 3. Middle-click = Android Home
    if middle_pressed && !pointer_blocked_by_chrome {
        if let Some(pos) = interact_pos {
            if dest_rect.contains(pos) {
                session.send_home();
            }
        }
    }

    // 4. Mouse scroll wheel
    if !pointer_blocked_by_chrome
        && (scroll_delta.x.abs() > 0.01 || scroll_delta.y.abs() > 0.01)
    {
        if let Some(pos) = hover_pos {
            if let Some((x, y, w, h)) =
                map_screen_pos_to_device(pos, dest_rect, raw_w, raw_h, quarter_turns)
            {
                let hscroll = (scroll_delta.x / 50.0).clamp(-1.0, 1.0);
                let vscroll = (scroll_delta.y / 50.0).clamp(-1.0, 1.0);
                session.send_scroll(x, y, w, h, hscroll, vscroll);
            }
        }
    }

    // 5. Keyboard forwarding (strictly guarded by focus, modal state, and egui text widgets)
    if !allow_keyboard || !window_focused || ctx.wants_keyboard_input() {
        return;
    }

    for event in &events {
        match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers: key_mods,
                ..
            } => {
                // Never leak Drust Cast app shortcuts: Ctrl+Shift+C (Clean Feed) & Ctrl+1..4 (Nav tabs)
                if key_mods.ctrl && key_mods.shift && *key == egui::Key::C {
                    continue;
                }
                if key_mods.ctrl
                    && !key_mods.shift
                    && !key_mods.alt
                    && matches!(
                        key,
                        egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4
                    )
                {
                    continue;
                }

                // Android system shortcuts: Alt+H (Home), Alt+B (Back), Alt+S (Recents)
                if key_mods.alt && !key_mods.ctrl {
                    match key {
                        egui::Key::H => {
                            session.send_home();
                            continue;
                        }
                        egui::Key::B => {
                            session.send_back(turn_screen_off);
                            continue;
                        }
                        egui::Key::S => {
                            session.send_recents();
                            continue;
                        }
                        _ => {}
                    }
                }

                // Standard Ctrl+A/C/V/X forwarding
                if key_mods.ctrl && !key_mods.alt && !key_mods.shift {
                    if *key == egui::Key::V {
                        session.paste_pc_clipboard();
                        continue;
                    }
                    let ctrl_keycode = match key {
                        egui::Key::A => Some(KEYCODE_A),
                        egui::Key::C => Some(KEYCODE_C),
                        egui::Key::X => Some(KEYCODE_X),
                        _ => None,
                    };
                    if let Some(kc) = ctrl_keycode {
                        session.send_keycode_tap(kc, AMETA_CTRL_ON);
                        continue;
                    }
                }

                // Escape -> Android Back (screen-off safe)
                if *key == egui::Key::Escape {
                    session.send_back(turn_screen_off);
                    continue;
                }

                // Special & navigation keycodes
                if !key_mods.ctrl && !key_mods.alt {
                    let meta = if key_mods.shift {
                        AMETA_SHIFT_ON
                    } else {
                        AMETA_NONE
                    };
                    let mapped_key = match key {
                        egui::Key::Enter => Some(KEYCODE_ENTER),
                        egui::Key::Backspace => Some(KEYCODE_DEL),
                        egui::Key::Delete => Some(KEYCODE_FORWARD_DEL),
                        egui::Key::Tab => Some(KEYCODE_TAB),
                        egui::Key::ArrowUp => Some(KEYCODE_DPAD_UP),
                        egui::Key::ArrowDown => Some(KEYCODE_DPAD_DOWN),
                        egui::Key::ArrowLeft => Some(KEYCODE_DPAD_LEFT),
                        egui::Key::ArrowRight => Some(KEYCODE_DPAD_RIGHT),
                        egui::Key::Home => Some(KEYCODE_MOVE_HOME),
                        egui::Key::End => Some(KEYCODE_MOVE_END),
                        egui::Key::PageUp => Some(KEYCODE_PAGE_UP),
                        egui::Key::PageDown => Some(KEYCODE_PAGE_DOWN),
                        _ => None,
                    };
                    if let Some(kc) = mapped_key {
                        session.send_keycode_tap(kc, meta);
                    }
                }
            }
            egui::Event::Text(text) => {
                if !modifiers.ctrl && !modifiers.alt && !text.is_empty() {
                    let printable: String = text.chars().filter(|c| !c.is_control()).collect();
                    if !printable.is_empty() {
                        session.send_text(&printable);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_coordinates_accurately_across_all_rotations() {
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(200.0, 400.0));
        let raw_w = 1080u32;
        let raw_h = 2160u32;

        // 0°: top-left -> (0, 0), center -> (540, 1080), bottom-right -> (1079, 2159)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(100.0, 50.0), rect, raw_w, raw_h, 0),
            Some((0, 0, 1080, 2160))
        );
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(200.0, 250.0), rect, raw_w, raw_h, 0),
            Some((540, 1080, 1080, 2160))
        );
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(300.0, 450.0), rect, raw_w, raw_h, 0),
            Some((1079, 2159, 1080, 2160))
        );

        // 90° CW (turns = 1): u = ny, v = 1 - nx
        // Top-left (nx=0, ny=0) -> u=0, v=1 -> (0, 2159)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(100.0, 50.0), rect, raw_w, raw_h, 1),
            Some((0, 2159, 1080, 2160))
        );
        // Top-right (nx=1, ny=0) -> u=0, v=0 -> (0, 0)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(300.0, 50.0), rect, raw_w, raw_h, 1),
            Some((0, 0, 1080, 2160))
        );
        // Bottom-right (nx=1, ny=1) -> u=1, v=0 -> (1079, 0)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(300.0, 450.0), rect, raw_w, raw_h, 1),
            Some((1079, 0, 1080, 2160))
        );

        // 180° (turns = 2): u = 1 - nx, v = 1 - ny
        // Top-left (0, 0) -> (1079, 2159)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(100.0, 50.0), rect, raw_w, raw_h, 2),
            Some((1079, 2159, 1080, 2160))
        );
        // Bottom-right (1, 1) -> (0, 0)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(300.0, 450.0), rect, raw_w, raw_h, 2),
            Some((0, 0, 1080, 2160))
        );

        // 270° CW (turns = 3): u = 1 - ny, v = nx
        // Top-left (nx=0, ny=0) -> u=1, v=0 -> (1079, 0)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(100.0, 50.0), rect, raw_w, raw_h, 3),
            Some((1079, 0, 1080, 2160))
        );
        // Bottom-left (nx=0, ny=1) -> u=0, v=0 -> (0, 0)
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(100.0, 450.0), rect, raw_w, raw_h, 3),
            Some((0, 0, 1080, 2160))
        );
    }

    #[test]
    fn rejects_letterbox_out_of_bounds_clicks() {
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(200.0, 400.0));
        // Left letterbox margin
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(50.0, 200.0), rect, 1080, 2160, 0),
            None
        );
        // Right letterbox margin
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(350.0, 200.0), rect, 1080, 2160, 0),
            None
        );
        // Top/bottom margins
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(200.0, 10.0), rect, 1080, 2160, 0),
            None
        );
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(200.0, 500.0), rect, 1080, 2160, 0),
            None
        );
        // Zero dimensions guard
        assert_eq!(
            map_screen_pos_to_device(egui::pos2(200.0, 250.0), rect, 0, 2160, 0),
            None
        );
    }
}
