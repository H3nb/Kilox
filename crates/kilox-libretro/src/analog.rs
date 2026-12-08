// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic analog-stick decoding (4-way, 8-way keypad, radial 3x3, virtual pointer).

pub(crate) const DEVICE_ANALOG: u32 = 5;
pub(crate) const ANALOG_LEFT: u32 = 0;
pub(crate) const ANALOG_RIGHT: u32 = 1;
pub(crate) const ANALOG_X: u32 = 0;
pub(crate) const ANALOG_Y: u32 = 1;

// Radial deadzone with hysteresis (~37% engage, ~26% release) in Libretro i16 space.
const ENGAGE_RADIUS: i64 = 12_000;
const RELEASE_RADIUS: i64 = 8_500;
const ENGAGE_R2: i64 = ENGAGE_RADIUS * ENGAGE_RADIUS;
const RELEASE_R2: i64 = RELEASE_RADIUS * RELEASE_RADIUS;

// Axis hysteresis for 4-way navigation (~37% engage, ~26% release).
const AXIS_ENGAGE: i32 = 12_000;
const AXIS_RELEASE: i32 = 8_500;

// tan(22.5 deg) ~= 0.4142; wider/narrower margins add angular hysteresis so a
// held diagonal or cardinal key does not flicker across sector boundaries.
const TAN_ENTER_NUM: i64 = 414;
const TAN_KEEP_CARDINAL_NUM: i64 = 500; // ~26.6 deg
const TAN_KEEP_DIAGONAL_NUM: i64 = 340; // ~18.8 deg
const TAN_DEN: i64 = 1_000;

// Virtual pointer movement speed in Libretro normalized coordinates (-32767..=32767) per frame.
const POINTER_MAX_STEP: i32 = 1_100;
const POINTER_EDGE: i32 = 0x7fff;

/// One of the eight outer keys on a 3x3 mobile telephone keypad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sector8 {
    UpLeft,    // '1'
    Up,        // '2'
    UpRight,   // '3'
    Left,      // '4'
    Right,     // '6'
    DownLeft,  // '7'
    Down,      // '8'
    DownRight, // '9'
}

impl Sector8 {
    pub(crate) const fn keypad_code(self) -> i32 {
        match self {
            Self::UpLeft => b'1' as i32,
            Self::Up => b'2' as i32,
            Self::UpRight => b'3' as i32,
            Self::Left => b'4' as i32,
            Self::Right => b'6' as i32,
            Self::DownLeft => b'7' as i32,
            Self::Down => b'8' as i32,
            Self::DownRight => b'9' as i32,
        }
    }

    const fn is_cardinal(self) -> bool {
        matches!(self, Self::Up | Self::Down | Self::Left | Self::Right)
    }
}

/// Raw signed X/Y stick sample (`-32768..=32767`, negative Y is up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StickSample {
    pub(crate) x: i16,
    pub(crate) y: i16,
}

/// Per-frame analog stick samples for both sticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AnalogInput {
    pub(crate) left: StickSample,
    pub(crate) right: StickSample,
}

/// Persistent hysteresis and virtual-cursor state for analog sticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AnalogState {
    left_4way: [bool; 4], // up, down, left, right
    left_sector: Option<Sector8>,
    right_sector: Option<Sector8>,
    cursor_x: i32,
    cursor_y: i32,
}

impl AnalogState {
    /// Updates 4-way directional flags `[up, down, left, right]` from the left stick.
    pub(crate) fn update_left_4way(&mut self, sample: StickSample) -> [bool; 4] {
        self.left_sector = None;
        let x = i32::from(sample.x);
        let y = i32::from(sample.y);
        self.left_4way[0] = axis_active(-y, self.left_4way[0]);
        self.left_4way[1] = axis_active(y, self.left_4way[1]);
        self.left_4way[2] = axis_active(-x, self.left_4way[2]);
        self.left_4way[3] = axis_active(x, self.left_4way[3]);
        self.left_4way
    }

    /// Updates 8-sector keypad selection from the left stick (`1-4, 6-9`).
    pub(crate) fn update_left_8way(&mut self, sample: StickSample) -> Option<Sector8> {
        self.left_4way = [false; 4];
        self.left_sector = classify_sector_8(sample, self.left_sector);
        self.left_sector
    }

    /// Clears left stick latch state when disabled.
    pub(crate) fn clear_left(&mut self) {
        self.left_4way = [false; 4];
        self.left_sector = None;
    }

    /// Updates 8-sector radial 3x3 keypad selection from the right stick (`1-4, 6-9`).
    pub(crate) fn update_right_radial(&mut self, sample: StickSample) -> Option<Sector8> {
        self.right_sector = classify_sector_8(sample, self.right_sector);
        self.right_sector
    }

    /// Clears right stick radial latch state.
    pub(crate) fn clear_right_radial(&mut self) {
        self.right_sector = None;
    }

