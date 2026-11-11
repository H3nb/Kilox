// SPDX-License-Identifier: GPL-3.0-only
//! Experimental bounded UTF-8 JAD metadata reader.

use std::collections::{btree_map::Entry, BTreeMap};

const MAX_BYTES: usize = 256 * 1024;
const MAX_ATTRIBUTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorError {
    TooLarge,
    TooManyAttributes,
    InvalidEncoding,
    InvalidAttribute,
    DuplicateAttribute,
}

impl std::fmt::Display for DescriptorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "application descriptor exceeds the byte limit",
            Self::TooManyAttributes => "application descriptor exceeds the attribute limit",
            Self::InvalidEncoding => "application descriptor is not UTF-8",
            Self::InvalidAttribute => "invalid application descriptor attribute",
            Self::DuplicateAttribute => "duplicate application descriptor attribute",
        })
    }
}

impl std::error::Error for DescriptorError {}

/// Case-sensitive metadata borrowed from a UTF-8 application descriptor.
///
/// Parsing checks line syntax and duplicates. Required suite attributes,
/// attribute values, transport encodings, and JAR reconciliation need separate
/// validation before installation.
#[derive(Debug, PartialEq, Eq)]
pub struct ApplicationDescriptor<'a> {
    attributes: BTreeMap<&'a str, &'a str>,
}

impl<'a> ApplicationDescriptor<'a> {
    /// Reads up to 256 KiB and 4,096 attributes. Each nonempty line must end in
    /// LF or CRLF. Blank lines are ignored. Space and tab around values are
    /// removed, and names retain their exact case.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, DescriptorError> {
        if bytes.len() > MAX_BYTES {
            return Err(DescriptorError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| DescriptorError::InvalidEncoding)?;
        if !text.is_empty() && !text.ends_with('\n') {
            return Err(DescriptorError::InvalidAttribute);
        }
        let mut attributes = BTreeMap::new();
        for line in text.split_terminator('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once(':')
                .ok_or(DescriptorError::InvalidAttribute)?;
            if name.is_empty()
                || name
                    .chars()
                    .any(|ch| ch <= '\u{20}' || ch == '\u{7f}' || "()<>@,;:'\"/[]?={}".contains(ch))
                || value
                    .chars()
                    .any(|ch| ch < '\u{20}' && ch != '\t' || ch == '\u{7f}')
            {
                return Err(DescriptorError::InvalidAttribute);
            }
            if attributes.len() == MAX_ATTRIBUTES {
                return Err(DescriptorError::TooManyAttributes);
            }
            match attributes.entry(name) {
                Entry::Vacant(entry) => {
                    entry.insert(value.trim_matches([' ', '\t']));
                }
                Entry::Occupied(_) => return Err(DescriptorError::DuplicateAttribute),
            }
        }
        Ok(Self { attributes })
    }

    pub fn get(&self, name: &str) -> Option<&'a str> {
        self.attributes.get(name).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_preserve_case_and_values_preserve_internal_whitespace() {
        let bytes = "MIDlet-Name:\t Proof \t\r\nmidlet-name:other\n\nJudul-名: dua \t tiga \n";
        let descriptor = ApplicationDescriptor::parse(bytes.as_bytes()).unwrap();
        assert_eq!(descriptor.get("MIDlet-Name"), Some("Proof"));
        assert_eq!(descriptor.get("midlet-name"), Some("other"));
        assert_eq!(descriptor.get("MIDLET-NAME"), None);
        assert_eq!(descriptor.get("Judul-名"), Some("dua \t tiga"));
    }

    #[test]
    fn malformed_lines_and_duplicate_names_fail_explicitly() {
        for bytes in [
            b"Name:value".as_slice(),
            b"Name:value\r",
            b"Name:value\rOther:value\n",
            b" Name:value\n",
            b"Name value:value\n",
            b"Name{value}:value\n",
            b"Name:value\n continued\n",
            b":value\n",
            b"Name:bad\0value\n",
            b"Name:bad\x7fvalue\n",
        ] {
            assert_eq!(
                ApplicationDescriptor::parse(bytes),
                Err(DescriptorError::InvalidAttribute)
            );
        }
        assert_eq!(
            ApplicationDescriptor::parse(b"Name:first\nName:second\n"),
            Err(DescriptorError::DuplicateAttribute)
        );
        assert_eq!(
            ApplicationDescriptor::parse(b"Name:\xff\n"),
            Err(DescriptorError::InvalidEncoding)
        );
    }

    #[test]
    fn size_and_attribute_bounds_are_enforced() {
        assert_eq!(
            ApplicationDescriptor::parse(&vec![b'\n'; MAX_BYTES + 1]),
            Err(DescriptorError::TooLarge)
        );
        let mut text = String::new();
        for index in 0..MAX_ATTRIBUTES {
            text.push_str(&format!("Key-{index}:\n"));
        }
        assert_eq!(
            ApplicationDescriptor::parse(text.as_bytes())
                .unwrap()
                .get("Key-4095"),
            Some("")
        );
        text.push_str("Extra:\n");
        assert_eq!(
            ApplicationDescriptor::parse(text.as_bytes()),
            Err(DescriptorError::TooManyAttributes)
        );
    }
}
