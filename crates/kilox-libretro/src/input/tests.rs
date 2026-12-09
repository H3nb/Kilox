// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::analog::StickSample;

#[test]
fn held_buttons_and_layer_changes_send_only_key_edges() {
    let mut state = InputState::default();
    let mut events = Vec::new();
    let mut send = |event| {
        events.push(event);
        Ok(())
    };
    let up = 1 << 4;
    let fire = 1 << 8;
    for sample in [up | fire, up | fire, up | R2, 0] {
        state
            .update_controls(
                sample,
                AnalogInput::default(),
                0,
                Options::DEFAULT,
                &mut send,
            )
            .unwrap();
    }
    assert_eq!(
        events,
        [
            KeyEvent::Pressed(-1),
            KeyEvent::Pressed(-5),
            KeyEvent::Released(-1),
            KeyEvent::Released(-5),
            KeyEvent::Pressed(50),
            KeyEvent::Released(50),
        ]
    );
}

#[test]
fn keypad_has_every_digit_clear_and_aliases_hold_one_key() {
    let mut state = InputState::default();
    let mut events = Vec::new();
    let mut send = |event| {
        events.push(event);
        Ok(())
    };
    for sample in [R2 | (1 << 3) | (1 << 11), R2 | (1 << 11), R2] {
        state
            .update_controls(
                sample,
                AnalogInput::default(),
                0,
                Options::DEFAULT,
                &mut send,
            )
            .unwrap();
    }
    assert_eq!(events, [KeyEvent::Pressed(48), KeyEvent::Released(48)]);
    // Keypad layer covers every digit 0-9, *, #, plus Clear (-8 at bit 7).
    assert_eq!(
        mapped_buttons(u16::MAX, true, Options::DEFAULT),
        ((1 << KEYS.len()) - 1) & !0x7f
    );
}

#[test]
fn dpad_modes_and_analog_modes_merge_keys_cleanly() {
    let mut state = InputState::default();
    let mut events = Vec::new();
    let mut options = Options::DEFAULT;
    options.dpad_mode = DpadMode::Both;
    options.left_analog = LeftAnalogMode::Keypad8;
    options.right_analog = RightAnalogMode::RadialKeypad;

    let analog = AnalogInput {
        left: StickSample {
            x: -20_000,
            y: -20_000,
        }, // '1'
        right: StickSample {
            x: 20_000,
            y: 20_000,
        }, // '9'
    };
    state
        .update_controls(DPAD_UP | R3, analog, 0, options, |event| {
            events.push(event);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        events,
        [
            KeyEvent::Pressed(-1),
            KeyEvent::Pressed(b'1' as i32),
            KeyEvent::Pressed(b'2' as i32),
            KeyEvent::Pressed(b'5' as i32),
            KeyEvent::Pressed(b'9' as i32),
        ]
    );
}

#[test]
fn toggle_shift_emits_osd_notices_and_switches_layers() {
    let mut state = InputState::default();
    let mut options = Options::DEFAULT;
    options.keypad_shift = KeypadShiftMode::Toggle;
    let mut events = Vec::new();

    let first = state
        .update_controls(R2, AnalogInput::default(), 0, options, |e| {
            events.push(e);
            Ok(())
        })
        .unwrap();
    assert_eq!(first.osd_notice, Some(c"Kilox: Keypad Mode ON"));

    // Holding R2 does not re-toggle.
    let held = state
        .update_controls(R2, AnalogInput::default(), 0, options, |e| {
            events.push(e);
            Ok(())
        })
        .unwrap();
    assert_eq!(held.osd_notice, None);

    // Releasing R2 keeps keypad mode active, so D-Pad Up sends '2'.
    let up_in_keypad = state
        .update_controls(DPAD_UP, AnalogInput::default(), 0, options, |e| {
            events.push(e);
            Ok(())
        })
        .unwrap();
    assert_eq!(up_in_keypad.osd_notice, None);
    assert_eq!(events, [KeyEvent::Pressed(b'2' as i32)]);

    // Tapping R2 again disables keypad mode.
    let off = state
        .update_controls(R2, AnalogInput::default(), 0, options, |e| {
            events.push(e);
            Ok(())
        })
        .unwrap();
    assert_eq!(off.osd_notice, Some(c"Kilox: Keypad Mode OFF"));
}

#[test]
fn deterministic_key_repeat_fires_after_delay_and_respects_toggle() {
    let mut state = InputState::default();
    let mut repeats = 0usize;
    for _ in 0..(REPEAT_DELAY_FRAMES + REPEAT_INTERVAL_FRAMES * 2) {
        state
            .update_controls(
                DPAD_UP,
                AnalogInput::default(),
                0,
                Options::DEFAULT,
                |event| {
                    if event == KeyEvent::Repeated(-1) {
                        repeats += 1;
                    }
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(repeats, 3);

    let mut no_repeat = Options::DEFAULT;
    no_repeat.key_repeat = false;
    let mut state_off = InputState::default();
    let mut repeats_off = 0usize;
    for _ in 0..40 {
        state_off
            .update_controls(DPAD_UP, AnalogInput::default(), 0, no_repeat, |event| {
                if matches!(event, KeyEvent::Repeated(_)) {
                    repeats_off += 1;
                }
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(repeats_off, 0);
}

#[test]
fn screen_rotation_auto_rotates_dpad_and_left_stick_when_enabled() {
    let mut state = InputState::default();
    let mut options = Options::DEFAULT;
    options.rotation = crate::rotation::ScreenRotation::Deg90Ccw;
    options.rotate_input = true;

    let mut events = Vec::new();
    state
        .update_controls(
            DPAD_UP,
            AnalogInput {
                left: StickSample { x: 0, y: -24_000 },
                right: StickSample::default(),
            },
            0,
            options,
            |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap();
    // 90 deg CCW display -> physical UP maps to guest RIGHT (-4).
    assert_eq!(events, [KeyEvent::Pressed(-4)]);

    // Disabling auto-rotate sends unrotated UP (-1).
    let mut unrotated = InputState::default();
    options.rotate_input = false;
    let mut raw_events = Vec::new();
    unrotated
        .update_controls(DPAD_UP, AnalogInput::default(), 0, options, |event| {
            raw_events.push(event);
            Ok(())
        })
        .unwrap();
    assert_eq!(raw_events, [KeyEvent::Pressed(-1)]);
}

#[test]
fn pointer_edges_clamp_track_multitouch_and_release_at_last_position() {
    let mut state = InputState::default();
    let mut events = Vec::new();
    for sample in [
        [Some((i16::MIN, -0x7fff)), None, None, None],
        [Some((0, 0)), Some((0x7fff, -0x7fff)), None, None],
        [Some((0, 0)), Some((0x7fff, -0x7fff)), None, None],
        [Some((0x7fff, 0x7fff)), None, None, None],
        [None, None, None, None],
        [None, None, None, None],
    ] {
        state
            .pointers(sample, (240, 320), |id, x, y, action| {
                events.push((id, x, y, action));
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(
        events,
        [
            (0, 0, 0, PointerAction::Pressed),
            (0, 120, 160, PointerAction::Dragged),
            (1, 239, 0, PointerAction::Pressed),
            (0, 239, 319, PointerAction::Dragged),
            (1, 239, 0, PointerAction::Released),
            (0, 239, 319, PointerAction::Released),
        ]
    );
}
