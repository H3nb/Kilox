// SPDX-License-Identifier: MPL-2.0
//! Libretro Core Options v2 (with legacy SET_VARIABLES fallback) and live updates.

use std::ffi::{c_char, c_uint, CStr};
use std::ptr::null;

use kilox_ffi::DeviceProfile;

use crate::abi::{Callbacks, Environment};
use crate::resolution;
use crate::rotation::ScreenRotation;

const GET_VARIABLE: c_uint = 15;
const SET_VARIABLES: c_uint = 16;
const GET_VARIABLE_UPDATE: c_uint = 17;
const GET_CORE_OPTIONS_VERSION: c_uint = 52;
const SET_CORE_OPTIONS_V2: c_uint = 67;
const NUM_CORE_OPTION_VALUES_MAX: usize = 128;

const DEVICE_PROFILE: &CStr = c"kilox_device_profile";
const RESOLUTION: &CStr = c"kilox_resolution";
const CUSTOM_WIDTH: &CStr = c"kilox_custom_width";
const CUSTOM_HEIGHT: &CStr = c"kilox_custom_height";
const ROTATION: &CStr = c"kilox_rotation";
const LOCALE: &CStr = c"kilox_locale";
const DPAD_MODE: &CStr = c"kilox_dpad_mode";
const LEFT_ANALOG: &CStr = c"kilox_left_analog";
const RIGHT_ANALOG: &CStr = c"kilox_right_analog";
const KEYPAD_SHIFT: &CStr = c"kilox_keypad_shift";
const KEY_REPEAT: &CStr = c"kilox_key_repeat";
const ROTATE_INPUT: &CStr = c"kilox_rotate_input";
const RUMBLE: &CStr = c"kilox_rumble";
const FRAME_BUDGET: &CStr = c"kilox_frame_budget";

const CAT_SYSTEM: &CStr = c"system";
const CAT_CONTROLS: &CStr = c"controls";
const CAT_PERFORMANCE: &CStr = c"performance";

#[repr(C)]
pub(crate) struct Variable {
    pub(crate) key: *const c_char,
    pub(crate) value: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CoreOptionValue {
    pub(crate) value: *const c_char,
    pub(crate) label: *const c_char,
}

impl CoreOptionValue {
    const EMPTY: Self = Self {
        value: null(),
        label: null(),
    };

