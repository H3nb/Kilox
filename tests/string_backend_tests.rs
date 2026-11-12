// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::class_library::string::{JavaString, StringChange, StringError, MAX_STRING_UNITS};

fn text(units: &[u16]) -> JavaString {
    JavaString::from_units(units).unwrap()
}

#[test]
fn utf16_units_remain_independent_including_surrogates_and_nul() {
    let mut source = [0x41, 0xd83d, 0xde00, 0xd800, 0];
    let value = text(&source);
    source[0] = 0x42;
    assert_eq!(source[0], 0x42);
    assert_eq!(value.length(), 5);
    assert_eq!(value.char_at(0), Ok(0x41));
    assert_eq!(value.char_at(1), Ok(0xd83d));
    assert_eq!(value.substring(2, 4).unwrap().as_units(), &[0xde00, 0xd800]);
    assert_eq!(value.char_at(-1), Err(StringError::IndexOutOfBounds));
    assert_eq!(value.char_at(5), Err(StringError::IndexOutOfBounds));
    assert_eq!(value.substring(5, 5).unwrap(), JavaString::empty());
    assert_eq!(value.substring(4, 3), Err(StringError::IndexOutOfBounds));
    assert_eq!(
        value.substring(0, i32::MAX),
        Err(StringError::IndexOutOfBounds)
    );
}

#[test]
fn modified_utf8_is_not_standard_utf8_or_lossy_unicode() {
    let encoded = [
        0x41, 0xc0, 0x80, 0xc2, 0x80, 0xe0, 0xa0, 0x80, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80, 0xed,
        0xa0, 0x80,
    ];
    assert_eq!(
        JavaString::from_modified_utf8(&encoded).unwrap().as_units(),
        &[0x41, 0, 0x80, 0x800, 0xd83d, 0xde00, 0xd800]
    );
    for malformed in [
        &b"\0"[..],
        &[0xc0][..],
        &[0xc0, 0x81][..],
        &[0xc1, 0x80][..],
        &[0xe0, 0x80, 0x80][..],
        &[0xe1, 0x80][..],
        &[0xe1, 0x41, 0x80][..],
        &[0xf0, 0x9f, 0x98, 0x80][..],
        &[0x80][..],
    ] {
        assert_eq!(
            JavaString::from_modified_utf8(malformed),
            Err(StringError::InvalidModifiedUtf8)
        );
    }
}

#[test]
fn java_hash_wraps_and_comparison_uses_unsigned_units_and_exact_difference() {
    assert_eq!(JavaString::empty().hash_code(), 0);
    assert_eq!(text(&[0x41, 0xd83d, 0xde00]).hash_code(), 1_835_364);
    assert_eq!(text(&[0xffff; 8]).hash_code(), 838_152_064);
    assert_eq!(text(&[0xffff]).compare_to(&text(&[0])), 65_535);
    assert_eq!(text(&[0x41]).compare_to(&text(&[0x41, 0, 0])), -2);
    assert_ne!(text(&[0xd800]), text(&[0xfffd]));
}

#[test]
fn copies_validate_all_bounds_before_mutating_destination() {
    let value = text(&[1, 0xd800, 3]);
    let mut destination = [7; 4];
    for (begin, end, offset) in [
        (-1, 0, 0),
        (2, 1, 0),
        (0, 4, 0),
        (0, 3, -1),
        (0, 3, 2),
        (0, 3, i32::MAX),
        (3, 3, 5),
    ] {
        assert_eq!(
            value.get_chars(begin, end, &mut destination, offset),
            Err(StringError::IndexOutOfBounds)
        );
        assert_eq!(destination, [7; 4]);
    }
    value.get_chars(0, 3, &mut destination, 1).unwrap();
    assert_eq!(destination, [7, 1, 0xd800, 3]);
    value.get_chars(3, 3, &mut destination, 4).unwrap();
    assert_eq!(
        JavaString::from_units_range(&[1, 2], 2, 0)
            .unwrap()
            .length(),
        0
    );
    assert_eq!(
        JavaString::from_units_range(&[1, 2], 1, i32::MAX),
        Err(StringError::IndexOutOfBounds)
    );
}

