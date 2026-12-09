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

/// Upper bound on accepted guest `file://` URL byte length.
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

/// Validated, sandbox-safe logical path inside a [`VirtualFileSystem`].
///
/// Guarantees:
/// - `root` is non-empty and free of path separators, control bytes, or traversal tokens.
/// - Every segment in `segments` is non-empty, bounded to [`MAX_VFS_SEGMENT_BYTES`],
///   and free of `/`, `\`, `\0`, `:`, control characters, `.`, and `..`.
/// - `segments.len() <= MAX_VFS_DEPTH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfsPath {
    root: String,
    segments: Vec<String>,
    trailing_slash: bool,
}

impl VfsPath {
    /// Parses a JSR-75 `file://<host>/<root>/...` URL (escaped RFC 2396 or unescaped Unicode).
    pub fn parse_file_url(url: &str) -> Result<Self, VfsError> {
        if url.len() > MAX_VFS_URL_BYTES {
            return Err(VfsError::InvalidUrl);
        }
        let rest = strip_ascii_prefix_ignore_case(url, "file://").ok_or(VfsError::InvalidUrl)?;
        let slash = rest.find('/').ok_or(VfsError::InvalidUrl)?;
        let host = &rest[..slash];
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return Err(VfsError::InvalidUrl);
        }
        let raw_path = &rest[slash + 1..];
        let trailing_slash = raw_path.ends_with('/');
        let trimmed = raw_path.strip_suffix('/').unwrap_or(raw_path);
        if trimmed.is_empty() {
            return Err(VfsError::InvalidUrl);
        }
        let mut iter = trimmed.split('/');
        let raw_root = iter.next().ok_or(VfsError::InvalidUrl)?;
        let root = decode_url_component(raw_root)?;
        validate_root_name(&root)?;

        let mut segments = Vec::new();
        for raw_seg in iter {
            if segments.len() >= MAX_VFS_DEPTH {
                return Err(VfsError::InvalidUrl);
            }
            let decoded = decode_url_component(raw_seg)?;
            validate_segment(&decoded)?;
            segments.push(decoded);
        }
        Ok(Self {
            root,
            segments,
            trailing_slash,
        })
    }

    /// Constructs a validated root path (`file:///<root>/`).
    pub fn from_root(root: &str) -> Result<Self, VfsError> {
        validate_root_name(root)?;
        Ok(Self {
            root: root.to_owned(),
            segments: Vec::new(),
            trailing_slash: true,
        })
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn trailing_slash(&self) -> bool {
        self.trailing_slash
    }

    /// Returns a child path directly inside this directory path.
    pub fn child(&self, raw_name: &str, force_dir: bool) -> Result<Self, VfsError> {
        if self.segments.len() >= MAX_VFS_DEPTH {
            return Err(VfsError::InvalidName);
        }
        let has_slash = raw_name.ends_with('/');
        let stripped = raw_name.strip_suffix('/').unwrap_or(raw_name);
        let decoded = decode_url_component(stripped)?;
        validate_segment(&decoded)?;
        let mut segments = self.segments.clone();
        segments.push(decoded);
        Ok(Self {
            root: self.root.clone(),
            segments,
            trailing_slash: force_dir || has_slash,
        })
    }

    /// Returns the parent directory path, or `None` if already at the virtual root.
    pub fn parent(&self) -> Option<Self> {
        if self.segments.is_empty() {
            return None;
        }
        let mut segments = self.segments.clone();
        segments.pop();
        Some(Self {
            root: self.root.clone(),
            segments,
            trailing_slash: true,
        })
    }

    /// Returns the path with the final segment replaced (for `FileConnection.rename`).
    pub fn with_renamed_leaf(&self, raw_new_name: &str, is_dir: bool) -> Result<Self, VfsError> {
        if self.segments.is_empty() {
            return Err(VfsError::InvalidName);
        }
        let stripped = if is_dir {
            raw_new_name.strip_suffix('/').unwrap_or(raw_new_name)
        } else {
            raw_new_name
        };
        let decoded = decode_url_component(stripped)?;
        validate_segment(&decoded)?;
        let mut segments = self.segments.clone();
        if let Some(last) = segments.last_mut() {
            *last = decoded;
        }
        Ok(Self {
            root: self.root.clone(),
            segments,
            trailing_slash: is_dir,
        })
    }

    /// JSR-75 `FileConnection.getPath()`: unescaped parent path starting and ending with `/`.
    /// Concatenating `unescaped_path()` + `unescaped_name(is_dir)` yields the full path.
    pub fn unescaped_path(&self) -> String {
        if self.segments.is_empty() {
            return "/".to_owned();
        }
        let mut out = String::from("/");
        out.push_str(&self.root);
        out.push('/');
        for seg in &self.segments[..self.segments.len() - 1] {
            out.push_str(seg);
            out.push('/');
        }
        out
    }

    /// JSR-75 `FileConnection.getName()`: unescaped leaf name, with trailing `/` for directories.
    pub fn unescaped_name(&self, is_dir: bool) -> String {
        match self.segments.last() {
            Some(last) => {
                if is_dir {
                    let mut out = String::with_capacity(last.len() + 1);
                    out.push_str(last);
                    out.push('/');
                    out
                } else {
                    last.clone()
                }
            }
            None => {
                let mut out = String::with_capacity(self.root.len() + 1);
                out.push_str(&self.root);
                out.push('/');
                out
            }
        }
    }

    /// JSR-75 `FileConnection.getURL()`: RFC 2396 escaped ASCII URL.
    pub fn escaped_url(&self, is_dir: bool) -> String {
        let mut out = String::from("file:///");
        push_rfc2396_segment(&mut out, &self.root);
        if self.segments.is_empty() {
            out.push('/');
            return out;
        }
        for seg in &self.segments {
            out.push('/');
            push_rfc2396_segment(&mut out, seg);
        }
        if is_dir {
            out.push('/');
        }
        out
    }
}

