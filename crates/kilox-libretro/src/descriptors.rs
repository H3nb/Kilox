// SPDX-License-Identifier: GPL-3.0-only
//! Libretro input descriptor registration for RetroArch's Controls menu.

use std::ffi::{c_char, c_uint};
use std::ptr::null;

use crate::abi::Environment;
use crate::analog::{ANALOG_LEFT, ANALOG_RIGHT, ANALOG_X, ANALOG_Y, DEVICE_ANALOG};
use crate::input::DEVICE_JOYPAD;
use crate::options::{DpadMode, KeypadShiftMode, LeftAnalogMode, Options, RightAnalogMode};

const SET_INPUT_DESCRIPTORS: c_uint = 11;

#[repr(C)]
struct InputDescriptor {
    port: c_uint,
    device: c_uint,
    index: c_uint,
    id: c_uint,
    description: *const c_char,
}

#[allow(unsafe_code)]
pub(crate) fn register(environment: Environment, options: Options) {
    let (up, down, left, right) = match options.dpad_mode {
        DpadMode::Arrows => (
            c"D-Pad Up (2 w/ R2)",
            c"D-Pad Down (8 w/ R2)",
            c"D-Pad Left (4 w/ R2)",
            c"D-Pad Right (6 w/ R2)",
        ),
        DpadMode::Keypad => (
            c"Keypad 2 (Up)",
            c"Keypad 8 (Down)",
            c"Keypad 4 (Left)",
            c"Keypad 6 (Right)",
        ),
        DpadMode::Both => (
            c"D-Pad Up + Key 2",
            c"D-Pad Down + Key 8",
            c"D-Pad Left + Key 4",
            c"D-Pad Right + Key 6",
        ),
    };
    let shift = match options.keypad_shift {
        KeypadShiftMode::Hold => c"Keypad Shift (Hold)",
        KeypadShiftMode::Toggle => c"Keypad Shift (Toggle)",
    };
    let r3 = match options.right_analog {
        RightAnalogMode::RadialKeypad => c"Key 5 (Radial Center)",
        RightAnalogMode::Pointer => c"Virtual Pointer Tap",
        RightAnalogMode::Off => c"Key 9",
    };
    let left_stick_x = match options.left_analog {
        LeftAnalogMode::Arrows => c"Left Stick X (Arrows)",
        LeftAnalogMode::Keypad8 => c"Left Stick X (Keypad 8-Way)",
        LeftAnalogMode::Keypad4 => c"Left Stick X (Keypad 4/6)",
        LeftAnalogMode::Off => c"Left Stick X (Disabled)",
    };
    let left_stick_y = match options.left_analog {
        LeftAnalogMode::Arrows => c"Left Stick Y (Arrows)",
        LeftAnalogMode::Keypad8 => c"Left Stick Y (Keypad 8-Way)",
        LeftAnalogMode::Keypad4 => c"Left Stick Y (Keypad 2/8)",
        LeftAnalogMode::Off => c"Left Stick Y (Disabled)",
    };
    let right_stick_x = match options.right_analog {
        RightAnalogMode::RadialKeypad => c"Right Stick X (Radial Keypad 1-9)",
        RightAnalogMode::Pointer => c"Right Stick X (Virtual Pointer)",
        RightAnalogMode::Off => c"Right Stick X (Disabled)",
    };
    let right_stick_y = match options.right_analog {
        RightAnalogMode::RadialKeypad => c"Right Stick Y (Radial Keypad 1-9)",
        RightAnalogMode::Pointer => c"Right Stick Y (Virtual Pointer)",
        RightAnalogMode::Off => c"Right Stick Y (Disabled)",
    };

    let descriptors = [
        joypad(0, c"Right Softkey (7 w/ R2)"),
        joypad(1, c"Left Softkey (9 w/ R2)"),
        joypad(2, c"Key # (Pound)"),
        joypad(3, c"Key 0"),
        joypad(4, up),
        joypad(5, down),
        joypad(6, left),
        joypad(7, right),
        joypad(8, c"Fire / OK (3 w/ R2)"),
        joypad(9, c"Key 5"),
        joypad(10, c"Key 4 (1 w/ R2)"),
        joypad(11, c"Key 6 (0 w/ R2)"),
        joypad(12, c"Key * (Star)"),
        joypad(13, shift),
        joypad(14, c"Key 1 (Clear/Back w/ R2)"),
        joypad(15, r3),
        analog(ANALOG_LEFT, ANALOG_X, left_stick_x),
        analog(ANALOG_LEFT, ANALOG_Y, left_stick_y),
        analog(ANALOG_RIGHT, ANALOG_X, right_stick_x),
        analog(ANALOG_RIGHT, ANALOG_Y, right_stick_y),
        InputDescriptor {
            port: 0,
            device: 0,
            index: 0,
            id: 0,
            description: null(),
        },
    ];

    // SAFETY: SET_INPUT_DESCRIPTORS copies the NULL-terminated repr(C) array
    // during this synchronous callback. Every description is a static CStr.
    unsafe {
        environment(
            SET_INPUT_DESCRIPTORS,
            descriptors.as_ptr().cast_mut().cast(),
        )
    };
}

fn joypad(id: c_uint, description: &'static std::ffi::CStr) -> InputDescriptor {
    InputDescriptor {
        port: 0,
        device: DEVICE_JOYPAD,
        index: 0,
        id,
        description: description.as_ptr(),
    }
}

fn analog(index: c_uint, id: c_uint, description: &'static std::ffi::CStr) -> InputDescriptor {
    InputDescriptor {
        port: 0,
        device: DEVICE_ANALOG,
        index,
        id,
        description: description.as_ptr(),
    }
}
