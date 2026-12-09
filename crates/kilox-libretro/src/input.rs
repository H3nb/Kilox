// SPDX-License-Identifier: GPL-3.0-only
//! RetroPad, analog stick, pointer, shift-mode, and deterministic key-repeat mapping.

use std::ffi::CStr;

use kilox_ffi::{FfiError, PointerAction};

use crate::analog::{AnalogInput, AnalogState};
use crate::options::{DpadMode, KeypadShiftMode, LeftAnalogMode, Options, RightAnalogMode};

// Libretro's RetroPad button IDs in order, B through R3.
const NORMAL: [i32; 16] = [
    -7,
    -6,
    b'#' as i32,
    b'0' as i32,
    -1,
    -2,
    -3,
    -4,
    -5,
    b'5' as i32,
    b'4' as i32,
    b'6' as i32,
    b'*' as i32,
    0,
    b'1' as i32,
    b'9' as i32,
];
const KEYPAD: [i32; 16] = [
    b'7' as i32,
    b'9' as i32,
    b'#' as i32,
    b'0' as i32,
    b'2' as i32,
    b'8' as i32,
    b'4' as i32,
    b'6' as i32,
    b'3' as i32,
    b'5' as i32,
    b'1' as i32,
    b'0' as i32,
    b'*' as i32,
    0,
    -8,          // L3 -> Clear / Back (GAME_C)
    b'5' as i32, // R3 -> Center '5'
];
const R2: u16 = 1 << 13;
const R3: u16 = 1 << 15;
const DPAD_UP: u16 = 1 << 4;
const DPAD_DOWN: u16 = 1 << 5;
const DPAD_LEFT: u16 = 1 << 6;
const DPAD_RIGHT: u16 = 1 << 7;
const DPAD_BITS: u16 = DPAD_UP | DPAD_DOWN | DPAD_LEFT | DPAD_RIGHT;

// 20 logical J2ME keys: arrows (-1..-4), fire (-5), softkeys (-6..-7), clear (-8), 0-9, *, #.
const KEYS: [i32; 20] = [
    -1, -2, -3, -4, -5, -6, -7, -8, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 42, 35,
];

// Deterministic key repeat timing at 60 FPS (~350ms initial delay, ~83ms repeat interval).
const REPEAT_DELAY_FRAMES: u16 = 21;
const REPEAT_INTERVAL_FRAMES: u16 = 5;

pub(crate) const DEVICE_MASK: u32 = 0xff;
pub(crate) const DEVICE_JOYPAD: u32 = 1;
pub(crate) const DEVICE_POINTER: u32 = 6;
pub(crate) const POINTER_X: u32 = 0;
pub(crate) const POINTER_Y: u32 = 1;
pub(crate) const POINTER_PRESSED: u32 = 2;
pub(crate) const POINTER_COUNT: u32 = 3;
pub(crate) const MAX_TOUCH_POINTERS: usize = 4;

/// Returns the `InputState` bitmask bit for a logical J2ME keycode, or `0`.
pub(crate) fn key_bit(code: i32) -> u32 {
    if code == 0 {
        return 0;
    }
    KEYS.iter()
        .position(|&key| key == code)
        .map_or(0, |index| 1u32 << index)
}

/// Key transition or repeat emitted toward the Kilox engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyEvent {
    Pressed(i32),
    Released(i32),
    Repeated(i32),
}

/// Output of one frame's RetroPad + analog sampling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FrameInputOutcome {
    /// Optional status toast to show via RetroArch OSD (e.g. keypad toggle).
    pub(crate) osd_notice: Option<&'static CStr>,
    /// Optional virtual pointer coordinates produced by the right stick.
    pub(crate) virtual_pointer: Option<(i16, i16)>,
}

#[derive(Default)]
pub(crate) struct InputState {
    keys: u32,
    hold_frames: [u16; KEYS.len()],
    r2_prev: bool,
    keypad_toggled: bool,
    analog: AnalogState,
    pointers: [Option<(i32, i32)>; MAX_TOUCH_POINTERS],
}

