// SPDX-License-Identifier: GPL-3.0-only
//! JVMS §4.2.2 field and method identifier validation.

use super::*;

pub(in crate::execution) fn validate_field_name(
    name: &[u8],
    pc: usize,
) -> Result<(), PrepareError> {
    validate_field_name_in(name, pc, false)
}

pub(in crate::execution) fn validate_field_name_in(
    name: &[u8],
    pc: usize,
    allow_unicode: bool,
) -> Result<(), PrepareError> {
    match method_name_kind_in(name, pc, allow_unicode) {
        Ok(MethodNameKind::Ordinary) => Ok(()),
        Ok(MethodNameKind::Constructor | MethodNameKind::ClassInitializer) => {
            Err(error(pc, PrepareErrorKind::InvalidFieldName))
        }
        Err(failure) => Err(match failure.kind {
            PrepareErrorKind::InvalidMethodName => error(pc, PrepareErrorKind::InvalidFieldName),
            PrepareErrorKind::UnsupportedMethod(_) => error(
                pc,
                PrepareErrorKind::UnsupportedMethod("field name outside executable subset"),
            ),
            kind => error(pc, kind),
        }),
    }
}

// Strict mode compares ASCII identifier bytes directly without normalization.
// MIDlet bundle mode (`allow_unicode = true`) additionally permits valid UTF-8
// Unicode identifiers per JVMS §4.2.2 (excluding structural delimiters and
// ASCII control bytes), which commercial localized J2ME titles use.
pub(in crate::execution) fn method_name_kind(
    name: &[u8],
    pc: usize,
) -> Result<MethodNameKind, PrepareError> {
    method_name_kind_in(name, pc, false)
}

pub(in crate::execution) fn method_name_kind_in(
    name: &[u8],
    pc: usize,
    allow_unicode: bool,
) -> Result<MethodNameKind, PrepareError> {
    if name == b"<init>" {
        return Ok(MethodNameKind::Constructor);
    }
    if name == b"<clinit>" {
        return Ok(MethodNameKind::ClassInitializer);
    }
    if name.is_empty() {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    if !name.is_ascii() {
        if !allow_unicode {
            return Err(error(
                pc,
                PrepareErrorKind::UnsupportedMethod(
                    "non-ASCII method names are outside this subset",
                ),
            ));
        }
        let Ok(text) = std::str::from_utf8(name) else {
            return Err(error(pc, PrepareErrorKind::InvalidMethodName));
        };
        if text.bytes().any(|byte| {
            matches!(byte, b'.' | b';' | b'[' | b'/' | b'<' | b'>') || byte < 0x20 || byte == 0x7f
        }) {
            return Err(error(pc, PrepareErrorKind::InvalidMethodName));
        }
        return Ok(MethodNameKind::Ordinary);
    }

    let mut bytes = name.iter().copied();
    let Some(first) = bytes.next() else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    };
    let is_start = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$';
    let is_ignorable = is_identifier_ignorable_ascii;
    if !is_start(first)
        || bytes.any(|byte| !is_start(byte) && !byte.is_ascii_digit() && !is_ignorable(byte))
    {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    if name[1..].iter().copied().any(is_ignorable) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset",
            ),
        ));
    }
    // JVMS §4.2.2 allows Java source keywords (e.g. `do`, `if`, `for`, `int`)
    // as bytecode field/method identifiers, which commercial J2ME obfuscators
    // use heavily. Only structural delimiters and malformed `<...>` names are
    // rejected above.
    Ok(MethodNameKind::Ordinary)
}

pub(in crate::execution) fn is_identifier_ignorable_ascii(byte: u8) -> bool {
    matches!(byte, 0x01..=0x08 | 0x0e..=0x1b | 0x7f)
}

pub(in crate::execution) fn require_ordinary_method_name(
    name: &[u8],
    pc: usize,
) -> Result<(), PrepareError> {
    match method_name_kind(name, pc)? {
        MethodNameKind::Ordinary => Ok(()),
        MethodNameKind::Constructor | MethodNameKind::ClassInitializer => Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("special method is not an executable helper"),
        )),
    }
}

pub(in crate::execution) fn method_reference_name_kind(
    name: &[u8],
    pc: usize,
) -> Result<MethodNameKind, PrepareError> {
    method_reference_name_kind_in(name, pc, false)
}

pub(in crate::execution) fn method_reference_name_kind_in(
    name: &[u8],
    pc: usize,
    allow_unicode: bool,
) -> Result<MethodNameKind, PrepareError> {
    match method_name_kind_in(name, pc, allow_unicode)? {
        MethodNameKind::ClassInitializer => Err(error(pc, PrepareErrorKind::InvalidMethodName)),
        kind => Ok(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_member_names_allowed_only_in_midlet_bundle_mode() {
        let chinese_field = "motion_Tank_攻击坦克".as_bytes();
        let chinese_method = "drawMenu标题".as_bytes();
        assert_eq!(
            validate_field_name_in(chinese_field, 0, false),
            Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("field name outside executable subset")
            ))
        );
        assert_eq!(validate_field_name_in(chinese_field, 0, true), Ok(()));
        assert_eq!(
            method_name_kind_in(chinese_method, 0, true),
            Ok(MethodNameKind::Ordinary)
        );
        assert_eq!(
            method_reference_name_kind_in(chinese_method, 4, true),
            Ok(MethodNameKind::Ordinary)
        );

        for invalid in [
            "bad/名".as_bytes(),
            "bad;名".as_bytes(),
            "bad.名".as_bytes(),
            "bad<名".as_bytes(),
            "bad\x01名".as_bytes(),
            &[0xff, 0xfe],
        ] {
            assert_eq!(
                method_name_kind_in(invalid, 7, true),
                Err(error(7, PrepareErrorKind::InvalidMethodName))
            );
        }
    }
}
