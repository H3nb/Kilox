// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::{c_char, c_uint, CStr};
use std::ptr::null;

use kilox_ffi::DeviceProfile;

use crate::abi::{Callbacks, Environment};

const GET_VARIABLE: c_uint = 15;
const SET_VARIABLES: c_uint = 16;
const GET_VARIABLE_UPDATE: c_uint = 17;
const DEVICE_PROFILE: &CStr = c"kilox_device_profile";
const RESOLUTION: &CStr = c"kilox_resolution";
const LOCALE: &CStr = c"kilox_locale";
const FRAME_BUDGET: &CStr = c"kilox_frame_budget";

#[repr(C)]
pub(crate) struct Variable {
    pub(crate) key: *const c_char,
    pub(crate) value: *const c_char,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) device_profile: DeviceProfile,
    pub(crate) dimensions: (u32, u32),
    pub(crate) locale: &'static str,
    pub(crate) frame_budget: usize,
}

impl Options {
    pub(crate) const DEFAULT: Self = Self {
        device_profile: DeviceProfile::SonyEricssonK800i,
        dimensions: (240, 320),
        locale: "en-US",
        frame_budget: 250_000,
    };

    pub(crate) fn read(callbacks: Callbacks) -> Self {
        let Some(environment) = callbacks.environment else {
            return Self::DEFAULT;
        };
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
            dimensions: variable(environment, RESOLUTION, |value| match value.to_bytes() {
                b"176x220" => (176, 220),
                b"128x160" => (128, 160),
                b"360x640" => (360, 640),
                b"320x240" => (320, 240),
                _ => Self::DEFAULT.dimensions,
            })
            .unwrap_or(Self::DEFAULT.dimensions),
            locale: variable(environment, LOCALE, |value| match value.to_bytes() {
                b"en-GB" => "en-GB",
                b"id-ID" => "id-ID",
                b"ja-JP" => "ja-JP",
                b"ru-RU" => "ru-RU",
                b"zh-CN" => "zh-CN",
                _ => Self::DEFAULT.locale,
            })
            .unwrap_or(Self::DEFAULT.locale),
            frame_budget: frame_budget(environment),
        }
    }
}

#[allow(unsafe_code)]
pub(crate) fn register(environment: Environment) {
    let variables = [
        entry(
            DEVICE_PROFILE,
            c"Device profile; SonyEricssonK800i|Generic|NokiaS40|NokiaTouch|Siemens",
        ),
        entry(
            RESOLUTION,
            c"Resolution (reload content); 240x320|176x220|128x160|360x640|320x240",
        ),
        entry(
            LOCALE,
            c"Locale (reload content); en-US|en-GB|id-ID|ja-JP|ru-RU|zh-CN",
        ),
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
pub(crate) fn updated_frame_budget(callbacks: Callbacks) -> Option<usize> {
    let environment = callbacks.environment?;
    let mut changed = false;
    // SAFETY: GET_VARIABLE_UPDATE writes one C bool to this live out parameter.
    let available = unsafe { environment(GET_VARIABLE_UPDATE, (&raw mut changed).cast()) };
    (available && changed).then(|| frame_budget(environment))
}

fn frame_budget(environment: Environment) -> usize {
    variable(environment, FRAME_BUDGET, |value| match value.to_bytes() {
        b"100000" => 100_000,
        b"500000" => 500_000,
        b"1000000" => 1_000_000,
        _ => Options::DEFAULT.frame_budget,
    })
    .unwrap_or(Options::DEFAULT.frame_budget)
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
