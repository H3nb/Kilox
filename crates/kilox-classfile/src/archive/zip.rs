// SPDX-License-Identifier: GPL-3.0-only
use miniz_oxide::inflate::core::{
    decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF, DecompressorOxide,
};
use miniz_oxide::inflate::TINFLStatus;
use rawzip::{CompressionMethod, ZipArchive};
use std::borrow::Cow;
use std::collections::BTreeMap;

use super::manifest::{self, ManifestError, ManifestMain};
use super::validate::{
    descriptor_end, read_u16, read_u32, validate_extra_fields, verify_entry_ranges,
    ExtraFieldContext,
};
use super::{ArchiveError, ArchiveLimits, Entry, PackageArchive, MAX_NAME_BYTES};

impl<'a> PackageArchive<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, ArchiveError> {
        Self::open_with_limits(bytes, ArchiveLimits::default())
    }

    pub fn open_with_limits(bytes: &'a [u8], limits: ArchiveLimits) -> Result<Self, ArchiveError> {
        if bytes.len() > limits.archive_bytes {
            return Err(ArchiveError::LimitExceeded);
        }
        let zip = ZipArchive::from_slice(bytes).map_err(|_| ArchiveError::Malformed)?;
        let eocd = zip.eocd_offset() as usize;
        let (directory_start, count) = directory_bounds(bytes, eocd)?;
        if count > limits.entries {
            return Err(ArchiveError::LimitExceeded);
        }
        if zip.directory_offset() != directory_start as u64 || zip.entries_hint() != count as u64 {
            return Err(ArchiveError::Malformed);
        }

        let mut entries = BTreeMap::new();
        let mut ranges = Vec::with_capacity(count);
        let mut expanded_total = 0usize;
        let mut central_end = directory_start;
        for header in zip.entries() {
            if ranges.len() == count {
                return Err(ArchiveError::Malformed);
            }
            let header = header.map_err(|_| ArchiveError::Malformed)?;
            let central_offset = header.central_directory_offset() as usize;
            central_end = [28, 30, 32]
                .into_iter()
                .try_fold(central_offset + 46, |end, field| {
                    read_u16(bytes, central_offset + field).map(|len| end + usize::from(len))
                })
                .ok_or(ArchiveError::Malformed)?;
            if read_u16(bytes, central_offset + 34) != Some(0) {
                return Err(ArchiveError::UnsupportedFormat);
            }
            let has_jar_marker = validate_extra_fields(
                header.extra_fields(),
                ExtraFieldContext {
                    compressed_size: header.compressed_size_hint(),
                    uncompressed_size: header.uncompressed_size_hint(),
                    allow_legacy_padding: false,
                    allow_truncated_jar_marker: false,
                },
            )?;
            let flags = header.flags();
            let method = header.compression_method();
            if !matches!(
                method,
                CompressionMethod::STORE | CompressionMethod::DEFLATE
            ) {
                return Err(ArchiveError::UnsupportedFormat);
            }
            // Stored payloads can retain compression option bits; the method
            // still determines their bytes, bounds and CRC validation.
            const UTF8_NAME_FLAG: u16 = 0x0800;
            let allowed_flags = UTF8_NAME_FLAG | 0x000e;
            if flags.bits() & !allowed_flags != 0 {
                return Err(ArchiveError::UnsupportedFormat);
            }
            let path = header.file_path();
            let entry_name = entry_name(path.as_bytes(), flags.bits() & UTF8_NAME_FLAG != 0)?;
            let is_directory = match entry_name {
                EntryName::RootDirectory => true,
                EntryName::Path(name) => name.ends_with('/'),
                EntryName::OpaqueLegacy { is_directory } => is_directory,
            };
            let expanded_size = usize::try_from(header.uncompressed_size_hint())
                .map_err(|_| ArchiveError::LimitExceeded)?;
            expanded_total = expanded_total
                .checked_add(expanded_size)
                .filter(|total| *total <= limits.expanded_bytes)
                .ok_or(ArchiveError::LimitExceeded)?;
            if expanded_size > limits.entry_bytes {
                return Err(ArchiveError::LimitExceeded);
            }
            if is_directory && expanded_size != 0 {
                return Err(ArchiveError::Malformed);
            }

            let slice = zip
                .get_entry(header.wayfinder())
                .map_err(|_| ArchiveError::Malformed)?;
            let (data_start, data_end) = slice.compressed_data_range();
            if data_end > directory_start as u64 {
                return Err(ArchiveError::Malformed);
            }
            let data = data_start as usize..data_end as usize;
            let crc = header.crc32();
            let local = slice.local_header();
            // Identical ASCII filenames have the same meaning with either encoding flag.
            let differing_flags = local.flags().bits() ^ flags.bits();
            let compatible_flags = differing_flags == 0
                || (differing_flags == UTF8_NAME_FLAG && path.as_bytes().is_ascii());
            let names_match = local.file_path().as_bytes() == path.as_bytes()
                || compatible_opaque_legacy_local_name(
                    &entry_name,
                    flags.bits(),
                    local.flags().bits(),
                    local.file_path().as_bytes(),
                );
            if !names_match
                || !compatible_flags
                || local.compression_method() != method
                || (method == CompressionMethod::STORE && data.len() != expanded_size)
            {
                return Err(ArchiveError::Malformed);
            }
            let stored_and_aligned =
                method == CompressionMethod::STORE && data.start.is_multiple_of(4);
            validate_extra_fields(
                local.extra_fields(),
                ExtraFieldContext {
                    compressed_size: local.compressed_size_hint(),
                    uncompressed_size: local.uncompressed_size_hint(),
                    allow_legacy_padding: stored_and_aligned,
                    allow_truncated_jar_marker: has_jar_marker,
                },
            )?;
            let local_values = [
                u64::from(local.crc32()),
                local.compressed_size_hint(),
                local.uncompressed_size_hint(),
            ];
            let central_values = [
                u64::from(crc),
                header.compressed_size_hint(),
                header.uncompressed_size_hint(),
            ];
            let candidate = Entry {
                data: data.clone(),
                expanded_size,
                method,
                crc,
            };
            let (end, require_contiguous) = if flags.has_data_descriptor() {
                if local_values
                    .into_iter()
                    .zip(central_values)
                    .any(|(local, central)| local != 0 && local != central)
                {
                    return Err(ArchiveError::Malformed);
                }
                let expected = [crc, data.len() as u32, expanded_size as u32];
                // Some old writers set bit 3 but filled the local header instead.
                // Require the next record immediately at data.end when no descriptor exists.
                if let Some(end) = descriptor_end(bytes, data.end, expected) {
                    (end, false)
                } else if local_values == central_values {
                    (data.end, true)
                } else if flags.bits() == 8
                    && differing_flags == 0
                    && method == CompressionMethod::DEFLATE
                    && local_values == [0; 3]
                    && (data.end == directory_start || bytes[data.end..].starts_with(b"PK\x03\x04"))
                {
                    // Some legacy JAR writers omit the bit-3 descriptor even
                    // with zero local fields. Require an exact DEFLATE stream,
                    // expanded size and CRC now, plus adjacency in the range check.
                    read_entry_bytes(bytes, &candidate)?;
                    (data.end, true)
                } else {
                    return Err(ArchiveError::Malformed);
                }
            } else {
                if local_values != central_values {
                    return Err(ArchiveError::Malformed);
                }
                (data.end, false)
            };
            ranges.push((
                header.local_header_offset() as usize..end,
                require_contiguous,
            ));
            if let EntryName::Path(name) = entry_name {
                // Legacy J2ME packaging (e.g. `jar cf out.jar .`) frequently emits
                // byte-identical duplicate META-INF/ and MANIFEST.MF entries.
                if let Some(existing) = entries.get(name) {
                    if !entries_have_identical_payload(bytes, is_directory, existing, &candidate)? {
                        return Err(ArchiveError::DuplicateName);
                    }
                } else {
                    entries.insert(name.to_owned(), candidate);
                }
            }
        }

        verify_entry_ranges(&mut ranges, count, central_end, eocd, directory_start)?;
        Ok(Self {
            bytes,
            entries: Cow::Owned(entries),
        })
    }

    /// File names in bytewise order. Directory markers have no readable payload.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries
            .keys()
            .map(String::as_str)
            .filter(|name| !name.ends_with('/'))
    }

    /// Reads exactly one file and checks its length and CRC before returning it.
    /// Stored entries borrow the input. DEFLATE entries own a bounded buffer.
    pub fn read(&self, name: &str) -> Result<Option<Cow<'a, [u8]>>, ArchiveError> {
        self.read_bounded(name, usize::MAX)
    }

    /// Reads only the main attributes of the canonical manifest entry.
    ///
    /// The entry is limited to 256 KiB before inflation. A missing entry
    /// returns `None`. Named sections and signature metadata are not parsed.
    pub fn manifest_main(&self) -> Result<Option<ManifestMain>, ManifestError> {
        self.manifest_main_with(manifest::ManifestMain::parse)
    }

    /// Applies the bounded MIDlet-suite compatibility rule for the final line.
    pub fn suite_manifest_main(&self) -> Result<Option<ManifestMain>, ManifestError> {
        self.manifest_main_with(manifest::ManifestMain::parse_suite)
    }

    /// Lenient manifest reader for standalone JARs (also accepts case-insensitive
    /// `META-INF/MANIFEST.MF` paths).
    pub fn lenient_suite_manifest_main(&self) -> Result<Option<ManifestMain>, ManifestError> {
        let manifest_path = if self.entries.contains_key(manifest::MANIFEST_PATH) {
            Some(manifest::MANIFEST_PATH)
        } else {
            self.entries
                .keys()
                .map(String::as_str)
                .find(|name| name.eq_ignore_ascii_case(manifest::MANIFEST_PATH))
        };
        let Some(path) = manifest_path else {
            return Ok(None);
        };
        self.read_bounded(path, manifest::MAX_MANIFEST_BYTES)
            .map_err(ManifestError::Archive)?
            .as_deref()
            .map(manifest::ManifestMain::parse_suite_lenient)
            .transpose()
    }

    fn manifest_main_with(
        &self,
        parse: fn(&[u8]) -> Result<ManifestMain, ManifestError>,
    ) -> Result<Option<ManifestMain>, ManifestError> {
        self.read_bounded(manifest::MANIFEST_PATH, manifest::MAX_MANIFEST_BYTES)
            .map_err(ManifestError::Archive)?
            .as_deref()
            .map(parse)
            .transpose()
    }

    pub fn entry_size(&self, name: &str) -> Option<usize> {
        self.entries
            .get(name)
            .filter(|_| !name.ends_with('/'))
            .map(|entry| entry.expanded_size)
    }

    pub fn read_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> Result<Option<Cow<'a, [u8]>>, ArchiveError> {
        let Some(entry) = self.entries.get(name).filter(|_| !name.ends_with('/')) else {
            return Ok(None);
        };
        if entry.expanded_size > limit {
            return Err(ArchiveError::LimitExceeded);
        }
        Ok(Some(read_entry_bytes(self.bytes, entry)?))
    }
}