    /// Moves the virtual pointer cursor and returns normalized coordinates when `pressed`.
    pub(crate) fn update_virtual_pointer(
        &mut self,
        sample: StickSample,
        pressed: bool,
    ) -> Option<(i16, i16)> {
        self.right_sector = None;
        let dx = pointer_delta(sample.x);
        let dy = pointer_delta(sample.y);
        self.cursor_x = (self.cursor_x + dx).clamp(-POINTER_EDGE, POINTER_EDGE);
        self.cursor_y = (self.cursor_y + dy).clamp(-POINTER_EDGE, POINTER_EDGE);
        pressed.then_some((self.cursor_x as i16, self.cursor_y as i16))
    }
}

fn axis_active(value: i32, was_active: bool) -> bool {
    if was_active {
        value >= AXIS_RELEASE
    } else {
        value >= AXIS_ENGAGE
    }
}

fn pointer_delta(axis: i16) -> i32 {
    let raw = i32::from(axis);
    let abs = raw.abs();
    if abs < AXIS_RELEASE {
        return 0;
    }
    let span = POINTER_EDGE - AXIS_RELEASE;
    let scaled = ((abs - AXIS_RELEASE) * POINTER_MAX_STEP) / span;
    if raw < 0 {
        -scaled
    } else {
        scaled
    }
}

fn classify_sector_8(sample: StickSample, previous: Option<Sector8>) -> Option<Sector8> {
    let x = i64::from(sample.x);
    let y = i64::from(sample.y);
    let r2 = x * x + y * y;
    let threshold = if previous.is_some() {
        RELEASE_R2
    } else {
        ENGAGE_R2
    };
    if r2 < threshold {
        return None;
    }

    let ax = x.abs();
    let ay = y.abs();
    let tan_num = match previous {
        Some(prev) if prev.is_cardinal() => TAN_KEEP_CARDINAL_NUM,
        Some(_) => TAN_KEEP_DIAGONAL_NUM,
        None => TAN_ENTER_NUM,
    };

    if ay * TAN_DEN <= ax * tan_num {
        Some(if x < 0 { Sector8::Left } else { Sector8::Right })
    } else if ax * TAN_DEN <= ay * tan_num {
        Some(if y < 0 { Sector8::Up } else { Sector8::Down })
    } else {
        Some(match (x < 0, y < 0) {
            (true, true) => Sector8::UpLeft,
            (false, true) => Sector8::UpRight,
            (true, false) => Sector8::DownLeft,
            (false, false) => Sector8::DownRight,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_keypad_maps_all_eight_sectors_and_respects_hysteresis() {
        let mut state = AnalogState::default();
        assert_eq!(state.update_right_radial(StickSample { x: 0, y: 0 }), None);
        // Inside engage deadzone -> still idle.
        assert_eq!(
            state.update_right_radial(StickSample { x: 0, y: -11_000 }),
            None
        );
        // Engage Up ('2').
        let up = state.update_right_radial(StickSample { x: 0, y: -20_000 });
        assert_eq!(up.map(Sector8::keypad_code), Some(b'2' as i32));
        // Still held above release radius (~10_000 > 8_500).
        let still_up = state.update_right_radial(StickSample { x: 0, y: -10_000 });
        assert_eq!(still_up.map(Sector8::keypad_code), Some(b'2' as i32));
        // Drops below release radius.
        assert_eq!(
            state.update_right_radial(StickSample { x: 0, y: -7_000 }),
            None
        );

        let cases = [
            ((-20_000, -20_000), b'1'),
            ((0, -24_000), b'2'),
            ((20_000, -20_000), b'3'),
            ((-24_000, 0), b'4'),
            ((24_000, 0), b'6'),
            ((-20_000, 20_000), b'7'),
            ((0, 24_000), b'8'),
            ((20_000, 20_000), b'9'),
        ];
        for ((x, y), expected) in cases {
            state = AnalogState::default();
            let sector = state.update_right_radial(StickSample { x, y });
            assert_eq!(sector.map(Sector8::keypad_code), Some(expected as i32));
        }
    }

    #[test]
    fn four_way_supports_diagonals_and_virtual_pointer_clamps() {
        let mut state = AnalogState::default();
        assert_eq!(
            state.update_left_4way(StickSample {
                x: 20_000,
                y: -20_000,
            }),
            [true, false, false, true]
        );
        // Virtual pointer stays centered until moved and only emits while pressed.
        assert_eq!(
            state.update_virtual_pointer(StickSample { x: 32_767, y: 0 }, false),
            None
        );
        let pos = state
            .update_virtual_pointer(StickSample { x: 32_767, y: 0 }, true)
            .unwrap();
        assert!(pos.0 > 0);
        assert_eq!(pos.1, 0);
    }
}
