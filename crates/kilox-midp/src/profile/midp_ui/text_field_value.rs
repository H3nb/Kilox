// SPDX-License-Identifier: GPL-3.0-only
//! Pure host policy for TextField capacity, constraints, and programmatic text.
//!
//! The API basis is the MIDP 2.0 / JSR 118
//! [TextField contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/TextField.html).
//! `NUMERIC` and `DECIMAL` have portable content rules, while the Javadoc gives
//! no common syntax for `EMAILADDR` or `URL` and says phone characters vary by
//! device and network. This host therefore does not invent RFC or phone-number
//! validation for those modes. `NUMERIC` uses ASCII decimal digits, matching
//! CLDC's default Latin-1 character-property table and its `Integer.parseInt`
//! range; a device-specific extended character table is outside this policy.
//!
//! The capacity ceiling is project policy, below the VM String unit cap.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(super) const ANY: i32 = 0;
pub(super) const PASSWORD: i32 = 0x0001_0000;
pub(super) const UNEDITABLE: i32 = 0x0002_0000;
pub(super) const MAX_CAPACITY: usize = 4096;

pub(super) static PASSWORD_MASK: [u16; MAX_CAPACITY] = [b'*' as u16; MAX_CAPACITY];

const EMAILADDR: i32 = 1;
const NUMERIC: i32 = 2;
const PHONENUMBER: i32 = 3;
const URL: i32 = 4;
const DECIMAL: i32 = 5;
const CONSTRAINT_MASK: i32 = 0x0000_ffff;

const SENSITIVE: i32 = 0x0004_0000;
const NON_PREDICTIVE: i32 = 0x0008_0000;
const INITIAL_CAPS_WORD: i32 = 0x0010_0000;
const INITIAL_CAPS_SENTENCE: i32 = 0x0020_0000;
const MODIFIER_MASK: i32 =
    PASSWORD | UNEDITABLE | SENSITIVE | NON_PREDICTIVE | INITIAL_CAPS_WORD | INITIAL_CAPS_SENTENCE;

/// Returns a positive requested capacity capped by the VM's TextField policy.
#[cfg(test)]
pub(super) fn capacity(requested: i32) -> Option<usize> {
    usize::try_from(requested)
        .ok()
        .filter(|requested| *requested != 0)
        .map(|requested| requested.min(MAX_CAPACITY))
}

/// Checks the six MIDP restrictive modes and six defined modifier bits.
pub(super) fn valid_constraints(constraints: i32) -> bool {
    if constraints < 0 || constraints & !(CONSTRAINT_MASK | MODIFIER_MASK) != 0 {
        return false;
    }

    matches!(
        constraints & CONSTRAINT_MASK,
        ANY | EMAILADDR | NUMERIC | PHONENUMBER | URL | DECIMAL
    )
}

/// Checks programmatic contents under the portable part of MIDP constraints.
///
/// `ANY`, `EMAILADDR`, `PHONENUMBER`, and `URL` accept arbitrary UTF-16 units:
/// the latter three have no portable validation grammar in the public API.
/// `NUMERIC` accepts the empty string or an optional minus followed by ASCII
/// digits whose value fits a signed 32-bit integer. `DECIMAL` follows the
/// TextField grammar: empty, or an optional minus followed by digits with an
/// optional period and zero or more fractional digits; digits before the
/// period may be omitted only when at least one digit follows it.
pub(super) fn valid_text(constraints: i32, units: &[u16]) -> bool {
    if !valid_constraints(constraints) {
        return false;
    }

    match constraints & CONSTRAINT_MASK {
        ANY | EMAILADDR | PHONENUMBER | URL => true,
        NUMERIC => valid_numeric(units),
        DECIMAL => valid_decimal(units),
        _ => false,
    }
}

fn valid_numeric(units: &[u16]) -> bool {
    if units.is_empty() {
        return true;
    }

    let negative = units[0] == b'-' as u16;
    let digits = if negative { &units[1..] } else { units };
    if digits.is_empty() {
        return false;
    }

    let limit = if negative {
        i64::from(i32::MAX) + 1
    } else {
        i64::from(i32::MAX)
    };
    let mut value = 0i64;
    for unit in digits {
        let Some(digit) = ascii_digit(*unit) else {
            return false;
        };
        value = value * 10 + i64::from(digit);
        if value > limit {
            return false;
        }
    }
    true
}

fn valid_decimal(units: &[u16]) -> bool {
    if units.is_empty() {
        return true;
    }

    let digits = if units[0] == b'-' as u16 {
        &units[1..]
    } else {
        units
    };
    if digits.is_empty() {
        return false;
    }

    let mut index = 0usize;
    while index < digits.len() && ascii_digit(digits[index]).is_some() {
        index += 1;
    }
    let whole_digits = index;
    if index < digits.len() && digits[index] == b'.' as u16 {
        index += 1;
        let fraction_start = index;
        while index < digits.len() && ascii_digit(digits[index]).is_some() {
            index += 1;
        }
        return index == digits.len() && (whole_digits != 0 || index != fraction_start);
    }

    index == digits.len() && whole_digits != 0
}

fn ascii_digit(unit: u16) -> Option<u8> {
    let digit = unit.checked_sub(b'0' as u16)?;
    (digit <= 9).then_some(digit as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_is_positive_and_bounded() {
        assert_eq!(capacity(-1), None);
        assert_eq!(capacity(0), None);
        assert_eq!(capacity(1), Some(1));
        assert_eq!(capacity(i32::MAX), Some(MAX_CAPACITY));
    }

    #[test]
    fn accepts_only_defined_constraint_bits() {
        assert!(valid_constraints(ANY));
        assert!(valid_constraints(NUMERIC | PASSWORD | UNEDITABLE));
        assert!(valid_constraints(EMAILADDR | MODIFIER_MASK));
        assert!(!valid_constraints(6));
        assert!(!valid_constraints(ANY | 0x0040_0000));
        assert!(!valid_constraints(-1));
    }

    #[test]
    fn numeric_values_match_signed_integer_range() {
        let numeric = NUMERIC;
        assert!(valid_text(numeric, &[]));
        assert!(valid_text(numeric, &u16s("-2147483648")));
        assert!(valid_text(numeric, &u16s("2147483647")));
        assert!(valid_text(numeric, &u16s("0007")));
        assert!(!valid_text(numeric, &u16s("-")));
        assert!(!valid_text(numeric, &u16s("+1")));
        assert!(!valid_text(numeric, &u16s("2147483648")));
        assert!(!valid_text(numeric, &u16s("-2147483649")));
    }

    #[test]
    fn decimal_grammar_handles_optional_sign_and_fraction() {
        let decimal = DECIMAL;
        for text in ["", "-0", "123", "-123.45", ".5", "-.5", "1."] {
            assert!(valid_text(decimal, &u16s(text)), "{text:?}");
        }
        for text in ["-", ".", "-.", "+1", "1.2.3", "1e2"] {
            assert!(!valid_text(decimal, &u16s(text)), "{text:?}");
        }
    }

    #[test]
    fn opaque_modes_preserve_programmatic_utf16_values() {
        let value = [0xd800, b'\n' as u16, 0x0000];
        for constraints in [ANY, EMAILADDR, PHONENUMBER, URL] {
            assert!(valid_text(constraints, &value));
        }
        assert!(valid_text(NUMERIC | PASSWORD, &u16s("42")));
        assert!(!valid_text(NUMERIC | PASSWORD, &u16s("four")));
    }

    fn u16s(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
}