// The accepted package has a single classic directory at the end of the input.
fn directory_bounds(bytes: &[u8], eocd: usize) -> Result<(usize, usize), ArchiveError> {
    let malformed = ArchiveError::Malformed;
    let on_disk = read_u16(bytes, eocd + 8).ok_or(malformed)?;
    let total = read_u16(bytes, eocd + 10).ok_or(malformed)?;
    let size = read_u32(bytes, eocd + 12).ok_or(malformed)?;
    let offset = read_u32(bytes, eocd + 16).ok_or(malformed)?;
    let comment_size = read_u16(bytes, eocd + 20).ok_or(malformed)?;
    if read_u32(bytes, eocd + 4) != Some(0)
        || on_disk != total
        || total == u16::MAX
        || size == u32::MAX
        || offset == u32::MAX
    {
        return Err(ArchiveError::UnsupportedFormat);
    }
    if offset.checked_add(size).map(|end| end as usize) != Some(eocd)
        || eocd + 22 + usize::from(comment_size) != bytes.len()
    {
        return Err(malformed);
    }
    Ok((offset as usize, usize::from(total)))
}

enum EntryName<'a> {
    RootDirectory,
    Path(&'a str),
    /// Non-UTF-8 OEM/legacy non-class entry (ZIP bit 11 unset) whose path is
    /// still traversal-safe and whose ZIP payload/range bounds are verified.
    OpaqueLegacy {
        is_directory: bool,
    },
}

