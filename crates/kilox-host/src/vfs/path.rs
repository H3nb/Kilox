// SPDX-License-Identifier: GPL-3.0-only
use super::{VfsError, MAX_VFS_DEPTH, MAX_VFS_SEGMENT_BYTES, MAX_VFS_URL_BYTES};

/// Validated, sandbox-safe logical path inside a [`VirtualFileSystem`](crate::vfs::VirtualFileSystem).
///
/// Guarantees:
/// - `root` is non-empty and free of path separators, control bytes, or traversal tokens.
/// - Every segment in `segments` is non-empty, bounded to [`MAX_VFS_SEGMENT_BYTES`],
///   and free of `/`, `\`, `\0`, `:`, control characters, `.`, and `..`.
/// - `segments.len() <= MAX_VFS_DEPTH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfsPath {
    pub(super) root: String,
    pub(super) segments: Vec<String>,
    pub(super) trailing_slash: bool,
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
