// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, in-memory access to the ZIP container of an application package.

mod manifest;
pub use manifest::{ManifestError, ManifestMain};

use miniz_oxide::inflate::core::{
    decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF, DecompressorOxide,
};
use miniz_oxide::inflate::TINFLStatus;
use rawzip::{
    extra_fields::{ExtraFieldId, ExtraFields},
    CompressionMethod, ZipArchive,
};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

const MAX_ARCHIVE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ENTRY_BYTES: usize = 16 * 1024 * 1024;
const MAX_EXPANDED_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
pub const MAX_NAME_BYTES: usize = 1024;

/// Admission limits supplied by the host for an application archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveLimits {
    pub archive_bytes: usize,
    pub entry_bytes: usize,
    pub expanded_bytes: usize,
    pub entries: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            archive_bytes: MAX_ARCHIVE_BYTES,
            entry_bytes: MAX_ENTRY_BYTES,
            expanded_bytes: MAX_EXPANDED_BYTES,
            entries: MAX_ENTRIES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveError {
    Malformed,
    UnsupportedFormat,
    InvalidName,
    DuplicateName,
    LimitExceeded,
    AllocationFailed,
    CorruptEntry,
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Malformed => "malformed ZIP container",
            Self::UnsupportedFormat => "unsupported ZIP container feature",
            Self::InvalidName => "invalid ZIP entry name",
            Self::DuplicateName => "duplicate ZIP entry name",
            Self::LimitExceeded => "ZIP container exceeds the package limits",
            Self::AllocationFailed => "could not allocate an entry buffer",
            Self::CorruptEntry => "ZIP entry content does not match its metadata",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ArchiveError {}

#[derive(Debug, Clone)]
struct Entry {
    data: Range<usize>,
    expanded_size: usize,
    method: CompressionMethod,
    crc: u32,
}

/// A borrowed classic ZIP package with case-sensitive UTF-8 names.
///
/// Stored and raw DEFLATE files are admitted. Limits apply to the input,
/// each entry, total declared expanded size, name length and entry count.
/// Structural validation happens during indexing. Content is checked on read.
#[derive(Debug)]
pub struct PackageArchive<'a> {
    bytes: &'a [u8],
    entries: Cow<'a, BTreeMap<String, Entry>>,
}

/// An owned, `'static + Send + Sync` classic ZIP package backed by `Arc<[u8]>`.
///
/// Shares the exact same admission limits and integrity checks as [`PackageArchive`],
/// and can be borrowed as a [`PackageArchive`] in O(1) without cloning or re-parsing.
#[derive(Debug, Clone)]
pub struct OwnedPackageArchive {
    bytes: Arc<[u8]>,
    entries: Arc<BTreeMap<String, Entry>>,
}

impl OwnedPackageArchive {
    pub fn open(bytes: impl Into<Arc<[u8]>>) -> Result<Self, ArchiveError> {
        Self::open_with_limits(bytes, ArchiveLimits::default())
    }

    pub fn open_with_limits(
        bytes: impl Into<Arc<[u8]>>,
        limits: ArchiveLimits,
    ) -> Result<Self, ArchiveError> {
        let bytes: Arc<[u8]> = bytes.into();
        let entries = {
            let parsed = PackageArchive::open_with_limits(&bytes, limits)?;
            Arc::new(parsed.entries.into_owned())
        };
        Ok(Self { bytes, entries })
    }

    pub fn from_borrowed(archive: PackageArchive<'_>) -> Self {
        Self {
            bytes: Arc::from(archive.bytes),
            entries: Arc::new(archive.entries.into_owned()),
        }
    }

    pub fn as_archive(&self) -> PackageArchive<'_> {
        PackageArchive {
            bytes: &self.bytes,
            entries: Cow::Borrowed(&self.entries),
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_arc(&self) -> Arc<[u8]> {
        Arc::clone(&self.bytes)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries
            .keys()
            .map(String::as_str)
            .filter(|name| !name.ends_with('/'))
    }

    pub fn entry_size(&self, name: &str) -> Option<usize> {
        self.as_archive().entry_size(name)
    }

    pub fn read(&self, name: &str) -> Result<Option<Cow<'_, [u8]>>, ArchiveError> {
        self.as_archive().read(name)
    }

