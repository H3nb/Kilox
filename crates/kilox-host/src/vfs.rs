// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral virtual filesystem contracts for sandboxed JSR-75 `FileConnection`.
//!
//! Core VM crates never touch OS paths or `std::fs`. Guest `file://` URLs are
//! validated into logical [`VfsPath`] values here and executed against an
//! explicitly attached [`VirtualFileSystem`] adapter (such as [`MemoryVfs`] or
//! a frontend-supplied storage backend).

mod image;
mod memory;

use std::fmt;

pub use memory::MemoryVfs;

mod path;

pub use path::{validate_root_name, validate_segment, wildcard_match, VfsPath};
pub const MAX_VFS_URL_BYTES: usize = 4_096;
/// Maximum directory depth below a virtual root.
pub const MAX_VFS_DEPTH: usize = 64;
/// Maximum UTF-8 byte length of a single path component.
pub const MAX_VFS_SEGMENT_BYTES: usize = 255;
/// Default per-root virtual volume quota (32 MiB).
pub const DEFAULT_ROOT_QUOTA_BYTES: u64 = 32 * 1024 * 1024;
/// Default maximum single-file byte length (16 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Default maximum direct children inside one directory.
pub const DEFAULT_MAX_DIR_ENTRIES: usize = 1_024;
/// Default maximum total files and directories per root.
pub const DEFAULT_MAX_TOTAL_ENTRIES: usize = 4_096;
/// Maximum simultaneous open `FileConnection` instances per session.
pub const MAX_VFS_OPEN_CONNECTIONS: usize = 32;

/// Host access policy granted to a virtual filesystem root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VfsAccess {
    Denied,
    ReadOnly,
    ReadWrite,
}

impl VfsAccess {
    pub const fn can_read(self) -> bool {
        matches!(self, Self::ReadOnly | Self::ReadWrite)
    }

    pub const fn can_write(self) -> bool {
        matches!(self, Self::ReadWrite)
    }
}

/// Kind of entry stored inside a virtual filesystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VfsEntryKind {
    File,
    Directory,
}

/// Description of one mounted virtual root (without trailing slash).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfsRoot {
    pub name: String,
    pub access: VfsAccess,
    pub quota_bytes: u64,
}

/// Metadata reported for an existing virtual file or directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsMetadata {
    pub kind: VfsEntryKind,
    pub size: u64,
    pub readable: bool,
    pub writable: bool,
    pub hidden: bool,
    pub last_modified_millis: i64,
}

/// Single child entry returned by [`VirtualFileSystem::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfsDirEntry {
    pub name: String,
    pub is_dir: bool,
    pub hidden: bool,
}

/// Volume capacity statistics for a virtual root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsVolumeStats {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
}

/// Optional attribute updates passed to [`VirtualFileSystem::set_attributes`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VfsAttributePatch {
    pub readable: Option<bool>,
    pub writable: Option<bool>,
    pub hidden: Option<bool>,
}

/// Resource bounds enforced by [`MemoryVfs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct VfsLimits {
    pub max_file_bytes: u64,
    pub max_dir_entries: usize,
    pub max_total_entries: usize,
}

impl Default for VfsLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_dir_entries: DEFAULT_MAX_DIR_ENTRIES,
            max_total_entries: DEFAULT_MAX_TOTAL_ENTRIES,
        }
    }
}

/// Typed failures returned by [`VfsPath`] parsing and [`VirtualFileSystem`] backends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum VfsError {
    InvalidUrl,
    InvalidName,
    PermissionDenied,
    NotFound,
    AlreadyExists,
    IsDirectory,
    NotDirectory,
    DirectoryNotEmpty,
    QuotaExceeded,
    CorruptImage,
    Io(String),
    AllocationFailed,
}

impl fmt::Display for VfsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => f.write_str("invalid JSR-75 file URL"),
            Self::InvalidName => f.write_str("invalid virtual file or directory name"),
            Self::PermissionDenied => f.write_str("virtual filesystem access denied"),
            Self::NotFound => f.write_str("virtual file or directory not found"),
            Self::AlreadyExists => f.write_str("virtual file or directory already exists"),
            Self::IsDirectory => f.write_str("target is a directory"),
            Self::NotDirectory => f.write_str("target is not a directory"),
            Self::DirectoryNotEmpty => f.write_str("directory is not empty"),
            Self::QuotaExceeded => f.write_str("virtual filesystem quota exceeded"),
            Self::CorruptImage => f.write_str("corrupt virtual filesystem image"),
            Self::Io(message) => write!(f, "virtual filesystem I/O error: {message}"),
            Self::AllocationFailed => f.write_str("virtual filesystem allocation failed"),
        }
    }
}

impl std::error::Error for VfsError {}

/// Explicit host-provided virtual filesystem backend for JSR-75 `FileConnection`.
///
/// Operations are positional and stateless at the VM boundary so no raw OS file
/// handles live inside the VM heap and save/load state remains deterministic.
pub trait VirtualFileSystem: Send {
    /// Mounted virtual roots visible via `FileSystemRegistry.listRoots()`.
    fn roots(&self) -> Vec<VfsRoot>;

    /// Access policy for `root` (or `VfsAccess::Denied` if unmounted).
    fn permission(&self, root: &str) -> VfsAccess;

    /// Capacity statistics for `root` (used by `totalSize`/`usedSize`/`availableSize`).
    fn volume_stats(&self, root: &str) -> Result<VfsVolumeStats, VfsError>;

    /// Returns metadata for `path`, or `Ok(None)` if it does not exist.
    fn stat(&self, path: &VfsPath) -> Result<Option<VfsMetadata>, VfsError>;

    /// Returns deterministic, sorted children directly inside directory `dir`.
    fn list(&self, dir: &VfsPath) -> Result<Vec<VfsDirEntry>, VfsError>;

    /// Creates a new zero-length regular file. Parent directory must exist.
    fn create_file(&mut self, path: &VfsPath, now_millis: i64) -> Result<(), VfsError>;

    /// Creates a new empty directory. Parent directory must exist.
    fn mkdir(&mut self, path: &VfsPath, now_millis: i64) -> Result<(), VfsError>;

    /// Deletes an existing file or empty directory.
    fn delete(&mut self, path: &VfsPath) -> Result<(), VfsError>;

    /// Renames an existing file or directory within the same parent directory.
    fn rename(&mut self, from: &VfsPath, to: &VfsPath) -> Result<(), VfsError>;

    /// Truncates an existing file to `new_len` bytes (no-op if `new_len >= size`).
    fn truncate(&mut self, path: &VfsPath, new_len: u64, now_millis: i64) -> Result<(), VfsError>;

    /// Updates readable/writable/hidden flags on an existing entry.
    fn set_attributes(&mut self, path: &VfsPath, attrs: VfsAttributePatch) -> Result<(), VfsError>;

    /// Reads up to `dst.len()` bytes starting at `offset`. Returns `0` at EOF.
    fn read_at(&self, path: &VfsPath, offset: u64, dst: &mut [u8]) -> Result<usize, VfsError>;

    /// Writes `src` bytes starting at `offset`, extending the file if past EOF.
    fn write_at(
        &mut self,
        path: &VfsPath,
        offset: u64,
        src: &[u8],
        now_millis: i64,
    ) -> Result<usize, VfsError>;

    /// Flushes durable writes for `path` when guest streams call `flush()`/`close()`.
    fn sync(&mut self, _path: &VfsPath) -> Result<(), VfsError> {
        Ok(())
    }

    /// Optional JSR-75 `fileconn.dir.*` system properties advertised by this VFS.
    fn directory_properties(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}
