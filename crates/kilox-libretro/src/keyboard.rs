// SPDX-License-Identifier: MPL-2.0
//! Libretro keyboard callback (`RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`) for
//! 1:1 physical keyboard input and direct J2ME touch overlays.

use std::ffi::c_uint;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::abi::Environment;
use crate::input::key_bit;

const SET_KEYBOARD_CALLBACK: c_uint = 12;

// Libretro `enum retro_key` constants.
const RETROK_BACKSPACE: c_uint = 8;
const RETROK_RETURN: c_uint = 13;
const RETROK_SPACE: c_uint = 32;
const RETROK_HASH: c_uint = 35;
const RETROK_ASTERISK: c_uint = 42;
const RETROK_MINUS: c_uint = 45;
const RETROK_0: c_uint = 48;
const RETROK_1: c_uint = 49;
const RETROK_2: c_uint = 50;
const RETROK_3: c_uint = 51;
const RETROK_4: c_uint = 52;
const RETROK_5: c_uint = 53;
const RETROK_6: c_uint = 54;
const RETROK_7: c_uint = 55;
const RETROK_8: c_uint = 56;
const RETROK_9: c_uint = 57;
const RETROK_EQUALS: c_uint = 61;
const RETROK_E: c_uint = 101;
const RETROK_Q: c_uint = 113;
const RETROK_DELETE: c_uint = 127;
const RETROK_KP0: c_uint = 256;
const RETROK_KP1: c_uint = 257;
const RETROK_KP2: c_uint = 258;
const RETROK_KP3: c_uint = 259;
const RETROK_KP4: c_uint = 260;
const RETROK_KP5: c_uint = 261;
const RETROK_KP6: c_uint = 262;
const RETROK_KP7: c_uint = 263;
const RETROK_KP8: c_uint = 264;
const RETROK_KP9: c_uint = 265;
const RETROK_KP_DIVIDE: c_uint = 267;
const RETROK_KP_MULTIPLY: c_uint = 268;
const RETROK_KP_PLUS: c_uint = 270;
const RETROK_KP_ENTER: c_uint = 271;
const RETROK_UP: c_uint = 273;
const RETROK_DOWN: c_uint = 274;
const RETROK_RIGHT: c_uint = 275;
const RETROK_LEFT: c_uint = 276;
const RETROK_F1: c_uint = 282;
const RETROK_F2: c_uint = 283;

/// Physical RetroK -> logical J2ME keycode table (must stay <= 64 entries).
const BINDINGS: &[(c_uint, i32)] = &[
    // Navigation & Fire
    (RETROK_UP, -1),
    (RETROK_DOWN, -2),
    (RETROK_LEFT, -3),
    (RETROK_RIGHT, -4),
    (RETROK_RETURN, -5),
    (RETROK_KP_ENTER, -5),
    (RETROK_SPACE, -5),
    // Softkeys & Clear/Back
    (RETROK_F1, -6),
    (RETROK_Q, -6),
    (RETROK_F2, -7),
    (RETROK_E, -7),
    (RETROK_BACKSPACE, -8),
    (RETROK_DELETE, -8),
    // Top-row digits
    (RETROK_0, b'0' as i32),
    (RETROK_1, b'1' as i32),
    (RETROK_2, b'2' as i32),
    (RETROK_3, b'3' as i32),
    (RETROK_4, b'4' as i32),
    (RETROK_5, b'5' as i32),
    (RETROK_6, b'6' as i32),
    (RETROK_7, b'7' as i32),
    (RETROK_8, b'8' as i32),
    (RETROK_9, b'9' as i32),
    // Numpad digits (also emitted directly by RetroArch custom mobile overlays)
    (RETROK_KP0, b'0' as i32),
    (RETROK_KP1, b'1' as i32),
    (RETROK_KP2, b'2' as i32),
    (RETROK_KP3, b'3' as i32),
    (RETROK_KP4, b'4' as i32),
    (RETROK_KP5, b'5' as i32),
    (RETROK_KP6, b'6' as i32),
    (RETROK_KP7, b'7' as i32),
    (RETROK_KP8, b'8' as i32),
    (RETROK_KP9, b'9' as i32),
    // Star '*' and Pound '#'
    (RETROK_ASTERISK, b'*' as i32),
    (RETROK_KP_MULTIPLY, b'*' as i32),
    (RETROK_MINUS, b'*' as i32),
    (RETROK_HASH, b'#' as i32),
    (RETROK_KP_PLUS, b'#' as i32),
    (RETROK_KP_DIVIDE, b'#' as i32),
    (RETROK_EQUALS, b'#' as i32),
];