impl InputState {
    /// Resets sticky toggle state if shift mode changes back to Hold.
    pub(crate) fn sync_options(&mut self, options: Options) {
        if options.keypad_shift == KeypadShiftMode::Hold {
            self.keypad_toggled = false;
        }
        if options.left_analog == LeftAnalogMode::Off {
            self.analog.clear_left();
        }
        if options.right_analog != RightAnalogMode::RadialKeypad {
            self.analog.clear_right_radial();
        }
    }

    pub(crate) fn update_controls(
        &mut self,
        buttons: u16,
        analog: AnalogInput,
        keyboard_mask: u32,
        options: Options,
        mut send: impl FnMut(KeyEvent) -> Result<(), FfiError>,
    ) -> Result<FrameInputOutcome, FfiError> {
        let mut outcome = FrameInputOutcome::default();

        // Update keypad layer (Hold R2 vs Toggle R2).
        let r2_down = buttons & R2 != 0;
        let keypad_active = match options.keypad_shift {
            KeypadShiftMode::Hold => {
                self.keypad_toggled = false;
                r2_down
            }
            KeypadShiftMode::Toggle => {
                if r2_down && !self.r2_prev {
                    self.keypad_toggled = !self.keypad_toggled;
                    outcome.osd_notice = Some(if self.keypad_toggled {
                        c"Kilox: Keypad Mode ON"
                    } else {
                        c"Kilox: Keypad Mode OFF"
                    });
                }
                self.keypad_toggled
            }
        };
        self.r2_prev = r2_down;

        let effective_buttons = if options.rotate_input {
            options.rotation.rotate_dpad_buttons(buttons)
        } else {
            buttons
        };
        let left_stick = if options.rotate_input {
            options.rotation.rotate_stick(analog.left)
        } else {
            analog.left
        };

        let mut next = mapped_buttons(effective_buttons, keypad_active, options) | keyboard_mask;

        // Merge Left Stick input.
        match options.left_analog {
            LeftAnalogMode::Arrows => {
                let [up, down, left, right] = self.analog.update_left_4way(left_stick);
                if up {
                    set_key(&mut next, -1);
                }
                if down {
                    set_key(&mut next, -2);
                }
                if left {
                    set_key(&mut next, -3);
                }
                if right {
                    set_key(&mut next, -4);
                }
            }
            LeftAnalogMode::Keypad4 => {
                let [up, down, left, right] = self.analog.update_left_4way(left_stick);
                if up {
                    set_key(&mut next, b'2' as i32);
                }
                if down {
                    set_key(&mut next, b'8' as i32);
                }
                if left {
                    set_key(&mut next, b'4' as i32);
                }
                if right {
                    set_key(&mut next, b'6' as i32);
                }
            }
            LeftAnalogMode::Keypad8 => {
                if let Some(sector) = self.analog.update_left_8way(left_stick) {
                    set_key(&mut next, sector.keypad_code());
                }
            }
            LeftAnalogMode::Off => self.analog.clear_left(),
        }

        // Merge Right Stick input.
        match options.right_analog {
            RightAnalogMode::RadialKeypad => {
                if let Some(sector) = self.analog.update_right_radial(analog.right) {
                    set_key(&mut next, sector.keypad_code());
                }
            }
            RightAnalogMode::Pointer => {
                let pressed = (buttons & R3 != 0) && !keypad_active;
                outcome.virtual_pointer = self.analog.update_virtual_pointer(analog.right, pressed);
            }
            RightAnalogMode::Off => self.analog.clear_right_radial(),
        }

        // Release old keys before pressing replacement keys when layers change.
        for pressed in [false, true] {
            for (index, key) in KEYS.into_iter().enumerate() {
                let bit = 1 << index;
                if (next & bit != 0) == pressed && (self.keys ^ next) & bit != 0 {
                    let event = if pressed {
                        KeyEvent::Pressed(key)
                    } else {
                        KeyEvent::Released(key)
                    };
                    send(event)?;
                    self.keys ^= bit;
                    self.hold_frames[index] = u16::from(pressed);
                }
            }
        }

        // Emit deterministic key repeats for keys that remained held across frames.
        for (index, key) in KEYS.into_iter().enumerate() {
            let bit = 1 << index;
            if self.keys & bit != 0 {
                let held = self.hold_frames[index];
                if held > 0 {
                    let next_held = held.saturating_add(1);
                    self.hold_frames[index] = next_held;
                    if options.key_repeat
                        && next_held >= REPEAT_DELAY_FRAMES
                        && (next_held - REPEAT_DELAY_FRAMES).is_multiple_of(REPEAT_INTERVAL_FRAMES)
                    {
                        send(KeyEvent::Repeated(key))?;
                    }
                }
            } else {
                self.hold_frames[index] = 0;
            }
        }

        Ok(outcome)
    }

