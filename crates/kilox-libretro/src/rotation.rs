// SPDX-License-Identifier: GPL-3.0-only
//! Screen rotation (`RETRO_ENVIRONMENT_SET_ROTATION`) and inverse directional input rotation.

use std::ffi::c_uint;

use crate::abi::Environment;
use crate::analog::StickSample;

const SET_ROTATION: c_uint = 1;

const DPAD_UP: u16 = 1 << 4;
const DPAD_DOWN: u16 = 1 << 5;
const DPAD_LEFT: u16 = 1 << 6;
const DPAD_RIGHT: u16 = 1 << 7;
const DPAD_MASK: u16 = DPAD_UP | DPAD_DOWN | DPAD_LEFT | DPAD_RIGHT;

/// Counter-clockwise display rotation passed to `RETRO_ENVIRONMENT_SET_ROTATION`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScreenRotation {
    #[default]
    Deg0,
    Deg90Ccw,
    Deg180,
    Deg270Ccw,
}

impl ScreenRotation {
    pub(crate) const fn retro_value(self) -> c_uint {
        match self {
            Self::Deg0 => 0,
            Self::Deg90Ccw => 1,
            Self::Deg180 => 2,
            Self::Deg270Ccw => 3,
        }
    }

    /// Maps physical D-Pad buttons into guest directional space matching the rotated screen.
    pub(crate) const fn rotate_dpad_buttons(self, buttons: u16) -> u16 {
        if matches!(self, Self::Deg0) || buttons & DPAD_MASK == 0 {
            return buttons;
        }
        let mut rotated = buttons & !DPAD_MASK;
        let up = buttons & DPAD_UP != 0;
        let down = buttons & DPAD_DOWN != 0;
        let left = buttons & DPAD_LEFT != 0;
        let right = buttons & DPAD_RIGHT != 0;
        match self {
            Self::Deg0 => buttons,
            // Image rotated 90 deg CCW -> guest right is now visual up.
            Self::Deg90Ccw => {
                if up {
                    rotated |= DPAD_RIGHT;
                }
                if right {
                    rotated |= DPAD_DOWN;
                }
                if down {
                    rotated |= DPAD_LEFT;
                }
                if left {
                    rotated |= DPAD_UP;
                }
                rotated
            }
            Self::Deg180 => {
                if up {
                    rotated |= DPAD_DOWN;
                }
                if down {
                    rotated |= DPAD_UP;
                }
                if left {
                    rotated |= DPAD_RIGHT;
                }
                if right {
                    rotated |= DPAD_LEFT;
                }
                rotated
            }
            // Image rotated 270 deg CCW (90 deg CW) -> guest left is now visual up.
            Self::Deg270Ccw => {
                if up {
                    rotated |= DPAD_LEFT;
                }
                if left {
                    rotated |= DPAD_DOWN;
                }
                if down {
                    rotated |= DPAD_RIGHT;
                }
                if right {
                    rotated |= DPAD_UP;
                }
                rotated
            }
        }
    }

    /// Maps a display-aligned analog stick sample into guest space (saturating `i16::MIN`).
    pub(crate) const fn rotate_stick(self, sample: StickSample) -> StickSample {
        match self {
            Self::Deg0 => sample,
            Self::Deg90Ccw => StickSample {
                x: sample.y.saturating_neg(),
                y: sample.x,
            },
            Self::Deg180 => StickSample {
                x: sample.x.saturating_neg(),
                y: sample.y.saturating_neg(),
            },
            Self::Deg270Ccw => StickSample {
                x: sample.y,
                y: sample.x.saturating_neg(),
            },
        }
    }
}

#[allow(unsafe_code)]
pub(crate) fn apply(environment: Environment, rotation: ScreenRotation) {
    let value = rotation.retro_value();
    // SAFETY: SET_ROTATION reads one live `unsigned` rotation discriminant.
    unsafe { environment(SET_ROTATION, (&raw const value).cast_mut().cast()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpad_and_stick_rotations_match_libretro_ccw_convention() {
        // 90 deg CCW: visual UP maps to guest RIGHT, visual RIGHT maps to guest DOWN.
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_dpad_buttons(DPAD_UP),
            DPAD_RIGHT
        );
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_dpad_buttons(DPAD_RIGHT),
            DPAD_DOWN
        );
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_dpad_buttons(DPAD_DOWN),
            DPAD_LEFT
        );
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_dpad_buttons(DPAD_LEFT),
            DPAD_UP
        );
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_stick(StickSample { x: 0, y: -20_000 }),
            StickSample { x: 20_000, y: 0 }
        );

        // 270 deg CCW (90 deg CW): visual UP maps to guest LEFT.
        assert_eq!(
            ScreenRotation::Deg270Ccw.rotate_dpad_buttons(DPAD_UP),
            DPAD_LEFT
        );
        assert_eq!(
            ScreenRotation::Deg270Ccw.rotate_stick(StickSample { x: 0, y: -20_000 }),
            StickSample { x: -20_000, y: 0 }
        );

        // 180 deg inverts both axes without overflowing i16::MIN.
        assert_eq!(
            ScreenRotation::Deg180.rotate_stick(StickSample {
                x: i16::MIN,
                y: 12_000,
            }),
            StickSample {
                x: i16::MAX,
                y: -12_000,
            }
        );

        // Non-D-pad bits are preserved verbatim.
        let fire = 1 << 8;
        assert_eq!(
            ScreenRotation::Deg90Ccw.rotate_dpad_buttons(DPAD_UP | fire),
            DPAD_RIGHT | fire
        );
    }
}
