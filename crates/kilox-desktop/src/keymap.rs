// SPDX-License-Identifier: GPL-3.0-only
//! Mapping between desktop keyboard keys and MIDP logical key codes.

#[cfg(feature = "wgpu")]
use std::collections::BTreeSet;

#[cfg(feature = "wgpu")]
use kilox::session::KeyInput;

/// Physical desktop keys mapped onto the MIDP keypad and navigation layout.
#[cfg(feature = "wgpu")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DesktopKey {
    Up,
    Down,
    Left,
    Right,
    W,
    S,
    A,
    D,
    Enter,
    NumPadEnter,
    Space,
    Z,
    Q,
    F1,
    E,
    F2,
    X,
    C,
    Key0,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,
    NumPad0,
    NumPad1,
    NumPad2,
    NumPad3,
    NumPad4,
    NumPad5,
    NumPad6,
    NumPad7,
    NumPad8,
    NumPad9,
    LeftBracket,
    RightBracket,
    Minus,
    Equal,
    Backslash,
    NumPadAsterisk,
}

#[cfg(feature = "wgpu")]
pub fn key_transition(
    held: &mut BTreeSet<DesktopKey>,
    key: DesktopKey,
    pressed: bool,
) -> Option<KeyInput> {
    let code = map_key(key)?;
    let has_alias = |held: &BTreeSet<DesktopKey>| {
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
#[cfg(feature = "wgpu")]
pub fn map_key(key: DesktopKey) -> Option<i32> {
    match key {
        DesktopKey::Up | DesktopKey::W => Some(KEY_UP),
        DesktopKey::Down | DesktopKey::S => Some(KEY_DOWN),
        DesktopKey::Left | DesktopKey::A => Some(KEY_LEFT),
        DesktopKey::Right | DesktopKey::D => Some(KEY_RIGHT),
        DesktopKey::Enter | DesktopKey::NumPadEnter | DesktopKey::Space | DesktopKey::Z => {
            Some(KEY_FIRE)
        }
        DesktopKey::Q | DesktopKey::F1 => Some(KEY_SOFT_LEFT),
        DesktopKey::E | DesktopKey::F2 => Some(KEY_SOFT_RIGHT),
        DesktopKey::X => Some(KEY_GAME_C),
        DesktopKey::C => Some(KEY_GAME_D),
        DesktopKey::Key0 | DesktopKey::NumPad0 => Some(i32::from(b'0')),
        DesktopKey::Key1 | DesktopKey::NumPad1 => Some(i32::from(b'1')),
        DesktopKey::Key2 | DesktopKey::NumPad2 => Some(i32::from(b'2')),
        DesktopKey::Key3 | DesktopKey::NumPad3 => Some(i32::from(b'3')),
        DesktopKey::Key4 | DesktopKey::NumPad4 => Some(i32::from(b'4')),
        DesktopKey::Key5 | DesktopKey::NumPad5 => Some(i32::from(b'5')),
        DesktopKey::Key6 | DesktopKey::NumPad6 => Some(i32::from(b'6')),
        DesktopKey::Key7 | DesktopKey::NumPad7 => Some(i32::from(b'7')),
        DesktopKey::Key8 | DesktopKey::NumPad8 => Some(i32::from(b'8')),
        DesktopKey::Key9 | DesktopKey::NumPad9 => Some(i32::from(b'9')),
        DesktopKey::LeftBracket | DesktopKey::Minus | DesktopKey::NumPadAsterisk => {
            Some(i32::from(b'*'))
        }
        DesktopKey::RightBracket | DesktopKey::Equal | DesktopKey::Backslash => {
            Some(i32::from(b'#'))
        }
    }
}

/// Returns the 0-based softkey slot (0 = left, 1 = right) for a mapped key code.
#[cfg(feature = "wgpu")]
pub fn softkey_slot(code: i32) -> Option<usize> {
    match code {
        KEY_SOFT_LEFT => Some(0),
        KEY_SOFT_RIGHT => Some(1),
        _ => None,
    }
}

#[cfg(all(test, feature = "wgpu"))]
mod tests {
    use super::*;

    #[test]
    fn maps_dpad_fire_and_digits() {
        assert_eq!(map_key(DesktopKey::Up), Some(KEY_UP));
        assert_eq!(map_key(DesktopKey::Enter), Some(KEY_FIRE));
        assert_eq!(map_key(DesktopKey::Key5), Some(53));
        assert_eq!(map_key(DesktopKey::LeftBracket), Some(42));
        assert_eq!(map_key(DesktopKey::RightBracket), Some(35));
        assert_eq!(softkey_slot(KEY_SOFT_LEFT), Some(0));
        assert_eq!(softkey_slot(KEY_SOFT_RIGHT), Some(1));
    }

    #[test]
    fn duplicate_presses_emit_single_press_then_release() {
        let mut held = BTreeSet::new();
        let events: Vec<_> = [true, true, false]
            .into_iter()
            .filter_map(|pressed| key_transition(&mut held, DesktopKey::Key5, pressed))
            .collect();
        assert_eq!(events, [KeyInput::Pressed(53), KeyInput::Released(53)]);
    }

    #[test]
    fn two_physical_aliases_keep_the_logical_key_down() {
        let mut held = BTreeSet::new();
        assert_eq!(
            key_transition(&mut held, DesktopKey::Enter, true),
            Some(KeyInput::Pressed(KEY_FIRE))
        );
        assert_eq!(key_transition(&mut held, DesktopKey::Space, true), None);
        assert_eq!(key_transition(&mut held, DesktopKey::Enter, false), None);
        assert_eq!(
            key_transition(&mut held, DesktopKey::Space, false),
            Some(KeyInput::Released(KEY_FIRE))
        );
    }
}
