// SPDX-License-Identifier: GPL-3.0-only

use kilox_ffi::{FfiError, PointerAction};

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
    0,
    0,
];
const R2: u16 = 1 << 13;
const KEYS: [i32; 19] = [
    -1, -2, -3, -4, -5, -6, -7, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 42, 35,
];

pub(crate) const DEVICE_MASK: u32 = 0xff;
pub(crate) const DEVICE_JOYPAD: u32 = 1;
pub(crate) const DEVICE_POINTER: u32 = 6;
pub(crate) const POINTER_X: u32 = 0;
pub(crate) const POINTER_Y: u32 = 1;
pub(crate) const POINTER_PRESSED: u32 = 2;

#[derive(Default)]
pub(crate) struct InputState {
    keys: u32,
    pointer: Option<(i32, i32)>,
}

impl InputState {
    pub(crate) fn keys(
        &mut self,
        buttons: u16,
        mut send: impl FnMut(i32, bool) -> Result<(), FfiError>,
    ) -> Result<(), FfiError> {
        let next = mapped_keys(buttons);
        // Release old keys before pressing the replacement keys when R2 changes layers.
        for pressed in [false, true] {
            for (index, key) in KEYS.into_iter().enumerate() {
                let bit = 1 << index;
                if (next & bit != 0) == pressed && (self.keys ^ next) & bit != 0 {
                    send(key, pressed)?;
                    self.keys ^= bit;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn pointer(
        &mut self,
        next: Option<(i16, i16)>,
        (width, height): (u32, u32),
        mut send: impl FnMut(i32, i32, PointerAction) -> Result<(), FfiError>,
    ) -> Result<(), FfiError> {
        let next = next.map(|(x, y)| (normalize_axis(x, width), normalize_axis(y, height)));
        match (self.pointer, next) {
            (None, Some((x, y))) => send(x, y, PointerAction::Pressed)?,
            (Some(old), Some((x, y))) if old != (x, y) => send(x, y, PointerAction::Dragged)?,
            (Some((x, y)), None) => send(x, y, PointerAction::Released)?,
            _ => {}
        }
        self.pointer = next;
        Ok(())
    }
}

fn mapped_keys(buttons: u16) -> u32 {
    let mapping = if buttons & R2 == 0 { NORMAL } else { KEYPAD };
    let mut keys = 0;
    for (button, code) in mapping.into_iter().enumerate() {
        if buttons & (1 << button) != 0 {
            if let Some(index) = KEYS.iter().position(|&key| key == code) {
                keys |= 1 << index;
            }
        }
    }
    keys
}

fn normalize_axis(value: i16, extent: u32) -> i32 {
    const EDGE: i64 = 0x7fff;
    let offset = i64::from(value).clamp(-EDGE, EDGE) + EDGE;
    let extent = i64::from(extent);
    (offset * extent / (2 * EDGE)).min(extent - 1) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_buttons_and_layer_changes_send_only_key_edges() {
        let mut state = InputState::default();
        let mut events = Vec::new();
        let mut send = |key, pressed| {
            events.push((key, pressed));
            Ok(())
        };
        let up = 1 << 4;
        let fire = 1 << 8;
        for sample in [up | fire, up | fire, up | R2, 0] {
            state.keys(sample, &mut send).unwrap();
        }
        assert_eq!(
            events,
            [
                (-1, true),
                (-5, true),
                (-1, false),
                (-5, false),
                (50, true),
                (50, false)
            ]
        );
    }

    #[test]
    fn keypad_has_every_digit_and_aliases_hold_one_key() {
        let mut state = InputState::default();
        let mut events = Vec::new();
        let mut send = |key, pressed| {
            events.push((key, pressed));
            Ok(())
        };
        for sample in [R2 | (1 << 3) | (1 << 11), R2 | (1 << 11), R2] {
            state.keys(sample, &mut send).unwrap();
        }
        assert_eq!(events, [(48, true), (48, false)]);
        assert_eq!(mapped_keys(u16::MAX), ((1 << KEYS.len()) - 1) & !0x7f);
    }

    #[test]
    fn pointer_edges_clamp_and_release_at_last_position() {
        let mut state = InputState::default();
        let mut events = Vec::new();
        for sample in [
            Some((i16::MIN, -0x7fff)),
            Some((0, 0)),
            Some((0, 0)),
            Some((0x7fff, 0x7fff)),
            None,
            None,
        ] {
            state
                .pointer(sample, (240, 320), |x, y, action| {
                    events.push((x, y, action));
                    Ok(())
                })
                .unwrap();
        }
        assert_eq!(
            events,
            [
                (0, 0, PointerAction::Pressed),
                (120, 160, PointerAction::Dragged),
                (239, 319, PointerAction::Dragged),
                (239, 319, PointerAction::Released),
            ]
        );
    }
}