fn entry_name(path: &[u8], utf8_flagged: bool) -> Result<EntryName<'_>, ArchiveError> {
    if path.len() > MAX_NAME_BYTES {
        return Err(ArchiveError::LimitExceeded);
    }
    // Legacy J2ME JARs packaged with `jar cf out.jar .` often include a `./` root
    // directory marker or a leading `./` prefix on relative paths.
    if path == b"./" {
        return Ok(EntryName::RootDirectory);
    }
    let trimmed = path.strip_prefix(b"./").unwrap_or(path);
    let is_directory = trimmed.ends_with(b"/");
    let body = trimmed.strip_suffix(b"/").unwrap_or(trimmed);
    if trimmed.iter().any(|&b| matches!(b, b'\\' | b'\0' | b':'))
        || body
            .split(|&b| b == b'/')
            .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return Err(ArchiveError::InvalidName);
    }
    match std::str::from_utf8(trimmed) {
        Ok(name) => Ok(EntryName::Path(name)),
        Err(_) => {
            // PKWARE APPNOTE §4.4.4: entries with bit 11 clear may use OEM/legacy
            // encodings (e.g. CP437/GBK) on repacked Windows JARs. Reject if bit 11
            // claims UTF-8 or if the entry is a `.class` file.
            let is_class = !is_directory
                && trimmed.len() >= 6
                && trimmed[trimmed.len() - 6..].eq_ignore_ascii_case(b".class");
            if utf8_flagged || is_class {
                return Err(ArchiveError::InvalidName);
            }
            Ok(EntryName::OpaqueLegacy { is_directory })
        }
    }
}