/// Validates a virtual root name (non-empty, safe single segment).
pub fn validate_root_name(name: &str) -> Result<(), VfsError> {
    if name.is_empty() || name.len() > MAX_VFS_SEGMENT_BYTES || name == "." || name == ".." {
        return Err(VfsError::InvalidName);
    }
    for byte in name.bytes() {
        if byte <= 0x1F || byte == 0x7F || byte == b'/' || byte == b'\\' {
            return Err(VfsError::InvalidName);
        }
    }
    Ok(())
}

/// Validates a single child file or directory segment (strictly fail-closed).
pub fn validate_segment(name: &str) -> Result<(), VfsError> {
    if name.is_empty() || name.len() > MAX_VFS_SEGMENT_BYTES || name == "." || name == ".." {
        return Err(VfsError::InvalidName);
    }
    for byte in name.bytes() {
        if byte <= 0x1F || byte == 0x7F || matches!(byte, b'/' | b'\\' | b':') {
            return Err(VfsError::InvalidName);
        }
    }
    Ok(())
}

/// Iterative `*`-only wildcard matcher per JSR-75 `FileConnection.list(filter, includeHidden)`.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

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

fn strip_ascii_prefix_ignore_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_url_component(input: &str) -> Result<String, VfsError> {
    if !input.contains('%') {
        return Ok(input.to_owned());
    }
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    out.try_reserve(bytes.len())
        .map_err(|_| VfsError::AllocationFailed)?;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                return Err(VfsError::InvalidUrl);
            };
            let (Some(hi), Some(lo)) = (hex_nibble(hi), hex_nibble(lo)) else {
                return Err(VfsError::InvalidUrl);
            };
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| VfsError::InvalidUrl)
}

fn push_rfc2396_segment(out: &mut String, segment: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in segment.as_bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_'
                    | b'.'
                    | b'!'
                    | b'~'
                    | b'*'
                    | b'\''
                    | b'('
                    | b')'
                    | b':'
                    | b'@'
                    | b'&'
                    | b'='
                    | b'+'
                    | b'$'
                    | b','
            );
        if unescaped {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[(byte >> 4) as usize]));
            out.push(char::from(HEX[(byte & 0x0F) as usize]));
        }
    }
}
