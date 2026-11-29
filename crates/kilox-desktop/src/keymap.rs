// SPDX-License-Identifier: GPL-3.0-only
//! Mapping between desktop keyboard keys and MIDP logical key codes.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use kilox::session::KeyInput;
use minifb::{InputCallback, Key};

/// Preserve key down/up pairs delivered during the same window update.
#[derive(Clone, Default)]
pub struct KeyEvents(Rc<RefCell<Vec<(Key, bool)>>>);

impl KeyEvents {
    pub fn take(&self) -> Vec<(Key, bool)> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

impl InputCallback for KeyEvents {
    fn add_char(&mut self, _character: u32) {}

    fn set_key_state(&mut self, key: Key, pressed: bool) {
        if map_key(key).is_some() {
            self.0.borrow_mut().push((key, pressed));
        }
    }
}

pub fn key_transition(held: &mut BTreeSet<Key>, key: Key, pressed: bool) -> Option<KeyInput> {
    let code = map_key(key)?;
    let has_alias = |held: &BTreeSet<Key>| {
        held.iter()
            .any(|&other| other != key && map_key(other) == Some(code))
    };
    let changed = if pressed {
        held.insert(key)
    } else {
        held.remove(&key)
    };
    (changed && !has_alias(held)).then_some(if pressed {
        KeyInput::Pressed(code)
    } else {
        KeyInput::Released(code)
    })
}

pub const KEY_UP: i32 = -1;
pub const KEY_DOWN: i32 = -2;
pub const KEY_LEFT: i32 = -3;
pub const KEY_RIGHT: i32 = -4;
pub const KEY_FIRE: i32 = -5;
pub const KEY_SOFT_LEFT: i32 = -6;
pub const KEY_SOFT_RIGHT: i32 = -7;
pub const KEY_GAME_C: i32 = -8;
pub const KEY_GAME_D: i32 = -9;

/// Maps a desktop keyboard key to the canonical MIDP key code used by Kilox.
pub fn map_key(key: Key) -> Option<i32> {
    match key {
        Key::Up | Key::W => Some(KEY_UP),
        Key::Down | Key::S => Some(KEY_DOWN),
        Key::Left | Key::A => Some(KEY_LEFT),
        Key::Right | Key::D => Some(KEY_RIGHT),
        Key::Enter | Key::NumPadEnter | Key::Space | Key::Z => Some(KEY_FIRE),
        Key::Q | Key::F1 => Some(KEY_SOFT_LEFT),
        Key::E | Key::F2 => Some(KEY_SOFT_RIGHT),
        Key::X => Some(KEY_GAME_C),
        Key::C => Some(KEY_GAME_D),
        Key::Key0 | Key::NumPad0 => Some(i32::from(b'0')),
        Key::Key1 | Key::NumPad1 => Some(i32::from(b'1')),
        Key::Key2 | Key::NumPad2 => Some(i32::from(b'2')),
        Key::Key3 | Key::NumPad3 => Some(i32::from(b'3')),
        Key::Key4 | Key::NumPad4 => Some(i32::from(b'4')),
        Key::Key5 | Key::NumPad5 => Some(i32::from(b'5')),
        Key::Key6 | Key::NumPad6 => Some(i32::from(b'6')),
        Key::Key7 | Key::NumPad7 => Some(i32::from(b'7')),
        Key::Key8 | Key::NumPad8 => Some(i32::from(b'8')),
        Key::Key9 | Key::NumPad9 => Some(i32::from(b'9')),
        Key::LeftBracket | Key::Minus | Key::NumPadAsterisk => Some(i32::from(b'*')),
        Key::RightBracket | Key::Equal | Key::Backslash => Some(i32::from(b'#')),
        _ => None,
    }
}

/// Returns the 0-based softkey slot (0 = left, 1 = right) for a mapped key code.
pub fn softkey_slot(code: i32) -> Option<usize> {
    match code {
        KEY_SOFT_LEFT => Some(0),
        KEY_SOFT_RIGHT => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_dpad_fire_and_digits() {
        assert_eq!(map_key(Key::Up), Some(KEY_UP));
        assert_eq!(map_key(Key::Enter), Some(KEY_FIRE));
        assert_eq!(map_key(Key::Key5), Some(53));
        assert_eq!(map_key(Key::LeftBracket), Some(42));
        assert_eq!(map_key(Key::RightBracket), Some(35));
        assert_eq!(softkey_slot(KEY_SOFT_LEFT), Some(0));
        assert_eq!(softkey_slot(KEY_SOFT_RIGHT), Some(1));
    }

    #[test]
    fn a_tap_within_one_window_update_is_delivered_in_order() {
        let mut input = KeyEvents::default();
        for pressed in [true, true, false] {
            input.set_key_state(Key::Key5, pressed);
        }
        let mut held = BTreeSet::new();
        let events: Vec<_> = input
            .take()
            .into_iter()
            .filter_map(|(key, pressed)| key_transition(&mut held, key, pressed))
            .collect();
        assert_eq!(events, [KeyInput::Pressed(53), KeyInput::Released(53)]);
    }

    #[test]
    fn two_physical_aliases_keep_the_logical_key_down() {
        let mut held = BTreeSet::new();
        assert_eq!(
            key_transition(&mut held, Key::Enter, true),
            Some(KeyInput::Pressed(KEY_FIRE))
        );
        assert_eq!(key_transition(&mut held, Key::Space, true), None);
        assert_eq!(key_transition(&mut held, Key::Enter, false), None);
        assert_eq!(
            key_transition(&mut held, Key::Space, false),
            Some(KeyInput::Released(KEY_FIRE))
        );
    }
}
