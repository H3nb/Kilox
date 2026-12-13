// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::io::Write;

fn zip_with_file(name: &str) -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = archive.new_file(name).start().unwrap();
    let mut payload = config.wrap(entry);
    payload.write_all(b"example").unwrap();
    let (entry, descriptor) = payload.finish().unwrap();
    entry.finish(descriptor).unwrap();
    archive.finish().unwrap()
}

#[test]
fn accepts_utf8_flag_disagreement_only_for_ascii_names() {
    let mut ascii = zip_with_file("data.txt");
    ascii[7] ^= 0x08;
    let archive = PackageArchive::open(&ascii).unwrap();
    assert_eq!(
        archive.read("data.txt").unwrap().unwrap().as_ref(),
        b"example"
    );

    let mut unicode = zip_with_file("données.txt");
    unicode[7] ^= 0x08;
    assert!(matches!(
        PackageArchive::open(&unicode),
        Err(ArchiveError::Malformed)
    ));
}

#[test]
fn missing_descriptor_requires_complete_local_metadata_and_contiguous_records() {
    let mut bytes = zip_with_file("data.txt");
    let zip = ZipArchive::from_slice(&bytes).unwrap();
    let header = zip.entries().next().unwrap().unwrap();
    let central = header.central_directory_offset() as usize;
    let eocd = zip.eocd_offset() as usize;
    let (_, payload_end) = zip
        .get_entry(header.wayfinder())
        .unwrap()
        .compressed_data_range();
    let payload_end = payload_end as usize;
    assert!(payload_end < central);

    // Fill in the local CRC and sizes while leaving bit 3 set.
    bytes.copy_within(central + 16..central + 28, 14);
    let mut bad_descriptor = bytes.clone();
    bad_descriptor[payload_end + 4] ^= 1;
    assert!(matches!(
        PackageArchive::open(&bad_descriptor),
        Err(ArchiveError::Malformed)
    ));

    bytes.drain(payload_end..central);
    let offset_field = eocd - (central - payload_end) + 16;
    bytes[offset_field..offset_field + 4].copy_from_slice(&(payload_end as u32).to_le_bytes());
    let archive = PackageArchive::open(&bytes).unwrap();
    assert_eq!(
        archive.read("data.txt").unwrap().unwrap().as_ref(),
        b"example"
    );

    bytes[14..18].fill(0);
    assert!(matches!(
        PackageArchive::open(&bytes),
        Err(ArchiveError::Malformed)
    ));
}

// Convert the writer's stored payload to one final uncompressed DEFLATE
// block. Retain bit 3 and zero local fields, varying only the descriptor.
fn deflated_example(trailer: &[u8]) -> Vec<u8> {
    let mut bytes = zip_with_file("data.txt");
    let zip = ZipArchive::from_slice(&bytes).unwrap();
    let header = zip.entries().next().unwrap().unwrap();
    let (start, end) = zip
        .get_entry(header.wayfinder())
        .unwrap()
        .compressed_data_range();
    let directory = zip.directory_offset() as usize;
    let offset_field = zip.eocd_offset() as usize + 16;
    let compressed_size = 12u32;
    let new_directory = start as usize + compressed_size as usize + trailer.len();
    bytes[6..8].copy_from_slice(&8u16.to_le_bytes());
    bytes[8..10].copy_from_slice(&8u16.to_le_bytes());
    bytes[14..26].fill(0);
    bytes[directory + 8..directory + 10].copy_from_slice(&8u16.to_le_bytes());
    bytes[directory + 10..directory + 12].copy_from_slice(&8u16.to_le_bytes());
    bytes[directory + 20..directory + 24].copy_from_slice(&compressed_size.to_le_bytes());
    bytes[offset_field..offset_field + 4].copy_from_slice(&(new_directory as u32).to_le_bytes());
    bytes.splice(end as usize..directory, trailer.iter().copied());
    bytes.splice(start as usize..start as usize, [1, 7, 0, 248, 255]);
    bytes
}

