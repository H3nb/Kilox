// SPDX-License-Identifier: GPL-3.0-only
//! Immutable UTF-16 storage and value operations for the CLDC 1.1
//! `java.lang.String` API. Authority: Oracle-hosted CLDC 1.1 String member
//! contracts, and JVMS Second Edition §4.4.7 for modified UTF-8.
//! See `docs/archive/cldc-library-coverage.md` for source and rights limitations.
//!
//! Guest null/type checks, exception construction, identities, interning and
//! heap integration belong to the VM caller. No Rust Unicode case
//! conversion or scalar-value normalization is applied to guest characters.

use std::ops::Range;

/// Per-string host resource policy, not a Java limit. Aggregate heap accounting
/// must also be checked by the caller before installing a new payload.
pub const MAX_STRING_UNITS: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringError {
    IndexOutOfBounds,
    LimitExceeded,
    AllocationFailed,
    InvalidModifiedUtf8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaString {
    units: Vec<u16>,
}

/// `Unchanged` instructs the guest binding to return its receiver identity.
/// `New` supplies a payload for a distinct guest String identity.
#[derive(Debug, PartialEq, Eq)]
pub enum StringChange {
    Unchanged,
    New(JavaString),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaseConversion {
    Lowercase,
    Uppercase,
}

impl CaseConversion {
    pub(crate) fn map(self, unit: u16) -> u16 {
        match self {
            Self::Lowercase => latin1_lowercase(unit),
            Self::Uppercase => latin1_uppercase(unit),
        }
    }
}

impl JavaString {
    pub(crate) fn from_owned_units(units: Vec<u16>) -> Result<Self, StringError> {
        if units.len() > MAX_STRING_UNITS {
            return Err(StringError::LimitExceeded);
        }
        Ok(Self { units })
    }

    pub fn empty() -> Self {
        Self { units: Vec::new() }
    }

    /// Copies UTF-16 code units, including unpaired surrogates.
    pub fn from_units(units: &[u16]) -> Result<Self, StringError> {
        let mut owned = unit_buffer(units.len())?;
        owned.extend_from_slice(units);
        Ok(Self { units: owned })
    }

    pub(crate) fn from_latin1(bytes: &[i8]) -> Result<Self, StringError> {
        let mut units = unit_buffer(bytes.len())?;
        units.extend(bytes.iter().map(|&byte| u16::from(byte as u8)));
        Ok(Self { units })
    }

    pub(crate) fn latin1_bytes(&self) -> impl Iterator<Item = i8> + '_ {
        encode_latin1(&self.units)
    }

    /// Backend for char-array construction/valueOf. Null checks belong to the
    /// caller; invalid ranges are rejected before allocation.
    pub fn from_units_range(units: &[u16], offset: i32, count: i32) -> Result<Self, StringError> {
        let offset = usize::try_from(offset).map_err(|_| StringError::IndexOutOfBounds)?;
        let count = usize::try_from(count).map_err(|_| StringError::IndexOutOfBounds)?;
        if offset > units.len() || count > units.len() - offset {
            return Err(StringError::IndexOutOfBounds);
        }
        Self::from_units(&units[offset..offset + count])
    }

    /// Decodes class-file modified UTF-8 without replacing lone surrogates.
    /// Rejects raw NUL, overlong forms other than C0 80, four-byte UTF-8,
    /// truncated units and bad continuation bytes. No partially decoded result
    /// escapes on failure.
    pub fn from_modified_utf8(bytes: &[u8]) -> Result<Self, StringError> {
        if bytes.len() > MAX_STRING_UNITS * 3 {
            return Err(StringError::LimitExceeded);
        }
        let mut units = unit_buffer(bytes.len().min(MAX_STRING_UNITS))?;
        let mut pos = 0;
        while pos < bytes.len() {
            let first = bytes[pos];
            let (width, mut unit) = match first {
                0x01..=0x7f => (1, u16::from(first)),
                0xc0..=0xdf => (2, u16::from(first & 0x1f)),
                0xe0..=0xef => (3, u16::from(first & 0x0f)),
                _ => return Err(StringError::InvalidModifiedUtf8),
            };
            let tail = bytes
                .get(pos + 1..pos + width)
                .ok_or(StringError::InvalidModifiedUtf8)?;
            for &byte in tail {
                if byte & 0xc0 != 0x80 {
                    return Err(StringError::InvalidModifiedUtf8);
                }
                unit = (unit << 6) | u16::from(byte & 0x3f);
            }
            if (width == 2 && unit != 0 && unit < 0x80) || (width == 3 && unit < 0x800) {
                return Err(StringError::InvalidModifiedUtf8);
            }
            if units.len() == MAX_STRING_UNITS {
                return Err(StringError::LimitExceeded);
            }
            units.push(unit);
            pos += width;
        }
        Ok(Self { units })
    }

    pub fn as_units(&self) -> &[u16] {
        &self.units
    }

    pub fn length(&self) -> i32 {
        self.units.len() as i32
    }

    pub fn char_at(&self, index: i32) -> Result<u16, StringError> {
        let index = usize::try_from(index).map_err(|_| StringError::IndexOutOfBounds)?;
        self.units
            .get(index)
            .copied()
            .ok_or(StringError::IndexOutOfBounds)
    }

    pub fn hash_code(&self) -> i32 {
        self.units.iter().fold(0i32, |hash, &unit| {
            hash.wrapping_mul(31).wrapping_add(i32::from(unit))
        })
    }

    /// Uses the default CLDC 1.1 ISO Latin-1 character repertoire.
    pub fn equals_ignore_case(&self, other: &Self) -> bool {
        self.units.len() == other.units.len()
            && self
                .units
                .iter()
                .zip(&other.units)
                .all(|(&left, &right)| latin1_lowercase(left) == latin1_lowercase(right))
    }

    pub(crate) fn region_matches(
        &self,
        ignore_case: bool,
        offset: i32,
        other: &Self,
        other_offset: i32,
        length: i32,
    ) -> bool {
        if offset < 0
            || other_offset < 0
            || i64::from(offset) + i64::from(length) > i64::from(self.length())
            || i64::from(other_offset) + i64::from(length) > i64::from(other.length())
        {
            return false;
        }
        if length <= 0 {
            return true;
        }
        let length = length as usize;
        let offset = offset as usize;
        let other_offset = other_offset as usize;
        self.units[offset..offset + length]
            .iter()
            .zip(&other.units[other_offset..other_offset + length])
            .all(|(&left, &right)| {
                left == right
                    || (ignore_case
                        && (latin1_uppercase(left) == latin1_uppercase(right)
                            || latin1_lowercase(left) == latin1_lowercase(right)))
            })
    }

    /// Applies the default CLDC 1.1 Latin-1 case map per UTF-16 unit.
    pub(crate) fn convert_case(&self, conversion: CaseConversion) -> Result<Self, StringError> {
        let mut units = unit_buffer(self.units.len())?;
        units.extend(self.units.iter().copied().map(|unit| conversion.map(unit)));
        Ok(Self { units })
    }

    /// Returns the exact first-unit or length difference required by compareTo.
    pub fn compare_to(&self, other: &Self) -> i32 {
        for (&left, &right) in self.units.iter().zip(&other.units) {
            if left != right {
                return i32::from(left) - i32::from(right);
            }
        }
        self.length() - other.length()
    }

    /// Bounds are validated before any destination mutation.
    pub fn get_chars(
        &self,
        begin: i32,
        end: i32,
        destination: &mut [u16],
        destination_begin: i32,
    ) -> Result<(), StringError> {
        let range = self.range(begin, end)?;
        let start =
            usize::try_from(destination_begin).map_err(|_| StringError::IndexOutOfBounds)?;
        if start > destination.len() || range.len() > destination.len() - start {
            return Err(StringError::IndexOutOfBounds);
        }
        destination[start..start + range.len()].copy_from_slice(&self.units[range]);
        Ok(())
    }

    pub fn substring(&self, begin: i32, end: i32) -> Result<Self, StringError> {
        Self::from_units(&self.units[self.range(begin, end)?])
    }

    pub fn starts_with(&self, prefix: &Self, offset: i32) -> bool {
        let Ok(offset) = usize::try_from(offset) else {
            return false;
        };
        self.units
            .get(offset..)
            .is_some_and(|tail| tail.starts_with(&prefix.units))
    }

    pub fn ends_with(&self, suffix: &Self) -> bool {
        self.units.ends_with(&suffix.units)
    }

    /// CLDC 1.1 searches a char value, not a supplementary Unicode code point.
    pub fn index_of_char(&self, character: i32, from: i32) -> i32 {
        let Ok(character) = u16::try_from(character) else {
            return -1;
        };
        let start = (from.max(0) as usize).min(self.units.len());
        self.units[start..]
            .iter()
            .position(|&unit| unit == character)
            .map_or(-1, |index| (index + start) as i32)
    }

    pub fn last_index_of_char(&self, character: i32, from: i32) -> i32 {
        let Ok(character) = u16::try_from(character) else {
            return -1;
        };
        let Ok(from) = usize::try_from(from) else {
            return -1;
        };
        let end = (from + 1).min(self.units.len());
        self.units[..end]
            .iter()
            .rposition(|&unit| unit == character)
            .map_or(-1, |index| index as i32)
    }

    /// Search uses a prefix table to avoid quadratic work for repetitive hostile
    /// strings. Workspace allocation failure is an explicit host-policy error.
    /// This backend helper clamps `from` to [0, length], including an empty
    /// needle. The guest binding applies the CLDC start predicate separately.
    pub fn index_of(&self, needle: &Self, from: i32) -> Result<i32, StringError> {
        let start = (from.max(0) as usize).min(self.units.len());
        if needle.units.is_empty() {
            return Ok(start as i32);
        }
        if needle.units.len() > self.units.len() - start {
            return Ok(-1);
        }
        let mut prefix = Vec::new();
        prefix
            .try_reserve_exact(needle.units.len())
            .map_err(|_| StringError::AllocationFailed)?;
        prefix.resize(needle.units.len(), 0usize);
        let mut matched = 0;
        for index in 1..needle.units.len() {
            while matched > 0 && needle.units[index] != needle.units[matched] {
                matched = prefix[matched - 1];
            }
            if needle.units[index] == needle.units[matched] {
                matched += 1;
            }
            prefix[index] = matched;
        }
        matched = 0;
        for (index, &unit) in self.units.iter().enumerate().skip(start) {
            while matched > 0 && unit != needle.units[matched] {
                matched = prefix[matched - 1];
            }
            if unit == needle.units[matched] {
                matched += 1;
            }
            if matched == needle.units.len() {
                return Ok((index + 1 - matched) as i32);
            }
        }
        Ok(-1)
    }

    pub fn concat(&self, other: &Self) -> Result<StringChange, StringError> {
        if other.units.is_empty() {
            return Ok(StringChange::Unchanged);
        }
        let mut units = unit_buffer(self.units.len() + other.units.len())?;
        units.extend_from_slice(&self.units);
        units.extend_from_slice(&other.units);
        Ok(StringChange::New(Self { units }))
    }

    pub fn replace(&self, old: u16, new: u16) -> Result<StringChange, StringError> {
        if !self.units.contains(&old) {
            return Ok(StringChange::Unchanged);
        }
        let mut units = unit_buffer(self.units.len())?;
        units.extend(
            self.units
                .iter()
                .map(|&unit| if unit == old { new } else { unit }),
        );
        Ok(StringChange::New(Self { units }))
    }

    /// Java trim removes only units <= U+0020; Unicode whitespace is broader.
    pub fn trim(&self) -> Result<StringChange, StringError> {
        let begin = self.units.iter().position(|&unit| unit > 0x20);
        let Some(begin) = begin else {
            return if self.units.is_empty() {
                Ok(StringChange::Unchanged)
            } else {
                Ok(StringChange::New(Self::empty()))
            };
        };
        let end = self
            .units
            .iter()
            .rposition(|&unit| unit > 0x20)
            .map_or(begin + 1, |index| index + 1);
        if begin == 0 && end == self.units.len() {
            return Ok(StringChange::Unchanged);
        }
        Ok(StringChange::New(Self::from_units(
            &self.units[begin..end],
        )?))
    }

    fn range(&self, begin: i32, end: i32) -> Result<Range<usize>, StringError> {
        if begin < 0 || end < begin || end > self.length() {
            return Err(StringError::IndexOutOfBounds);
        }
        Ok(begin as usize..end as usize)
    }
}

pub(crate) fn encode_latin1(units: &[u16]) -> impl Iterator<Item = i8> + Clone + '_ {
    char::decode_utf16(units.iter().copied()).map(|character| {
        character
            .ok()
            .and_then(|character| u8::try_from(u32::from(character)).ok())
            .unwrap_or(b'?') as i8
    })
}

fn latin1_lowercase(unit: u16) -> u16 {
    // Within Latin-1 the paired letters have the same offset in both
    // directions, so lowercasing represents the CLDC case equivalence.
    match unit {
        0x0041..=0x005a | 0x00c0..=0x00d6 | 0x00d8..=0x00de => unit + 0x20,
        _ => unit,
    }
}

fn latin1_uppercase(unit: u16) -> u16 {
    match unit {
        0x0061..=0x007a | 0x00e0..=0x00f6 | 0x00f8..=0x00fe => unit - 0x20,
        _ => unit,
    }
}

fn unit_buffer(length: usize) -> Result<Vec<u16>, StringError> {
    if length > MAX_STRING_UNITS {
        return Err(StringError::LimitExceeded);
    }
    let mut units = Vec::new();
    units
        .try_reserve_exact(length)
        .map_err(|_| StringError::AllocationFailed)?;
    Ok(units)
}
