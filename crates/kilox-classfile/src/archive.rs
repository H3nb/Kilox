// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, in-memory access to the ZIP container of an application package.

mod manifest;
mod validate;
pub use manifest::{ManifestError, ManifestMain};
use rawzip::CompressionMethod;
#[cfg(test)]
use rawzip::ZipArchive;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

mod zip;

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
/// Structural validation happens during indexing. Content is checked on read
/// and also at admission for DEFLATE entries missing both local values and descriptor.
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

#[cfg(test)]
mod tests;