    const fn new(value: &'static CStr, label: &'static CStr) -> Self {
        Self {
            value: value.as_ptr(),
            label: label.as_ptr(),
        }
    }
}

#[repr(C)]
pub(crate) struct CoreOptionV2Category {
    pub(crate) key: *const c_char,
    pub(crate) desc: *const c_char,
    pub(crate) info: *const c_char,
}

#[repr(C)]
pub(crate) struct CoreOptionV2Definition {
    pub(crate) key: *const c_char,
    pub(crate) desc: *const c_char,
    pub(crate) desc_categorized: *const c_char,
    pub(crate) info: *const c_char,
    pub(crate) info_categorized: *const c_char,
    pub(crate) category_key: *const c_char,
    pub(crate) values: [CoreOptionValue; NUM_CORE_OPTION_VALUES_MAX],
    pub(crate) default_value: *const c_char,
}

#[repr(C)]
pub(crate) struct CoreOptionsV2 {
    pub(crate) categories: *mut CoreOptionV2Category,
    pub(crate) definitions: *mut CoreOptionV2Definition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DpadMode {
    Arrows,
    Keypad,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftAnalogMode {
    Arrows,
    Keypad8,
    Keypad4,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RightAnalogMode {
    RadialKeypad,
    Pointer,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeypadShiftMode {
    Hold,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LiveOptions {
    pub(crate) rotation: ScreenRotation,
    pub(crate) dpad_mode: DpadMode,
    pub(crate) left_analog: LeftAnalogMode,
    pub(crate) right_analog: RightAnalogMode,
    pub(crate) keypad_shift: KeypadShiftMode,
    pub(crate) key_repeat: bool,
    pub(crate) rotate_input: bool,
    pub(crate) rumble: bool,
    pub(crate) frame_budget: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) device_profile: DeviceProfile,
    pub(crate) dimensions: (u32, u32),
    pub(crate) rotation: ScreenRotation,
    pub(crate) locale: &'static str,
    pub(crate) dpad_mode: DpadMode,
    pub(crate) left_analog: LeftAnalogMode,
    pub(crate) right_analog: RightAnalogMode,
    pub(crate) keypad_shift: KeypadShiftMode,
    pub(crate) key_repeat: bool,
    pub(crate) rotate_input: bool,
    pub(crate) rumble: bool,
    pub(crate) frame_budget: usize,
}

impl Options {
    pub(crate) const DEFAULT: Self = Self {
        device_profile: DeviceProfile::SonyEricssonK800i,
        dimensions: (240, 320),
        rotation: ScreenRotation::Deg0,
        locale: "en-US",
        dpad_mode: DpadMode::Arrows,
        left_analog: LeftAnalogMode::Arrows,
        right_analog: RightAnalogMode::RadialKeypad,
        keypad_shift: KeypadShiftMode::Hold,
        key_repeat: true,
        rotate_input: true,
        rumble: true,
        frame_budget: 250_000,
    };

    pub(crate) fn read(callbacks: Callbacks) -> Self {
        let Some(environment) = callbacks.environment else {
            return Self::DEFAULT;
        };
        let live = read_live(environment);
        let custom_width = variable(environment, CUSTOM_WIDTH, resolution::parse_axis).flatten();
        let custom_height = variable(environment, CUSTOM_HEIGHT, resolution::parse_axis).flatten();
        let dimensions = variable(environment, RESOLUTION, |value| {
            resolution::resolve(Some(value), custom_width, custom_height)
        })
        .unwrap_or(Self::DEFAULT.dimensions);
        Self {
            device_profile: variable(environment, DEVICE_PROFILE, |value| {
                match value.to_bytes() {
                    b"Generic" => DeviceProfile::Generic,
                    b"NokiaS40" => DeviceProfile::NokiaS40,
                    b"NokiaTouch" => DeviceProfile::NokiaTouch,
                    b"Siemens" => DeviceProfile::Siemens,
                    _ => Self::DEFAULT.device_profile,
                }
            })
            .unwrap_or(Self::DEFAULT.device_profile),
            dimensions,
            rotation: live.rotation,
            locale: variable(environment, LOCALE, |value| match value.to_bytes() {
                b"en-GB" => "en-GB",
                b"id-ID" => "id-ID",
                b"ja-JP" => "ja-JP",
                b"ru-RU" => "ru-RU",
                b"zh-CN" => "zh-CN",
                _ => Self::DEFAULT.locale,
            })
            .unwrap_or(Self::DEFAULT.locale),
            dpad_mode: live.dpad_mode,
            left_analog: live.left_analog,
            right_analog: live.right_analog,
            keypad_shift: live.keypad_shift,
            key_repeat: live.key_repeat,
            rotate_input: live.rotate_input,
            rumble: live.rumble,
            frame_budget: live.frame_budget,
        }
    }

    pub(crate) fn apply_live(&mut self, live: LiveOptions) -> (bool, bool) {
        let controls_changed = self.dpad_mode != live.dpad_mode
            || self.left_analog != live.left_analog
            || self.right_analog != live.right_analog
            || self.keypad_shift != live.keypad_shift;
        let rotation_changed = self.rotation != live.rotation;
        self.rotation = live.rotation;
        self.dpad_mode = live.dpad_mode;
        self.left_analog = live.left_analog;
        self.right_analog = live.right_analog;
        self.keypad_shift = live.keypad_shift;
        self.key_repeat = live.key_repeat;
        self.rotate_input = live.rotate_input;
        self.rumble = live.rumble;
        self.frame_budget = live.frame_budget;
        (controls_changed, rotation_changed)
    }
}

#[allow(unsafe_code)]
pub(crate) fn register(environment: Environment) {
    let mut version: c_uint = 0;
    // SAFETY: GET_CORE_OPTIONS_VERSION writes one live unsigned int.
    let supported = unsafe { environment(GET_CORE_OPTIONS_VERSION, (&raw mut version).cast()) };
    if supported && version >= 2 {
        register_v2(environment);
    } else {
        register_legacy(environment);
    }
}

#[allow(unsafe_code)]
fn register_v2(environment: Environment) {
    let mut categories = [
        CoreOptionV2Category {
            key: CAT_SYSTEM.as_ptr(),
            desc: c"System & Display".as_ptr(),
            info: c"Device identity, screen resolution, and locale (reload content to apply)."
                .as_ptr(),
        },
        CoreOptionV2Category {
            key: CAT_CONTROLS.as_ptr(),
            desc: c"Controls & Analog".as_ptr(),
            info: c"D-pad mapping, analog sticks, keypad shift mode, and key repeat (live)."
                .as_ptr(),
        },
        CoreOptionV2Category {
            key: CAT_PERFORMANCE.as_ptr(),
            desc: c"Performance".as_ptr(),
            info: c"Per-frame VM execution budget tuning (live).".as_ptr(),
        },
        CoreOptionV2Category {
            key: null(),
            desc: null(),
            info: null(),
        },
    ];

    let mut definitions = [
        def_v2(
            DEVICE_PROFILE,
            c"System > Device Profile (Reload)",
            c"Device Profile (Reload)",
            c"Phone identity reported to MIDlets via system properties.",
            CAT_SYSTEM,
            &[
                (c"SonyEricssonK800i", c"Sony Ericsson K800i"),
                (c"Generic", c"Generic MIDP 2.0"),
                (c"NokiaS40", c"Nokia Series 40 (UI 1.4)"),
                (c"NokiaTouch", c"Nokia Touch (UI 1.6)"),
                (c"Siemens", c"Siemens"),
            ],
            c"SonyEricssonK800i",
        ),
        def_v2(
            RESOLUTION,
            c"System > Screen Resolution (Reload)",
            c"Screen Resolution (Reload)",
            c"Popular J2ME presets, or select Custom for rare resolutions.",
            CAT_SYSTEM,
            resolution::RESOLUTION_CHOICES,
            c"240x320",
        ),
        def_v2(
            CUSTOM_WIDTH,
            c"System > Custom Width (Reload)",
            c"Custom Width (Reload)",
            c"Used when Screen Resolution is Custom (64-1024; any integer works in .opt).",
            CAT_SYSTEM,
            resolution::CUSTOM_WIDTH_CHOICES,
            c"240",
        ),
        def_v2(
            CUSTOM_HEIGHT,
            c"System > Custom Height (Reload)",
            c"Custom Height (Reload)",
            c"Used when Screen Resolution is Custom (64-1024; any integer works in .opt).",
            CAT_SYSTEM,
            resolution::CUSTOM_HEIGHT_CHOICES,
            c"320",
        ),
        def_v2(
            ROTATION,
            c"System > Screen Rotation",
            c"Screen Rotation",
            c"Rotate output for sideways landscape MIDlets (updates live).",
            CAT_SYSTEM,
            &[
                (c"0", c"0 deg (Normal)"),
                (c"90", c"90 deg CCW (Landscape Left)"),
                (c"180", c"180 deg (Inverted)"),
                (c"270", c"270 deg CCW / 90 deg CW (Landscape Right)"),
            ],
            c"0",
        ),
        def_v2(
            LOCALE,
            c"System > Locale (Reload)",
            c"Locale (Reload)",
            c"MIDP locale reported via microedition.locale.",
            CAT_SYSTEM,
            &[
                (c"en-US", c"English (US)"),
                (c"en-GB", c"English (UK)"),
                (c"id-ID", c"Indonesian"),
                (c"ja-JP", c"Japanese"),
                (c"ru-RU", c"Russian"),
                (c"zh-CN", c"Chinese (Simplified)"),
            ],
            c"en-US",
        ),
        def_v2(
            DPAD_MODE,
            c"Controls > D-Pad Mode",
            c"D-Pad Mode",
            c"Switch to Keypad 2/4/6/8 if a game ignores standard arrow keys.",
            CAT_CONTROLS,
            &[
                (c"arrows", c"Arrows (-1..-4)"),
                (c"keypad", c"Keypad (2/4/6/8)"),
                (c"both", c"Arrows + Keypad"),
            ],
            c"arrows",
        ),
        def_v2(
            LEFT_ANALOG,
            c"Controls > Left Analog Stick",
            c"Left Analog Stick",
            c"Keypad 8-Way maps diagonals directly to 1, 3, 7, and 9.",
            CAT_CONTROLS,
            &[
                (c"arrows", c"Arrows 4-Way (-1..-4)"),
                (c"keypad8", c"Keypad 8-Way (1-4, 6-9)"),
                (c"keypad4", c"Keypad 4-Way (2/4/6/8)"),
                (c"off", c"Disabled"),
            ],
            c"arrows",
        ),
        def_v2(
            RIGHT_ANALOG,
            c"Controls > Right Analog Stick",
            c"Right Analog Stick",
            c"Radial Keypad maps 1-9 around the stick (R3 = 5) without holding R2.",
            CAT_CONTROLS,
            &[
                (c"radial_keypad", c"Radial Keypad 3x3 (1-9, R3=5)"),
                (c"pointer", c"Virtual Pointer (R3=Tap)"),
                (c"off", c"Disabled (R3=9)"),
            ],
            c"radial_keypad",
        ),
        def_v2(
            KEYPAD_SHIFT,
            c"Controls > Keypad Shift (R2)",
            c"Keypad Shift (R2)",
            c"Toggle mode is easier on mobile overlays; shows an OSD toast.",
            CAT_CONTROLS,
            &[(c"hold", c"Hold R2"), (c"toggle", c"Toggle R2 (OSD)")],
            c"hold",
        ),
        def_v2(
            KEY_REPEAT,
            c"Controls > Key Repeat",
            c"Key Repeat",
            c"Send deterministic keyRepeated events while holding a button.",
            CAT_CONTROLS,
            &[(c"on", c"Enabled"), (c"off", c"Disabled")],
            c"on",
        ),
        def_v2(
            ROTATE_INPUT,
            c"Controls > Auto-Rotate Directional Input",
            c"Auto-Rotate Directional Input",
            c"Automatically rotate D-Pad and Left Stick directions with Screen Rotation.",
            CAT_CONTROLS,
            &[(c"on", c"Enabled"), (c"off", c"Disabled")],
            c"on",
        ),
        def_v2(
            RUMBLE,
            c"Controls > Vibration / Rumble",
            c"Vibration / Rumble",
            c"Forward guest vibration calls to device haptics or gamepad rumble.",
            CAT_CONTROLS,
            &[(c"on", c"Enabled"), (c"off", c"Disabled")],
            c"on",
        ),
        def_v2(
            FRAME_BUDGET,
            c"Performance > Frame Instruction Budget",
            c"Frame Instruction Budget",
            c"Lower if heavy 3D games drop FPS; raise if gameplay runs slow.",
            CAT_PERFORMANCE,
            &[
                (c"250000", c"250,000 (Default)"),
                (c"100000", c"100,000 (Lighter CPU)"),
                (c"500000", c"500,000 (Faster VM)"),
                (c"1000000", c"1,000,000 (Maximum)"),
            ],
            c"250000",
        ),
        empty_def_v2(),
    ];

    let mut payload = CoreOptionsV2 {
        categories: categories.as_mut_ptr(),
        definitions: definitions.as_mut_ptr(),
    };
    // SAFETY: SET_CORE_OPTIONS_V2 copies the NULL-terminated categories and
    // definitions arrays during this synchronous call. All strings are static.
    unsafe { environment(SET_CORE_OPTIONS_V2, (&raw mut payload).cast()) };
}

fn def_v2(
    key: &'static CStr,
    desc: &'static CStr,
    desc_categorized: &'static CStr,
    info: &'static CStr,
    category_key: &'static CStr,
    choices: &[(&'static CStr, &'static CStr)],
    default_value: &'static CStr,
) -> CoreOptionV2Definition {
    let mut values = [CoreOptionValue::EMPTY; NUM_CORE_OPTION_VALUES_MAX];
    // Keep the final slot EMPTY as the required NULL sentinel.
    for (slot, &(value, label)) in values[..NUM_CORE_OPTION_VALUES_MAX - 1]
        .iter_mut()
        .zip(choices.iter())
    {
        *slot = CoreOptionValue::new(value, label);
    }
    CoreOptionV2Definition {
        key: key.as_ptr(),
        desc: desc.as_ptr(),
        desc_categorized: desc_categorized.as_ptr(),
        info: info.as_ptr(),
        info_categorized: info.as_ptr(),
        category_key: category_key.as_ptr(),
        values,
        default_value: default_value.as_ptr(),
    }
}

fn empty_def_v2() -> CoreOptionV2Definition {
    CoreOptionV2Definition {
        key: null(),
        desc: null(),
        desc_categorized: null(),
        info: null(),
        info_categorized: null(),
        category_key: null(),
        values: [CoreOptionValue::EMPTY; NUM_CORE_OPTION_VALUES_MAX],
        default_value: null(),
    }
}

#[allow(unsafe_code)]
fn register_legacy(environment: Environment) {
    let variables = [
        entry(
            DEVICE_PROFILE,
            c"Device profile; SonyEricssonK800i|Generic|NokiaS40|NokiaTouch|Siemens",
        ),
        entry(RESOLUTION, resolution::LEGACY_RESOLUTION_VALUE),
        entry(CUSTOM_WIDTH, resolution::LEGACY_CUSTOM_WIDTH_VALUE),
        entry(CUSTOM_HEIGHT, resolution::LEGACY_CUSTOM_HEIGHT_VALUE),
        entry(ROTATION, c"Screen rotation; 0|90|180|270"),
        entry(
            LOCALE,
            c"Locale (reload content); en-US|en-GB|id-ID|ja-JP|ru-RU|zh-CN",
        ),
        entry(DPAD_MODE, c"D-Pad mode; arrows|keypad|both"),
        entry(
            LEFT_ANALOG,
            c"Left analog stick; arrows|keypad8|keypad4|off",
        ),
        entry(
            RIGHT_ANALOG,
            c"Right analog stick; radial_keypad|pointer|off",
        ),
        entry(KEYPAD_SHIFT, c"Keypad shift (R2); hold|toggle"),
        entry(KEY_REPEAT, c"Key repeat; on|off"),
        entry(ROTATE_INPUT, c"Auto-rotate directional input; on|off"),
        entry(RUMBLE, c"Vibration / rumble; on|off"),
        entry(
            FRAME_BUDGET,
            c"Frame instruction budget; 250000|100000|500000|1000000",
        ),
        Variable {
            key: null(),
            value: null(),
        },
    ];
    // SAFETY: The frontend copies the terminated repr(C) array during the call.
    // Its strings have static storage. SET_VARIABLES treats the array as read-only.
    unsafe { environment(SET_VARIABLES, variables.as_ptr().cast_mut().cast()) };
}

fn entry(key: &CStr, value: &CStr) -> Variable {
    Variable {
        key: key.as_ptr(),
        value: value.as_ptr(),
    }
}

#[allow(unsafe_code)]
pub(crate) fn updated_live(callbacks: Callbacks) -> Option<LiveOptions> {
    let environment = callbacks.environment?;
    let mut changed: u8 = 0;
    // SAFETY: GET_VARIABLE_UPDATE writes one C bool (1 byte on supported targets)
    // to this live out parameter. Reading as `u8` avoids UB on non-0/1 values.
    let available = unsafe { environment(GET_VARIABLE_UPDATE, (&raw mut changed).cast()) };
    (available && changed != 0).then(|| read_live(environment))
}

fn read_live(environment: Environment) -> LiveOptions {
    LiveOptions {
        rotation: variable(environment, ROTATION, |value| match value.to_bytes() {
            b"90" => ScreenRotation::Deg90Ccw,
            b"180" => ScreenRotation::Deg180,
            b"270" => ScreenRotation::Deg270Ccw,
            _ => Options::DEFAULT.rotation,
        })
        .unwrap_or(Options::DEFAULT.rotation),
        dpad_mode: variable(environment, DPAD_MODE, |value| match value.to_bytes() {
            b"keypad" => DpadMode::Keypad,
            b"both" => DpadMode::Both,
            _ => Options::DEFAULT.dpad_mode,
        })
        .unwrap_or(Options::DEFAULT.dpad_mode),
        left_analog: variable(environment, LEFT_ANALOG, |value| match value.to_bytes() {
            b"keypad8" => LeftAnalogMode::Keypad8,
            b"keypad4" => LeftAnalogMode::Keypad4,
            b"off" => LeftAnalogMode::Off,
            _ => Options::DEFAULT.left_analog,
        })
        .unwrap_or(Options::DEFAULT.left_analog),
        right_analog: variable(environment, RIGHT_ANALOG, |value| match value.to_bytes() {
            b"pointer" => RightAnalogMode::Pointer,
            b"off" => RightAnalogMode::Off,
            _ => Options::DEFAULT.right_analog,
        })
        .unwrap_or(Options::DEFAULT.right_analog),
        keypad_shift: variable(environment, KEYPAD_SHIFT, |value| match value.to_bytes() {
            b"toggle" => KeypadShiftMode::Toggle,
            _ => Options::DEFAULT.keypad_shift,
        })
        .unwrap_or(Options::DEFAULT.keypad_shift),
        key_repeat: variable(environment, KEY_REPEAT, |value| value.to_bytes() != b"off")
            .unwrap_or(Options::DEFAULT.key_repeat),
        rotate_input: variable(environment, ROTATE_INPUT, |value| {
            value.to_bytes() != b"off"
        })
        .unwrap_or(Options::DEFAULT.rotate_input),
        rumble: variable(environment, RUMBLE, |value| value.to_bytes() != b"off")
            .unwrap_or(Options::DEFAULT.rumble),
        frame_budget: variable(environment, FRAME_BUDGET, |value| match value.to_bytes() {
            b"100000" => 100_000,
            b"500000" => 500_000,
            b"1000000" => 1_000_000,
            _ => Options::DEFAULT.frame_budget,
        })
        .unwrap_or(Options::DEFAULT.frame_budget),
    }
}

#[allow(unsafe_code)]
fn variable<T>(environment: Environment, key: &CStr, parse: impl FnOnce(&CStr) -> T) -> Option<T> {
    let mut variable = Variable {
        key: key.as_ptr(),
        value: null(),
    };
    // SAFETY: GET_VARIABLE writes the value pointer in a writable repr(C) struct.
    if !unsafe { environment(GET_VARIABLE, (&raw mut variable).cast()) } || variable.value.is_null()
    {
        return None;
    }
    // SAFETY: The frontend supplies a NUL-terminated value. The parser consumes it
    // immediately and returns a value independent of the borrowed buffer.
    Some(parse(unsafe { CStr::from_ptr(variable.value) }))
}
