// SPDX-License-Identifier: GPL-3.0-only
//! String-producing numeric backends for the CLDC 1.1 Integer/Long APIs.
//! These helpers do not bind guest wrappers or implement parsing/floating point.
//! Source: Oracle-hosted CLDC 1.1 Integer.toString/toHexString/toOctalString/
//! toBinaryString and Long.toString member contracts.

use super::string::{JavaString, StringError};

pub fn integer_to_string(value: i32, radix: i32) -> Result<JavaString, StringError> {
    long_to_string(i64::from(value), radix)
}

/// Uses decimal when radix is outside 2..=36, as required by the CLDC API.
pub fn long_to_string(value: i64, radix: i32) -> Result<JavaString, StringError> {
    let radix = if (2..=36).contains(&radix) {
        radix as u32
    } else {
        10
    };
    format_magnitude(value.unsigned_abs(), radix, value < 0)
}

pub fn integer_to_hex_string(value: i32) -> Result<JavaString, StringError> {
    format_magnitude(u64::from(value as u32), 16, false)
}

pub fn integer_to_octal_string(value: i32) -> Result<JavaString, StringError> {
    format_magnitude(u64::from(value as u32), 8, false)
}

pub fn integer_to_binary_string(value: i32) -> Result<JavaString, StringError> {
    format_magnitude(u64::from(value as u32), 2, false)
}

fn format_magnitude(
    mut magnitude: u64,
    radix: u32,
    negative: bool,
) -> Result<JavaString, StringError> {
    // 64 binary digits and one sign cover every admitted signed/unsigned value.
    let mut units = [0u16; 65];
    let mut begin = units.len();
    loop {
        let digit = (magnitude % u64::from(radix)) as u16;
        begin -= 1;
        units[begin] = if digit < 10 {
            u16::from(b'0') + digit
        } else {
            u16::from(b'a') + digit - 10
        };
        magnitude /= u64::from(radix);
        if magnitude == 0 {
            break;
        }
    }
    if negative {
        begin -= 1;
        units[begin] = u16::from(b'-');
    }
    JavaString::from_units(&units[begin..])
}
