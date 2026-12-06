// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 decimal text conversion for floating-point values.
//!
//! The input grammar follows CLDC 1.1 `Double.valueOf`: boundary whitespace is
//! interpreted using CLDC `String.trim`'s <= U+0020 rule, then the input must
//! match `Sign? FloatingPointLiteral` from JLS Second Edition §3.10.2. The
//! Double page does not name `String.trim`, so this is the explicit whitespace
//! interpretation used here. Grammar validation prevents host-only syntax from
//! leaking into guest behavior.
//!
//! Formatting follows CLDC 1.1 `Double.toString` notation and delegates
//! shortest-digit selection to Rust's host float formatter. The public Rust
//! fmt contract does not promise the same shortest-candidate selection as a
//! particular JDK; multiple shortest decimals can satisfy the CLDC contract.

use std::fmt::{self, Write as _};

use crate::execution::ExecutionError;

/// Parse a CLDC 1.1 `Double.valueOf` decimal string to IEEE-754 bits.
///
/// `Ok(None)` means the input does not have the specified decimal literal
/// form. Allocation failure while adapting UTF-16 to Rust's decimal parser is
/// returned separately.
pub(in crate::execution) fn parse(units: &[u16]) -> Result<Option<u64>, ExecutionError> {
    Ok(parse_decimal::<f64>(units, false)?.map(f64::to_bits))
}

pub(in crate::execution) fn parse_float(units: &[u16]) -> Result<Option<u32>, ExecutionError> {
    // MIDlets also pass signed whole-number tokens to Float.parseFloat.
    Ok(parse_decimal::<f32>(units, true)?.map(f32::to_bits))
}

