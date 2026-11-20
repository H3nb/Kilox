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

/// Parses signed CLDC text with the default Latin-1 character repertoire.
pub(crate) fn parse_long(units: &[u16], radix: i32) -> Option<i64> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    let (negative, units) = match units {
        [0x2d, tail @ ..] => (true, tail),
        _ => (false, units),
    };
    if units.is_empty() {
        return None;
    }
    let radix = i64::from(radix);
    // Keep the accumulator negative so the minimum long is representable.
    let value = units.iter().try_fold(0i64, |value, &unit| {
        let digit = char::from_u32(u32::from(unit))?.to_digit(radix as u32)?;
        value.checked_mul(radix)?.checked_sub(i64::from(digit))
    })?;
    if negative {
        Some(value)
    } else {
        value.checked_neg()
    }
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

fn format_magnitude(magnitude: u64, radix: u32, negative: bool) -> Result<JavaString, StringError> {
    let mut units = [0u16; 65];
    JavaString::from_units(magnitude_units(&mut units, magnitude, radix, negative))
}

pub(crate) fn decimal_units(units: &mut [u16; 65], value: i64) -> &[u16] {
    magnitude_units(units, value.unsigned_abs(), 10, value < 0)
}

fn magnitude_units(
    units: &mut [u16; 65],
    mut magnitude: u64,
    radix: u32,
    negative: bool,
) -> &[u16] {
    // 64 binary digits and one sign cover every admitted signed/unsigned value.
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
    &units[begin..]
}