const _: () = assert!(BINDINGS.len() <= 64);

// Lock-free bitmask of currently held `BINDINGS` indices. Using an atomic mask
// guarantees the C keyboard callback can never deadlock with `CORE.try_lock()`
// even if a frontend fires keyboard callbacks synchronously during input_poll().
static HELD_BINDINGS: AtomicU64 = AtomicU64::new(0);

pub(crate) type KeyboardEvent = extern "C" fn(bool, c_uint, u32, u16);

#[repr(C)]
pub(crate) struct KeyboardCallback {
    pub(crate) callback: KeyboardEvent,
}

extern "C" fn on_keyboard_event(down: bool, keycode: c_uint, _character: u32, _modifiers: u16) {
    if let Some(index) = BINDINGS.iter().position(|&(code, _)| code == keycode) {
        let bit = 1u64 << index;
        if down {
            HELD_BINDINGS.fetch_or(bit, Ordering::Relaxed);
        } else {
            HELD_BINDINGS.fetch_and(!bit, Ordering::Relaxed);
        }
    }
}

#[allow(unsafe_code)]
pub(crate) fn register(environment: Environment) {
    let mut callback = KeyboardCallback {
        callback: on_keyboard_event,
    };
    // SAFETY: SET_KEYBOARD_CALLBACK copies the function pointer from a live
    // repr(C) retro_keyboard_callback during this synchronous call.
    unsafe { environment(SET_KEYBOARD_CALLBACK, (&raw mut callback).cast()) };
}

pub(crate) fn clear() {
    HELD_BINDINGS.store(0, Ordering::Relaxed);
}

/// Converts currently held physical keyboard keys into the `input::KEYS` bitmask.
pub(crate) fn held_key_mask() -> u32 {
    let held = HELD_BINDINGS.load(Ordering::Relaxed);
    if held == 0 {
        return 0;
    }
    let mut mask = 0u32;
    for (index, &(_, logical_code)) in BINDINGS.iter().enumerate() {
        if held & (1u64 << index) != 0 {
            mask |= key_bit(logical_code);
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_fit_u64_and_preserve_held_state_across_aliases() {
        assert!(BINDINGS.len() <= 64);
        clear();
        on_keyboard_event(true, RETROK_5, 0, 0);
        on_keyboard_event(true, RETROK_KP5, 0, 0);
        assert_eq!(held_key_mask(), key_bit(b'5' as i32));
        // Releasing one alias keeps '5' held until the second alias is released.
        on_keyboard_event(false, RETROK_5, 0, 0);
        assert_eq!(held_key_mask(), key_bit(b'5' as i32));
        on_keyboard_event(false, RETROK_KP5, 0, 0);
        assert_eq!(held_key_mask(), 0);

        // Verify softkeys, Clear, *, and # map cleanly for custom mobile overlays.
        for &(retrok, expected) in &[
            (RETROK_F1, -6),
            (RETROK_F2, -7),
            (RETROK_BACKSPACE, -8),
            (RETROK_KP_MULTIPLY, b'*' as i32),
            (RETROK_KP_PLUS, b'#' as i32),
            (RETROK_UP, -1),
            (RETROK_RETURN, -5),
        ] {
            on_keyboard_event(true, retrok, 0, 0);
            assert_eq!(held_key_mask(), key_bit(expected));
            on_keyboard_event(false, retrok, 0, 0);
        }
        assert_eq!(held_key_mask(), 0);
    }
}