#[test]
fn deflate_without_descriptor_requires_verified_payload_and_exact_boundary() {
    let mut descriptor = b"PK\x07\x08".to_vec();
    descriptor.extend_from_slice(&rawzip::crc32(b"example").to_le_bytes());
    descriptor.extend_from_slice(&12u32.to_le_bytes());
    descriptor.extend_from_slice(&7u32.to_le_bytes());
    for trailer in [descriptor.as_slice(), &descriptor[4..], &[]] {
        let bytes = deflated_example(trailer);
        let archive = PackageArchive::open(&bytes).unwrap();
        assert_eq!(
            archive.read("data.txt").unwrap().unwrap().as_ref(),
            b"example"
        );
    }
    descriptor[4] ^= 1;
    for trailer in [descriptor.as_slice(), &descriptor[..7], &[0]] {
        let bytes = deflated_example(trailer);
        assert_eq!(
            PackageArchive::open(&bytes).unwrap_err(),
            ArchiveError::Malformed
        );
    }
    let mut bytes = deflated_example(&[]);
    let limits = ArchiveLimits {
        entry_bytes: 6,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        PackageArchive::open_with_limits(&bytes, limits).unwrap_err(),
        ArchiveError::LimitExceeded
    );
    let directory = ZipArchive::from_slice(&bytes).unwrap().directory_offset() as usize;
    bytes[18..22].copy_from_slice(&12u32.to_le_bytes());
    assert_eq!(
        PackageArchive::open(&bytes).unwrap_err(),
        ArchiveError::Malformed
    );
    bytes[18..22].fill(0);
    bytes[directory - 1] ^= 1;
    assert_eq!(
        PackageArchive::open(&bytes).unwrap_err(),
        ArchiveError::CorruptEntry
    );
    bytes[directory - 1] ^= 1;
    bytes[directory + 24] = 6;
    assert_eq!(
        PackageArchive::open(&bytes).unwrap_err(),
        ArchiveError::CorruptEntry
    );

    let mut stored = deflated_example(&[]);
    stored[8] = 0;
    stored[directory + 10] = 0;
    stored[directory + 24] = 12;
    assert_eq!(
        PackageArchive::open(&stored).unwrap_err(),
        ArchiveError::Malformed
    );
}

fn replace_all_bytes(haystack: &mut [u8], needle: &[u8], replacement: &[u8]) {
    assert_eq!(needle.len(), replacement.len());
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            haystack[i..i + needle.len()].copy_from_slice(replacement);
            i += needle.len();
        } else {
            i += 1;
        }
    }
}

fn zip_with_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for &(name, contents) in entries {
        if name.ends_with('/') && contents.is_empty() {
            archive.new_dir(name).create().unwrap();
        } else {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut payload = config.wrap(entry);
            payload.write_all(contents).unwrap();
            let (entry, descriptor) = payload.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
    }
    archive.finish().unwrap()
}

#[test]
fn accepts_root_dot_dir_leading_dot_slash_and_identical_duplicates() {
    let manifest = b"Manifest-Version: 1.0\r\nMIDlet-Name: Demo\r\n";
    let mut bytes = zip_with_entries(&[
        ("META-INF/", b""),
        ("META-INF/MANIFEST.MF", manifest),
        ("d/", b""),
        ("META-INF/", b""),
        ("META-INF/MANIFEST.MF", manifest),
        ("p/icons/app.png", b"PNG"),
    ]);
    // Patch placeholder names to the exact legacy JAR names (`./` and `./icons/app.png`).
    replace_all_bytes(&mut bytes, b"d/", b"./");
    replace_all_bytes(&mut bytes, b"p/icons/app.png", b"./icons/app.png");

    let archive = PackageArchive::open(&bytes).unwrap();
    assert_eq!(
        archive.names().collect::<Vec<_>>(),
        ["META-INF/MANIFEST.MF", "icons/app.png"]
    );
    assert_eq!(
        archive
            .read("META-INF/MANIFEST.MF")
            .unwrap()
            .unwrap()
            .as_ref(),
        manifest
    );
    assert_eq!(
        archive.read("icons/app.png").unwrap().unwrap().as_ref(),
        b"PNG"
    );
}