    pub(crate) fn pointers(
        &mut self,
        next: [Option<(i16, i16)>; MAX_TOUCH_POINTERS],
        (width, height): (u32, u32),
        mut send: impl FnMut(i32, i32, i32, PointerAction) -> Result<(), FfiError>,
    ) -> Result<(), FfiError> {
        for (slot, sample) in next.into_iter().enumerate() {
            let normalized =
                sample.map(|(x, y)| (normalize_axis(x, width), normalize_axis(y, height)));
            let pointer_id = slot as i32;
            match (self.pointers[slot], normalized) {
                (None, Some((x, y))) => send(pointer_id, x, y, PointerAction::Pressed)?,
                (Some(old), Some((x, y))) if old != (x, y) => {
                    send(pointer_id, x, y, PointerAction::Dragged)?
                }
                (Some((x, y)), None) => send(pointer_id, x, y, PointerAction::Released)?,
                _ => {}
            }
            self.pointers[slot] = normalized;
        }
        Ok(())
    }
}

fn mapped_buttons(buttons: u16, keypad_active: bool, options: Options) -> u32 {
    let mapping = if keypad_active { KEYPAD } else { NORMAL };
    let mut keys = 0u32;
    for (button, mut code) in mapping.into_iter().enumerate() {
        let bit = 1u16 << button;
        if buttons & bit == 0 {
            continue;
        }
        if !keypad_active {
            if bit == R3 {
                code = match options.right_analog {
                    RightAnalogMode::RadialKeypad => b'5' as i32,
                    RightAnalogMode::Pointer => 0, // R3 taps the virtual pointer instead.
                    RightAnalogMode::Off => b'9' as i32,
                };
            } else if bit & DPAD_BITS != 0 {
                match options.dpad_mode {
                    DpadMode::Arrows => {}
                    DpadMode::Keypad => code = dpad_keypad_code(bit),
                    DpadMode::Both => {
                        set_key(&mut keys, code);
                        code = dpad_keypad_code(bit);
                    }
                }
            }
        }
        set_key(&mut keys, code);
    }
    keys
}

const fn dpad_keypad_code(bit: u16) -> i32 {
    match bit {
        DPAD_UP => b'2' as i32,
        DPAD_DOWN => b'8' as i32,
        DPAD_LEFT => b'4' as i32,
        DPAD_RIGHT => b'6' as i32,
        _ => 0,
    }
}

fn set_key(keys: &mut u32, code: i32) {
    if code == 0 {
        return;
    }
    if let Some(index) = KEYS.iter().position(|&key| key == code) {
        *keys |= 1 << index;
    }
}

fn normalize_axis(value: i16, extent: u32) -> i32 {
    const EDGE: i64 = 0x7fff;
    let offset = i64::from(value).clamp(-EDGE, EDGE) + EDGE;
    let extent = i64::from(extent);
    (offset * extent / (2 * EDGE)).min(extent - 1) as i32
}

#[cfg(test)]
mod tests;
