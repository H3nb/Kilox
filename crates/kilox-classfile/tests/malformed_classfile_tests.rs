// SPDX-License-Identifier: GPL-3.0-only
//! Hostile and malformed input regression suite for `kilox-classfile`.

use kilox_classfile::archive::{ArchiveError, ArchiveLimits, PackageArchive};
use kilox_classfile::classfile::{parse_class as parse, ParseErrorKind, MAX_CLASS_BYTES};

/// Builds a minimal valid Java 48.0 class (`class A extends java/lang/Object`).
fn minimal_valid_class() -> Vec<u8> {
    let mut out = Vec::new();
    // Magic + minor 0 + major 48
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&48u16.to_be_bytes());
    // Constant pool count = 5 (indices 1..=4)
    out.extend_from_slice(&5u16.to_be_bytes());
    // #1: Utf8 "A"
    out.push(1);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(b"A");
    // #2: Class #1
    out.push(7);
    out.extend_from_slice(&1u16.to_be_bytes());
    // #3: Utf8 "java/lang/Object"
    out.push(1);
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(b"java/lang/Object");
    // #4: Class #3
    out.push(7);
    out.extend_from_slice(&3u16.to_be_bytes());
    // access_flags = ACC_PUBLIC | ACC_SUPER
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    // this_class = #2, super_class = #4
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&4u16.to_be_bytes());
    // interfaces_count, fields_count, methods_count, attributes_count = 0
    out.extend_from_slice(&[0u8; 8]);
    out
}

#[test]
fn valid_minimal_class_parses_and_any_truncation_returns_unexpected_eof() {
    let valid = minimal_valid_class();
    let parsed = parse(&valid).expect("minimal 48.0 class should parse");
    assert_eq!(parsed.major_version, 48);
    assert_eq!(parsed.minor_version, 0);
    assert_eq!(parsed.this_class, 2);
    assert_eq!(parsed.super_class, 4);

    // Every strict prefix of a valid class file must fail cleanly with UnexpectedEof (never panic).
    for len in 0..valid.len() {
        let err = parse(&valid[..len]).expect_err("truncated class must fail");
        assert_eq!(
            err.kind,
            ParseErrorKind::UnexpectedEof,
            "truncation at len={len}"
        );
    }
}

#[test]
fn rejects_bad_magic_trailing_bytes_and_unsupported_versions() {
    let mut bad_magic = minimal_valid_class();
    bad_magic[0] = 0xDE;
    assert_eq!(
        parse(&bad_magic).unwrap_err().kind,
        ParseErrorKind::BadMagic
    );

    let mut trailing = minimal_valid_class();
    trailing.push(0x00);
    assert_eq!(
        parse(&trailing).unwrap_err().kind,
        ParseErrorKind::TrailingBytes
    );

    for (major, minor) in [(44u16, 0u16), (48, 1), (51, 0), (65, 0)] {
        let mut bad_ver = minimal_valid_class();
        bad_ver[4..6].copy_from_slice(&minor.to_be_bytes());
        bad_ver[6..8].copy_from_slice(&major.to_be_bytes());
        assert_eq!(
            parse(&bad_ver).unwrap_err().kind,
            ParseErrorKind::UnsupportedVersion { major, minor },
            "version {major}.{minor}"
        );
    }
}

#[test]
fn rejects_zero_constant_pool_unknown_tags_and_invalid_modified_utf8() {
    let mut zero_cp = minimal_valid_class();
    zero_cp[8..10].copy_from_slice(&0u16.to_be_bytes());
    assert_eq!(
        parse(&zero_cp).unwrap_err().kind,
        ParseErrorKind::InvalidConstantPoolCount
    );

    // Java 7+ MethodHandle (tag 15) and InvokeDynamic (tag 18) must be rejected cleanly.
    for tag in [15u8, 18, 99] {
        let mut bad_tag = minimal_valid_class();
        bad_tag[10] = tag;
        assert_eq!(
            parse(&bad_tag).unwrap_err().kind,
            ParseErrorKind::UnknownConstantTag(tag)
        );
    }

    // Embedded raw NUL byte (0x00) is forbidden in JVM Modified UTF-8.
    let mut bad_utf8 = minimal_valid_class();
    bad_utf8[13] = 0x00;
    assert_eq!(
        parse(&bad_utf8).unwrap_err().kind,
        ParseErrorKind::InvalidModifiedUtf8
    );

    // Lone continuation / invalid lead byte 0xFF is forbidden in Modified UTF-8.
    let mut bad_lead = minimal_valid_class();
    bad_lead[13] = 0xFF;
    assert_eq!(
        parse(&bad_lead).unwrap_err().kind,
        ParseErrorKind::InvalidModifiedUtf8
    );
}

#[test]
fn rejects_out_of_bounds_and_wrong_kind_class_references() {
    // Point this_class to #1 (Utf8 instead of Class).
    let mut wrong_kind = minimal_valid_class();
    let tail = wrong_kind.len() - 12; // this_class offset
    wrong_kind[tail..tail + 2].copy_from_slice(&1u16.to_be_bytes());
    assert!(matches!(
        parse(&wrong_kind).unwrap_err().kind,
        ParseErrorKind::InvalidReference { index: 1, .. }
    ));

    // Point this_class past the end of the constant pool.
    let mut oob = minimal_valid_class();
    oob[tail..tail + 2].copy_from_slice(&99u16.to_be_bytes());
    assert!(matches!(
        parse(&oob).unwrap_err().kind,
        ParseErrorKind::InvalidReference { index: 99, .. }
    ));
}

#[test]
fn rejects_oversized_class_input_before_parsing() {
    let huge = vec![0u8; MAX_CLASS_BYTES + 1];
    assert_eq!(
        parse(&huge).unwrap_err().kind,
        ParseErrorKind::InputTooLarge
    );
}

#[test]
fn rejects_corrupt_zip_and_enforces_archive_size_and_entry_limits() {
    assert!(PackageArchive::open(b"not a zip archive").is_err());

    let mut raw_zip = Vec::new();
    let mut writer = rawzip::ZipArchiveWriter::new(&mut raw_zip);
    for idx in 0..4 {
        let name = format!("f{idx}.bin");
        let (mut entry, config) = writer.new_file(&name).start().unwrap();
        let mut enc = config.wrap(&mut entry);
        std::io::Write::write_all(&mut enc, &[b'A'; 64]).unwrap();
        let (_, desc) = enc.finish().unwrap();
        entry.finish(desc).unwrap();
    }
    writer.finish().unwrap();

    // Enforce max archive size limit.
    let tight_archive = ArchiveLimits {
        archive_bytes: raw_zip.len() - 1,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        PackageArchive::open_with_limits(&raw_zip, tight_archive).unwrap_err(),
        ArchiveError::LimitExceeded
    );

    // Enforce max entry count limit.
    let tight_entries = ArchiveLimits {
        entries: 2,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        PackageArchive::open_with_limits(&raw_zip, tight_entries).unwrap_err(),
        ArchiveError::LimitExceeded
    );

    // Enforce total expanded bytes limit.
    let tight_expanded = ArchiveLimits {
        expanded_bytes: 128,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        PackageArchive::open_with_limits(&raw_zip, tight_expanded).unwrap_err(),
        ArchiveError::LimitExceeded
    );
}