fn compatible_opaque_legacy_local_name(
    central_name: &EntryName<'_>,
    central_flags: u16,
    local_flags: u16,
    local_path: &[u8],
) -> bool {
    const UTF8_NAME_FLAG: u16 = 0x0800;
    let EntryName::OpaqueLegacy { is_directory } = *central_name else {
        return false;
    };
    if (central_flags | local_flags) & UTF8_NAME_FLAG != 0 || local_path.is_ascii() {
        return false;
    }
    if local_path.len() > MAX_NAME_BYTES {
        return false;
    }
    let trimmed = local_path.strip_prefix(b"./").unwrap_or(local_path);
    let local_is_dir = trimmed.ends_with(b"/");
    if local_is_dir != is_directory {
        return false;
    }
    let body = trimmed.strip_suffix(b"/").unwrap_or(trimmed);
    if trimmed.iter().any(|&b| matches!(b, b'\\' | b'\0' | b':'))
        || body
            .split(|&b| b == b'/')
            .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return false;
    }
    let is_class = !local_is_dir
        && trimmed.len() >= 6
        && trimmed[trimmed.len() - 6..].eq_ignore_ascii_case(b".class");
    !is_class
}

fn read_entry_bytes<'a>(bytes: &'a [u8], entry: &Entry) -> Result<Cow<'a, [u8]>, ArchiveError> {
    let input = &bytes[entry.data.clone()];
    let data = if entry.method == CompressionMethod::STORE {
        Cow::Borrowed(input)
    } else {
        Cow::Owned(inflate(input, entry.expanded_size)?)
    };
    if rawzip::crc32(&data) != entry.crc {
        return Err(ArchiveError::CorruptEntry);
    }
    Ok(data)
}

fn entries_have_identical_payload(
    bytes: &[u8],
    is_directory: bool,
    existing: &Entry,
    candidate: &Entry,
) -> Result<bool, ArchiveError> {
    if is_directory {
        return Ok(true);
    }
    if existing.expanded_size != candidate.expanded_size || existing.crc != candidate.crc {
        return Ok(false);
    }
    let existing_raw = &bytes[existing.data.clone()];
    let candidate_raw = &bytes[candidate.data.clone()];
    if existing.method == candidate.method && existing_raw == candidate_raw {
        return Ok(true);
    }
    let existing_bytes = read_entry_bytes(bytes, existing)?;
    let candidate_bytes = read_entry_bytes(bytes, candidate)?;
    Ok(existing_bytes.as_ref() == candidate_bytes.as_ref())
}

fn inflate(input: &[u8], size: usize) -> Result<Vec<u8>, ArchiveError> {
    let mut output = Vec::new();
    // A spare byte lets the inflater finish an end marker after exact-size output.
    output
        .try_reserve_exact(size + 1)
        .map_err(|_| ArchiveError::AllocationFailed)?;
    output.resize(size + 1, 0);
    let (status, consumed, written) = decompress(
        &mut DecompressorOxide::new(),
        input,
        &mut output,
        0,
        TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    if status != TINFLStatus::Done || consumed != input.len() || written != size {
        return Err(ArchiveError::CorruptEntry);
    }
    output.truncate(size);
    Ok(output)
}
