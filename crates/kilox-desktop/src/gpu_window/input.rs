// SPDX-License-Identifier: GPL-3.0-only

use kilox::session::PointerInput;
use kilox::surface::Point;
use minifb::Key;
use winit::keyboard::KeyCode;

pub(crate) fn map_key(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyD => Key::D,
        KeyCode::Enter => Key::Enter,
        KeyCode::NumpadEnter => Key::NumPadEnter,
        KeyCode::Space => Key::Space,
        KeyCode::KeyZ => Key::Z,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyE => Key::E,
        KeyCode::F1 => Key::F1,
        KeyCode::F2 => Key::F2,
        KeyCode::KeyX => Key::X,
        KeyCode::KeyC => Key::C,
        KeyCode::Digit0 => Key::Key0,
        KeyCode::Digit1 => Key::Key1,
        KeyCode::Digit2 => Key::Key2,
        KeyCode::Digit3 => Key::Key3,
        KeyCode::Digit4 => Key::Key4,
        KeyCode::Digit5 => Key::Key5,
        KeyCode::Digit6 => Key::Key6,
        KeyCode::Digit7 => Key::Key7,
        KeyCode::Digit8 => Key::Key8,
        KeyCode::Digit9 => Key::Key9,
        KeyCode::Numpad0 => Key::NumPad0,
        KeyCode::Numpad1 => Key::NumPad1,
        KeyCode::Numpad2 => Key::NumPad2,
        KeyCode::Numpad3 => Key::NumPad3,
        KeyCode::Numpad4 => Key::NumPad4,
        KeyCode::Numpad5 => Key::NumPad5,
        KeyCode::Numpad6 => Key::NumPad6,
        KeyCode::Numpad7 => Key::NumPad7,
        KeyCode::Numpad8 => Key::NumPad8,
        KeyCode::Numpad9 => Key::NumPad9,
        KeyCode::BracketLeft => Key::LeftBracket,
        KeyCode::BracketRight => Key::RightBracket,
        KeyCode::Minus => Key::Minus,
        KeyCode::Equal => Key::Equal,
        KeyCode::Backslash => Key::Backslash,
        KeyCode::NumpadMultiply => Key::NumPadAsterisk,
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