#[test]
fn rejects_non_empty_root_dot_dir_dot_traversal_and_conflicting_duplicates() {
    let mut non_empty_dot = zip_with_entries(&[("dx", b"x")]);
    replace_all_bytes(&mut non_empty_dot, b"dx", b"./");
    assert_eq!(
        PackageArchive::open(&non_empty_dot).unwrap_err(),
        ArchiveError::Malformed
    );

    for (placeholder, invalid) in [
        ("x/xx/escape", "./../escape"),
        ("dir/x/file", "dir/./file"),
        ("z", "."),
        ("x/x/file", "././file"),
    ] {
        let mut bytes = zip_with_entries(&[(placeholder, b"x")]);
        replace_all_bytes(&mut bytes, placeholder.as_bytes(), invalid.as_bytes());
        assert_eq!(
            PackageArchive::open(&bytes).unwrap_err(),
            ArchiveError::InvalidName,
            "expected InvalidName for {invalid:?}"
        );
    }

    let conflicting = zip_with_entries(&[
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"),
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 2.0\r\n"),
    ]);
    assert_eq!(
        PackageArchive::open(&conflicting).unwrap_err(),
        ArchiveError::DuplicateName
    );
}

#[test]
fn tolerates_legacy_non_utf8_non_class_entries_and_rejects_flagged_class_or_unsafe_names() {
    let manifest = b"Manifest-Version: 1.0\r\n";
    let base = zip_with_entries(&[("META-INF/MANIFEST.MF", manifest), ("res/abcd.png", b"PNG")]);

    // Tolerated: legacy OEM non-UTF-8 resource name with UTF-8 flag (bit 11) unset.
    let mut legacy = base.clone();
    replace_all_bytes(&mut legacy, b"res/abcd.png", b"res/\x8e\x9a\xb1\xc2.png");
    let archive = PackageArchive::open(&legacy).expect("legacy non-UTF-8 resource accepted");
    assert_eq!(
        archive
            .read("META-INF/MANIFEST.MF")
            .unwrap()
            .unwrap()
            .as_ref(),
        manifest
    );
    assert_eq!(
        archive.names().collect::<Vec<_>>(),
        vec!["META-INF/MANIFEST.MF"]
    );

    // Must still fail: non-UTF-8 name when bit 11 (UTF-8 flag 0x0800) is set.
    let mut flagged = legacy.clone();
    // Set bit 11 in both local header (flags at +6) and central header (flags at +8) for entry 2.
    let name_bytes = b"res/\x8e\x9a\xb1\xc2.png";
    let local_name = flagged
        .windows(name_bytes.len())
        .position(|w| w == name_bytes)
        .unwrap();
    let central_name = flagged[local_name + 1..]
        .windows(name_bytes.len())
        .position(|w| w == name_bytes)
        .unwrap()
        + local_name
        + 1;
    let local_hdr = local_name - 30;
    let central_hdr = central_name - 46;
    flagged[local_hdr + 7] |= 0x08;
    flagged[central_hdr + 9] |= 0x08;
    assert_eq!(
        PackageArchive::open(&flagged).unwrap_err(),
        ArchiveError::InvalidName
    );

    // Must still fail: non-UTF-8 `.class` entry even without bit 11.
    let mut bad_class = zip_with_entries(&[("pkg/ab.class", b"CLASS")]);
    replace_all_bytes(&mut bad_class, b"pkg/ab.class", b"pkg/\x80\x81.class");
    assert_eq!(
        PackageArchive::open(&bad_class).unwrap_err(),
        ArchiveError::InvalidName
    );

    // Must still fail: non-UTF-8 entry with path traversal or backslash.
    for (placeholder, invalid) in [
        ("aa/bbcd.png", b"../\x8e\x9a\xb1\xc2.png".as_slice()),
        ("aa/bbcd.png", b"aa\\\x8e\x9a\xb1\xc2.png".as_slice()),
    ] {
        let mut bad = zip_with_entries(&[(placeholder, b"PNG")]);
        replace_all_bytes(&mut bad, placeholder.as_bytes(), invalid);
        assert_eq!(
            PackageArchive::open(&bad).unwrap_err(),
            ArchiveError::InvalidName
        );
    }
}