#[test]
fn searches_follow_char_and_from_index_rules() {
    let value = text(&[0x61, 0xd83d, 0xde00, 0x61, 0x62, 0x61, 0x62, 0x61, 0x63]);
    assert_eq!(value.index_of_char(0xd83d, -5), 1);
    assert_eq!(value.index_of_char(0x1f600, 0), -1);
    assert_eq!(value.index_of_char(-1, 0), -1);
    assert_eq!(value.index_of_char(0x61, i32::MAX), -1);
    assert_eq!(value.last_index_of_char(0x61, i32::MAX), 7);
    assert_eq!(value.last_index_of_char(0x61, -1), -1);
    assert_eq!(value.last_index_of_char(0x61, 6), 5);
    assert_eq!(value.index_of(&text(&[0x61, 0x62, 0x61, 0x63]), 0), Ok(5));
    assert_eq!(value.index_of(&text(&[0xd83d, 0xde00]), 2), Ok(-1));
    assert_eq!(value.index_of(&JavaString::empty(), -1), Ok(0));
    assert_eq!(
        value.index_of(&JavaString::empty(), i32::MAX),
        Ok(value.length())
    );
    assert!(value.starts_with(&JavaString::empty(), value.length()));
    assert!(!value.starts_with(&JavaString::empty(), -1));
    assert!(!value.starts_with(&JavaString::empty(), value.length() + 1));
    assert!(value.ends_with(&text(&[0x61, 0x63])));
}

#[test]
fn repetitive_search_falls_back_without_missing_overlapping_match() {
    let mut source = vec![0x61; 16_384];
    source.push(0x62);
    let mut needle = vec![0x61; 8_192];
    needle.push(0x62);
    assert_eq!(text(&source).index_of(&text(&needle), 0), Ok(8_192));
    assert_eq!(
        text(&[1, 2, 1, 2, 1, 3]).index_of(&text(&[1, 2, 1, 3]), 0),
        Ok(2)
    );
}

#[test]
fn transformations_report_required_receiver_identity_and_ascii_trim() {
    let value = text(&[0xa0, 0xd800, 0x20]);
    assert_eq!(
        value.concat(&JavaString::empty()),
        Ok(StringChange::Unchanged)
    );
    assert_eq!(value.replace(0x61, 0x62), Ok(StringChange::Unchanged));
    assert_eq!(
        value.replace(0xd800, 0x61),
        Ok(StringChange::New(text(&[0xa0, 0x61, 0x20])))
    );
    assert_eq!(value.trim(), Ok(StringChange::New(text(&[0xa0, 0xd800]))));
    assert_eq!(
        text(&[0, 9, 0x20]).trim(),
        Ok(StringChange::New(JavaString::empty()))
    );
    assert_eq!(text(&[0xa0]).trim(), Ok(StringChange::Unchanged));
    assert_eq!(JavaString::empty().trim(), Ok(StringChange::Unchanged));
    assert_eq!(
        text(&[1]).concat(&text(&[2])),
        Ok(StringChange::New(text(&[1, 2])))
    );
}

#[test]
fn payload_limit_is_explicit_and_failed_concat_preserves_source() {
    let maximum = text(&vec![0x61; MAX_STRING_UNITS]);
    assert_eq!(maximum.length(), MAX_STRING_UNITS as i32);
    assert_eq!(
        maximum.concat(&text(&[0x62])),
        Err(StringError::LimitExceeded)
    );
    assert_eq!(maximum.char_at(maximum.length() - 1), Ok(0x61));
    assert_eq!(
        JavaString::from_units(&vec![0; MAX_STRING_UNITS + 1]),
        Err(StringError::LimitExceeded)
    );
    assert_eq!(
        JavaString::from_modified_utf8(&vec![0x61; MAX_STRING_UNITS + 1]),
        Err(StringError::LimitExceeded)
    );
}
