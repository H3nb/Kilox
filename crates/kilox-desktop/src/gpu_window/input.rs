// SPDX-License-Identifier: GPL-3.0-only

use kilox::session::PointerInput;
use kilox::surface::Point;
use winit::keyboard::KeyCode;

use crate::keymap::DesktopKey;

pub(crate) fn map_key(code: KeyCode) -> Option<DesktopKey> {
    Some(match code {
        KeyCode::ArrowUp => DesktopKey::Up,
        KeyCode::ArrowDown => DesktopKey::Down,
        KeyCode::ArrowLeft => DesktopKey::Left,
        KeyCode::ArrowRight => DesktopKey::Right,
        KeyCode::KeyW => DesktopKey::W,
        KeyCode::KeyS => DesktopKey::S,
        KeyCode::KeyA => DesktopKey::A,
        KeyCode::KeyD => DesktopKey::D,
        KeyCode::Enter => DesktopKey::Enter,
        KeyCode::NumpadEnter => DesktopKey::NumPadEnter,
        KeyCode::Space => DesktopKey::Space,
        KeyCode::KeyZ => DesktopKey::Z,
        KeyCode::KeyQ => DesktopKey::Q,
        KeyCode::KeyE => DesktopKey::E,
        KeyCode::F1 => DesktopKey::F1,
        KeyCode::F2 => DesktopKey::F2,
        KeyCode::KeyX => DesktopKey::X,
        KeyCode::KeyC => DesktopKey::C,
        KeyCode::Digit0 => DesktopKey::Key0,
        KeyCode::Digit1 => DesktopKey::Key1,
        KeyCode::Digit2 => DesktopKey::Key2,
        KeyCode::Digit3 => DesktopKey::Key3,
        KeyCode::Digit4 => DesktopKey::Key4,
        KeyCode::Digit5 => DesktopKey::Key5,
        KeyCode::Digit6 => DesktopKey::Key6,
        KeyCode::Digit7 => DesktopKey::Key7,
        KeyCode::Digit8 => DesktopKey::Key8,
        KeyCode::Digit9 => DesktopKey::Key9,
        KeyCode::Numpad0 => DesktopKey::NumPad0,
        KeyCode::Numpad1 => DesktopKey::NumPad1,
        KeyCode::Numpad2 => DesktopKey::NumPad2,
        KeyCode::Numpad3 => DesktopKey::NumPad3,
        KeyCode::Numpad4 => DesktopKey::NumPad4,
        KeyCode::Numpad5 => DesktopKey::NumPad5,
        KeyCode::Numpad6 => DesktopKey::NumPad6,
        KeyCode::Numpad7 => DesktopKey::NumPad7,
        KeyCode::Numpad8 => DesktopKey::NumPad8,
        KeyCode::Numpad9 => DesktopKey::NumPad9,
        KeyCode::BracketLeft => DesktopKey::LeftBracket,
        KeyCode::BracketRight => DesktopKey::RightBracket,
        KeyCode::Minus => DesktopKey::Minus,
        KeyCode::Equal => DesktopKey::Equal,
        KeyCode::Backslash => DesktopKey::Backslash,
        KeyCode::NumpadMultiply => DesktopKey::NumPadAsterisk,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pointer {
    Mouse,
    Touch(u64),
}

#[derive(Default)]
pub(super) struct PointerCapture(Option<(Pointer, Point)>);

impl PointerCapture {
    pub fn press(&mut self, source: Pointer, point: Option<Point>) -> Option<PointerInput> {
        let point = point?;
        if self.0.is_some() {
            return None;
        }
        self.0 = Some((source, point));
        Some(PointerInput::Pressed(point))
    }

    pub fn drag(&mut self, source: Pointer, point: Option<Point>) -> Option<PointerInput> {
        let point = point?;
        let (captured, previous) = self.0.as_mut()?;
        if source != *captured || point == *previous {
            return None;
        }
        *previous = point;
        Some(PointerInput::Dragged(point))
    }

    pub fn release(&mut self, source: Pointer, point: Option<Point>) -> Option<PointerInput> {
        let (captured, previous) = self.0?;
        if source != captured {
            return None;
        }
        self.0 = None;
        Some(PointerInput::Released(point.unwrap_or(previous)))
    }

    pub fn cancel(&mut self) -> Option<PointerInput> {
        self.0
            .take()
            .map(|(_, point)| PointerInput::Released(point))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox_wgpu::Viewport;

    #[test]
    fn pointer_rejects_bars_and_keeps_one_contact_across_resize() {
        let initial = Viewport::fit((240, 320), (800, 640)).unwrap();
        let mut capture = PointerCapture::default();
        let finger = Pointer::Touch(3);
        assert!(capture
            .press(finger, initial.map_input(159., 320.))
            .is_none());
        let center = Point { x: 120, y: 160 };
        assert_eq!(
            capture.press(finger, initial.map_input(400., 320.)),
            Some(PointerInput::Pressed(center))
        );
        let resized = Viewport::fit((240, 320), (480, 800)).unwrap();
        let moved = resized.map_input(200., 400.);
        assert!(capture.drag(Pointer::Mouse, moved).is_none());
        assert!(capture.release(Pointer::Touch(4), moved).is_none());
        let moved_point = Point { x: 100, y: 160 };
        assert_eq!(
            capture.drag(finger, moved),
            Some(PointerInput::Dragged(moved_point))
        );
        assert_eq!(
            capture.release(finger, resized.map_input(200., 20.)),
            Some(PointerInput::Released(moved_point))
        );
        assert!(capture.cancel().is_none());
    }
}