fn parse_decimal<T: std::str::FromStr>(
    units: &[u16],
    allow_integer: bool,
) -> Result<Option<T>, ExecutionError> {
    let mut start = 0;
    let mut end = units.len();
    while start < end && units[start] <= 0x20 {
        start += 1;
    }
    while start < end && units[end - 1] <= 0x20 {
        end -= 1;
    }

    let Some(parse_end) = decimal_literal_end(&units[start..end], allow_integer) else {
        return Ok(None);
    };

    let source = &units[start..start + parse_end];
    let mut decimal = String::new();
    decimal
        .try_reserve_exact(source.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    for &unit in source {
        // `decimal_literal_end` has already checked every code unit against
        // the ASCII grammar below.
        decimal.push(char::from(unit as u8));
    }

    Ok(decimal.parse::<T>().ok())
}

/// Return the length of the numeric spelling, excluding a legal type suffix.
/// The documented `FloatingPointLiteral` requires a dot, exponent, or type
/// suffix. `Float.parseFloat` also accepts whole numbers for MIDlet compatibility.
fn decimal_literal_end(units: &[u16], allow_integer: bool) -> Option<usize> {
    let mut index = 0;
    if matches!(units.get(index), Some(0x2b | 0x2d)) {
        index += 1;
    }

    let mut digits = 0usize;
    while units
        .get(index)
        .is_some_and(|unit| matches!(*unit, 0x30..=0x39))
    {
        digits += 1;
        index += 1;
    }

    let has_point = units.get(index) == Some(&u16::from(b'.'));
    if has_point {
        index += 1;
        while units
            .get(index)
            .is_some_and(|unit| matches!(*unit, 0x30..=0x39))
        {
            digits += 1;
            index += 1;
        }
    }
    if digits == 0 {
        return None;
    }

    let mut has_exponent = false;
    if matches!(units.get(index), Some(0x65 | 0x45)) {
        has_exponent = true;
        index += 1;
        if matches!(units.get(index), Some(0x2b | 0x2d)) {
            index += 1;
        }
        let exponent_start = index;
        while units
            .get(index)
            .is_some_and(|unit| matches!(*unit, 0x30..=0x39))
        {
            index += 1;
        }
        if index == exponent_start {
            return None;
        }
    }

    let parse_end = index;
    let has_suffix = matches!(units.get(index), Some(0x66 | 0x46 | 0x64 | 0x44));
    if has_suffix {
        index += 1;
    }

    if index != units.len() || !(allow_integer || has_point || has_exponent || has_suffix) {
        return None;
    }
    Some(parse_end)
}

/// Render raw IEEE-754 bits using CLDC 1.1 notation and ASCII UTF-16 units.
pub(in crate::execution) fn format(value: u64) -> Result<Vec<u16>, ExecutionError> {
    let value = f64::from_bits(value);
    let negative = value.is_sign_negative();
    if value.is_nan() {
        return ascii_string(b"NaN");
    }
    if value.is_infinite() {
        return if negative {
            ascii_string(b"-Infinity")
        } else {
            ascii_string(b"Infinity")
        };
    }

    let magnitude = value.abs();
    let scientific = magnitude != 0.0 && !(1.0e-3..1.0e7).contains(&magnitude);
    format_finite(magnitude, negative, scientific)
}

/// Render a binary32 value without widening its shortest decimal to binary64.
pub(in crate::execution) fn format_float(bits: u32) -> Result<Vec<u16>, ExecutionError> {
    let value = f32::from_bits(bits);
    if !value.is_finite() {
        return format(f64::from(value).to_bits());
    }
    let magnitude = value.abs();
    let scientific = magnitude != 0.0 && !(1.0e-3..1.0e7).contains(&f64::from(magnitude));
    format_finite(magnitude, value.is_sign_negative(), scientific)
}

fn format_finite<T>(
    magnitude: T,
    negative: bool,
    scientific: bool,
) -> Result<Vec<u16>, ExecutionError>
where
    T: fmt::Display + fmt::UpperExp + std::str::FromStr + PartialEq,
{
    let mut decimal = FixedText::new();
    if scientific {
        write!(&mut decimal, "{magnitude:E}").map_err(|_| ExecutionError::InvalidHeapState)?;
        if !decimal.as_bytes().contains(&b'.') {
            // The required fractional digit can express a nearer decimal,
            // especially for subnormals such as 4.9E-324.
            let mut rounded = FixedText::new();
            write!(&mut rounded, "{magnitude:.1E}")
                .map_err(|_| ExecutionError::InvalidHeapState)?;
            let parsed = std::str::from_utf8(rounded.as_bytes())
                .ok()
                .and_then(|text| text.parse::<T>().ok());
            if parsed == Some(magnitude) {
                decimal = rounded;
            }
        }
    } else {
        write!(&mut decimal, "{magnitude}").map_err(|_| ExecutionError::InvalidHeapState)?;
    }

    let bytes = decimal.as_bytes();
    let (mantissa, exponent) = if scientific {
        let separator = bytes
            .iter()
            .position(|byte| *byte == b'E')
            .ok_or(ExecutionError::InvalidHeapState)?;
        let exponent = &bytes[separator + 1..];
        (
            &bytes[..separator],
            Some(exponent.strip_prefix(b"+").unwrap_or(exponent)),
        )
    } else {
        (bytes, None)
    };
    let fraction: &[u8] = if mantissa.contains(&b'.') { b"" } else { b".0" };

    let mut output = Vec::new();
    output
        .try_reserve_exact(
            mantissa.len()
                + fraction.len()
                + exponent.map_or(0, |digits| 1 + digits.len())
                + usize::from(negative),
        )
        .map_err(|_| ExecutionError::AllocationFailed)?;
    if negative {
        output.push(u16::from(b'-'));
    }
    append_ascii(&mut output, mantissa);
    append_ascii(&mut output, fraction);
    if let Some(exponent) = exponent {
        output.push(u16::from(b'E'));
        append_ascii(&mut output, exponent);
    }
    Ok(output)
}

fn ascii_string(bytes: &[u8]) -> Result<Vec<u16>, ExecutionError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(bytes.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    append_ascii(&mut output, bytes);
    Ok(output)
}

fn append_ascii(output: &mut Vec<u16>, bytes: &[u8]) {
    output.extend(bytes.iter().copied().map(u16::from));
}

struct FixedText {
    bytes: [u8; 64],
    length: usize,
}

impl FixedText {
    fn new() -> Self {
        Self {
            bytes: [0; 64],
            length: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl fmt::Write for FixedText {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let end = self.length.checked_add(value.len()).ok_or(fmt::Error)?;
        let destination = self.bytes.get_mut(self.length..end).ok_or(fmt::Error)?;
        destination.copy_from_slice(value.as_bytes());
        self.length = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{format, format_float, parse, parse_float};

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn text(units: &[u16]) -> String {
        String::from_utf16(units).expect("formatter emits ASCII UTF-16")
    }

    #[test]
    fn parse_accepts_only_cldc_decimal_literal_forms() {
        for valid in [".5", "5.", "5e2", "5F", "+1.25d", "-1.25E-2f"] {
            assert!(parse(&units(valid)).unwrap().is_some(), "{valid}");
        }
        for invalid in ["", "5", "+5", "NaN", "Infinity", "0x1.0p0", "1_0.0"] {
            assert_eq!(parse(&units(invalid)).unwrap(), None, "{invalid}");
        }
    }

    #[test]
    fn float_accepts_whole_numbers_and_rounds_directly_to_binary32() {
        for (text, number) in [("576", 576.0_f32), (" -10\t", -10.0), ("-0", -0.0)] {
            assert_eq!(parse_float(&units(text)).unwrap(), Some(number.to_bits()));
        }
        assert_eq!(
            parse_float(&units("1.0000000596046448")).unwrap(),
            Some(0x3f80_0001)
        );
        for invalid in ["+", "1,25", "576garbage", "1e", "1_0"] {
            assert_eq!(parse_float(&units(invalid)).unwrap(), None, "{invalid}");
        }
    }

    #[test]
    fn parse_uses_trim_boundaries_and_nearest_even_conversion() {
        assert_eq!(
            parse(&units("\u{0}\t 1.5f\u{1f}")).unwrap(),
            Some(1.5f64.to_bits())
        );
        assert_eq!(
            parse(&units("9007199254740993.0")).unwrap(),
            Some(9007199254740992.0f64.to_bits())
        );
        assert_eq!(
            parse(&units("1.0000000596046448f")).unwrap(),
            parse(&units("1.0000000596046448")).unwrap()
        );
        assert_eq!(
            parse(&units("-1e-9999")).unwrap(),
            Some((-0.0f64).to_bits())
        );
        assert_eq!(parse(&units("1.0\u{00a0}")).unwrap(), None);
    }

    #[test]
    fn format_uses_cldc_special_values_and_notation_thresholds() {
        for (bits, expected) in [
            (0.0f64.to_bits(), "0.0"),
            ((-0.0f64).to_bits(), "-0.0"),
            (f64::INFINITY.to_bits(), "Infinity"),
            (f64::NEG_INFINITY.to_bits(), "-Infinity"),
            (f64::NAN.to_bits(), "NaN"),
            (0.001f64.to_bits(), "0.001"),
            (0.0001f64.to_bits(), "1.0E-4"),
            (10_000_000.0f64.to_bits(), "1.0E7"),
            (10_000_001.0f64.to_bits(), "1.0000001E7"),
            (1.0e20f64.to_bits(), "1.0E20"),
            (f64::from_bits(1).to_bits(), "4.9E-324"),
            (f64::MAX.to_bits(), "1.7976931348623157E308"),
        ] {
            assert_eq!(text(&format(bits).unwrap()), expected);
        }
    }

    #[test]
    fn finite_formatted_values_round_trip() {
        for bits in [
            0x0000_0000_0000_0001,
            0x0010_0000_0000_0000,
            0x3fb9_9999_9999_999a,
            0x3ff0_0000_0000_0000,
            0x4340_0000_0000_0000,
            0x7fef_ffff_ffff_ffff,
            0x8000_0000_0000_0001,
        ] {
            let value = f64::from_bits(bits);
            let printed = format(bits).unwrap();
            assert_eq!(parse(&printed).unwrap(), Some(value.to_bits()));
        }
    }

    #[test]
    fn float_formatting_uses_binary32_shortest_values_and_cldc_notation() {
        for (bits, expected) in [
            (0x0000_0000, "0.0"),
            (0x8000_0000, "-0.0"),
            (0x3a83_126f, "0.001"),
            (0x3a83_126e, "9.999999E-4"),
            (0x38d1_b717, "1.0E-4"),
            (9_999_999.0f32.to_bits(), "9999999.0"),
            (10_000_000.0f32.to_bits(), "1.0E7"),
            (0x4b18_9681, "1.0000001E7"),
            (0x3f80_0001, "1.0000001"),
            (0x3f7f_ffff, "0.99999994"),
            (0x0000_0001, "1.4E-45"),
            (f32::MIN_POSITIVE.to_bits(), "1.1754944E-38"),
            (f32::MAX.to_bits(), "3.4028235E38"),
            (0x7f80_0000, "Infinity"),
            (0xff80_0000, "-Infinity"),
            (0x7fc0_0000, "NaN"),
            (0xff80_0001, "NaN"),
        ] {
            let actual = text(&format_float(bits).unwrap());
            assert_eq!(actual, expected, "bits {bits:08x}");
            if bits & 0x7f80_0000 != 0x7f80_0000 {
                assert_eq!(actual.parse::<f32>().unwrap().to_bits(), bits);
            }
        }
    }
}