    pub fn read_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> Result<Option<Cow<'_, [u8]>>, ArchiveError> {
        self.as_archive().read_bounded(name, limit)
    }
}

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
            validate_extra_fields(header.extra_fields(), false)?;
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
            let entry_name = entry_name(path.as_bytes())?;
            let is_directory = match entry_name {
                EntryName::RootDirectory => true,
                EntryName::Path(name) => name.ends_with('/'),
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
            if local.file_path().as_bytes() != path.as_bytes()
                || !compatible_flags
                || local.compression_method() != method
                || (method == CompressionMethod::STORE && data.len() != expanded_size)
            {
                return Err(ArchiveError::Malformed);
            }
            let stored_and_aligned =
                method == CompressionMethod::STORE && data.start.is_multiple_of(4);
            validate_extra_fields(local.extra_fields(), stored_and_aligned)?;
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
            let end = if flags.has_data_descriptor() {
                if local_values
                    .into_iter()
                    .zip(central_values)
                    .any(|(local, central)| local != 0 && local != central)
                {
                    return Err(ArchiveError::Malformed);
                }
                let expected = [crc, data.len() as u32, expanded_size as u32];
                // Some old writers set bit 3 but filled the local header instead.
                // The coverage check below still requires the next record at data.end.
                descriptor_end(bytes, data.end, expected)
                    .or_else(|| (local_values == central_values).then_some(data.end))
                    .ok_or(ArchiveError::Malformed)?
            } else {
                if local_values != central_values {
                    return Err(ArchiveError::Malformed);
                }
                data.end
            };
            ranges.push(header.local_header_offset() as usize..end);
            if let EntryName::Path(name) = entry_name {
                let candidate = Entry {
                    data,
                    expanded_size,
                    method,
                    crc,
                };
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

        ranges.sort_unstable_by_key(|range| range.start);
        let covered_end = ranges.iter().try_fold(0, |offset, range| {
            (range.start == offset).then_some(range.end)
        });
        if ranges.len() != count || central_end != eocd || covered_end != Some(directory_start) {
            return Err(ArchiveError::Malformed);
        }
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
}

fn entry_name(path: &[u8]) -> Result<EntryName<'_>, ArchiveError> {
    if path.len() > MAX_NAME_BYTES {
        return Err(ArchiveError::LimitExceeded);
    }
    let raw = std::str::from_utf8(path).map_err(|_| ArchiveError::InvalidName)?;
    // Legacy J2ME JARs packaged with `jar cf out.jar .` often include a `./` root
    // directory marker or a leading `./` prefix on relative paths.
    if raw == "./" {
        return Ok(EntryName::RootDirectory);
    }
    let name = raw.strip_prefix("./").unwrap_or(raw);
    let components = name.strip_suffix('/').unwrap_or(name).split('/');
    if name.contains(['\\', '\0', ':'])
        || components
            .into_iter()
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(ArchiveError::InvalidName);
    }
    Ok(EntryName::Path(name))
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

fn validate_extra_fields(
    mut fields: ExtraFields<'_>,
    allow_legacy_padding: bool,
) -> Result<(), ArchiveError> {
    if fields.any(|(id, _)| id == ExtraFieldId::ZIP64) {
        return Err(ArchiveError::UnsupportedFormat);
    }
    let tail = fields.remaining_bytes();
    // Some legacy packages align stored data by padding the local header
    // after its complete extra fields.
    if tail.is_empty()
        || allow_legacy_padding && tail.len() < 4 && tail.iter().all(|&byte| byte == 0)
    {
        Ok(())
    } else {
        Err(ArchiveError::Malformed)
    }
}

fn descriptor_end(bytes: &[u8], start: usize, expected: [u32; 3]) -> Option<usize> {
    let matches = |body| {
        expected
            .iter()
            .enumerate()
            .all(|(index, word)| read_u32(bytes, body + index * 4) == Some(*word))
    };
    if read_u32(bytes, start) == Some(0x08074b50) && matches(start + 4) {
        Some(start + 16)
    } else {
        matches(start).then_some(start + 12)
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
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

#[cfg(test)]
mod tests {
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
}
