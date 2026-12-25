// SPDX-License-Identifier: MPL-2.0
//! Pure-Rust, deterministic, quota-enforced in-memory [`VirtualFileSystem`].
//!
//! Zero `std::fs`, zero OS handles, and deterministic `BTreeMap` ordering make
//! [`MemoryVfs`] safe and identical across Desktop, Android, iOS, Libretro, and
//! Web/WASM, with optional CRC-32-verified binary `export_bytes`/`import_bytes`.

use std::collections::BTreeMap;

use super::{
    validate_root_name, VfsAccess, VfsAttributePatch, VfsDirEntry, VfsEntryKind, VfsError,
    VfsLimits, VfsMetadata, VfsPath, VfsRoot, VfsVolumeStats, VirtualFileSystem,
    DEFAULT_ROOT_QUOTA_BYTES,
};

#[derive(Debug, Clone)]
pub(super) enum NodePayload {
    File(Vec<u8>),
    Directory,
}

#[derive(Debug, Clone)]
pub(super) struct MemoryNode {
    pub(super) payload: NodePayload,
    pub(super) readable: bool,
    pub(super) writable: bool,
    pub(super) hidden: bool,
    pub(super) last_modified_millis: i64,
}

impl MemoryNode {
    fn metadata(&self) -> VfsMetadata {
        match &self.payload {
            NodePayload::File(bytes) => VfsMetadata {
                kind: VfsEntryKind::File,
                size: bytes.len() as u64,
                readable: self.readable,
                writable: self.writable,
                hidden: self.hidden,
                last_modified_millis: self.last_modified_millis,
            },
            NodePayload::Directory => VfsMetadata {
                kind: VfsEntryKind::Directory,
                size: 0,
                readable: self.readable,
                writable: self.writable,
                hidden: self.hidden,
                last_modified_millis: self.last_modified_millis,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct MemoryRoot {
    pub(super) name: String,
    pub(super) access: VfsAccess,
    pub(super) quota_bytes: u64,
    pub(super) used_bytes: u64,
    pub(super) last_modified_millis: i64,
    pub(super) nodes: BTreeMap<Vec<String>, MemoryNode>,
}

impl MemoryRoot {
    pub(super) fn new(name: String, access: VfsAccess, quota_bytes: u64) -> Self {
        Self {
            name,
            access,
            quota_bytes,
            used_bytes: 0,
            last_modified_millis: 0,
            nodes: BTreeMap::new(),
        }
    }

    fn metadata(&self) -> VfsMetadata {
        VfsMetadata {
            kind: VfsEntryKind::Directory,
            size: 0,
            readable: self.access.can_read(),
            writable: self.access.can_write(),
            hidden: false,
            last_modified_millis: self.last_modified_millis,
        }
    }

    fn direct_children_count(&self, parent: &[String]) -> usize {
        self.nodes
            .keys()
            .filter(|k| k.len() == parent.len() + 1 && k[..parent.len()] == *parent)
            .count()
    }
}

/// Deterministic, quota-enforced in-memory [`VirtualFileSystem`].
#[derive(Debug, Clone)]
pub struct MemoryVfs {
    pub(super) limits: VfsLimits,
    pub(super) roots: BTreeMap<String, MemoryRoot>,
    pub(super) dir_properties: BTreeMap<String, String>,
}

impl Default for MemoryVfs {
    fn default() -> Self {
        Self::new(VfsLimits::default())
    }
}

impl MemoryVfs {
    /// Creates an empty virtual filesystem with no mounted roots.
    pub fn new(limits: VfsLimits) -> Self {
        Self {
            limits,
            roots: BTreeMap::new(),
            dir_properties: BTreeMap::new(),
        }
    }

    /// Creates a VFS with a single mounted root (e.g. `"root1"`).
    pub fn with_root(
        name: impl Into<String>,
        access: VfsAccess,
        quota_bytes: u64,
    ) -> Result<Self, VfsError> {
        let mut vfs = Self::default();
        vfs.add_root(name, access, quota_bytes)?;
        Ok(vfs)
    }

    /// Standard phone layout (`c/` internal + `e/` memorycard) with JSR-75 `fileconn.dir.*`.
    /// Suitable for Nokia, Sony Ericsson, and Siemens device profiles.
    pub fn standard_phone_layout(quota_bytes: u64) -> Self {
        let quota = quota_bytes.max(64 * 1024);
        let mut vfs = Self::default();
        let _ = vfs.add_root("c", VfsAccess::ReadWrite, quota);
        let _ = vfs.add_root("e", VfsAccess::ReadWrite, quota);
        vfs.seed_standard_dirs("c", Some("e"));
        vfs
    }

    /// Standard generic JSR-75 layout (`root1/`) with JSR-75 `fileconn.dir.*`.
    pub fn standard_generic_layout(quota_bytes: u64) -> Self {
        let quota = quota_bytes.max(64 * 1024);
        let mut vfs = Self::default();
        let _ = vfs.add_root("root1", VfsAccess::ReadWrite, quota);
        vfs.seed_standard_dirs("root1", None);
        vfs
    }

    /// Standard generic layout with [`DEFAULT_ROOT_QUOTA_BYTES`].
    pub fn standard_default() -> Self {
        Self::standard_generic_layout(DEFAULT_ROOT_QUOTA_BYTES)
    }

    /// Mounts a new virtual root.
    pub fn add_root(
        &mut self,
        name: impl Into<String>,
        access: VfsAccess,
        quota_bytes: u64,
    ) -> Result<(), VfsError> {
        let name = name.into();
        validate_root_name(&name)?;
        if self.roots.contains_key(&name) {
            return Err(VfsError::AlreadyExists);
        }
        self.roots
            .insert(name.clone(), MemoryRoot::new(name, access, quota_bytes));
        Ok(())
    }

    /// Sets or overrides a JSR-75 `fileconn.dir.*` property.
    pub fn set_directory_property(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.dir_properties.insert(key.into(), value.into());
    }

    /// Pre-populates standard JSR-75 subdirectories and `fileconn.dir.*` properties.
    fn seed_standard_dirs(&mut self, primary: &str, card: Option<&str>) {
        let subdirs = [
            ("photos", "Photos", "Photos"),
            ("videos", "Videos", "Videos"),
            ("graphics", "Graphics", "Graphics"),
            ("tones", "Tones", "Tones"),
            ("music", "Music", "Music"),
            ("recordings", "Recordings", "Recordings"),
            ("private", "private", "Private"),
        ];
        if let Ok(root_path) = VfsPath::from_root(primary) {
            for (prop, dir_name, label) in subdirs {
                if let Ok(child) = root_path.child(dir_name, true) {
                    let _ = self.mkdir(&child, 0);
                    self.set_directory_property(
                        format!("fileconn.dir.{prop}"),
                        child.escaped_url(true),
                    );
                    self.set_directory_property(format!("fileconn.dir.{prop}.name"), label);
                }
            }
        }
        if let Some(card_root) = card {
            if let Ok(card_path) = VfsPath::from_root(card_root) {
                self.set_directory_property("fileconn.dir.memorycard", card_path.escaped_url(true));
                self.set_directory_property("fileconn.dir.memorycard.name", "Memory Card");
            }
        }
    }

    fn resolve_root_key(&self, requested: &str) -> Option<String> {
        if self.roots.contains_key(requested) {
            return Some(requested.to_owned());
        }
        self.roots
            .keys()
            .find(|k| k.eq_ignore_ascii_case(requested))
            .cloned()
    }

    fn root_ref(&self, requested: &str) -> Result<&MemoryRoot, VfsError> {
        let key = self.resolve_root_key(requested).ok_or(VfsError::NotFound)?;
        self.roots.get(&key).ok_or(VfsError::NotFound)
    }

    fn root_mut(&mut self, requested: &str) -> Result<&mut MemoryRoot, VfsError> {
        let key = self.resolve_root_key(requested).ok_or(VfsError::NotFound)?;
        self.roots.get_mut(&key).ok_or(VfsError::NotFound)
    }
}

impl VirtualFileSystem for MemoryVfs {
    fn roots(&self) -> Vec<VfsRoot> {
        self.roots
            .values()
            .filter(|root| root.access != VfsAccess::Denied)
            .map(|root| VfsRoot {
                name: root.name.clone(),
                access: root.access,
                quota_bytes: root.quota_bytes,
            })
            .collect()
    }

    fn permission(&self, root: &str) -> VfsAccess {
        self.root_ref(root).map_or(VfsAccess::Denied, |r| r.access)
    }

    fn volume_stats(&self, root: &str) -> Result<VfsVolumeStats, VfsError> {
        let root = self.root_ref(root)?;
        if !root.access.can_read() {
            return Err(VfsError::PermissionDenied);
        }
        Ok(VfsVolumeStats {
            total_bytes: root.quota_bytes,
            used_bytes: root.used_bytes,
            available_bytes: root.quota_bytes.saturating_sub(root.used_bytes),
        })
    }

    fn stat(&self, path: &VfsPath) -> Result<Option<VfsMetadata>, VfsError> {
        let root = self.root_ref(path.root())?;
        if !root.access.can_read() {
            return Err(VfsError::PermissionDenied);
        }
        if path.is_root() {
            return Ok(Some(root.metadata()));
        }
        Ok(root.nodes.get(path.segments()).map(MemoryNode::metadata))
    }

    fn list(&self, dir: &VfsPath) -> Result<Vec<VfsDirEntry>, VfsError> {
        let root = self.root_ref(dir.root())?;
        if !root.access.can_read() {
            return Err(VfsError::PermissionDenied);
        }
        if !dir.is_root() {
            match root.nodes.get(dir.segments()) {
                Some(node) if matches!(node.payload, NodePayload::Directory) => {}
                Some(_) => return Err(VfsError::NotDirectory),
                None => return Err(VfsError::NotFound),
            }
        }
        let prefix = dir.segments();
        let target_len = prefix.len() + 1;
        let mut out = Vec::new();
        for (key, node) in &root.nodes {
            if key.len() == target_len && key[..prefix.len()] == *prefix {
                if let Some(name) = key.last() {
                    out.push(VfsDirEntry {
                        name: name.clone(),
                        is_dir: matches!(node.payload, NodePayload::Directory),
                        hidden: node.hidden,
                    });
                }
            }
        }
        Ok(out)
    }

    fn create_file(&mut self, path: &VfsPath, now_millis: i64) -> Result<(), VfsError> {
        if path.is_root() || path.trailing_slash() {
            return Err(VfsError::IsDirectory);
        }
        let limits = self.limits;
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        if root.nodes.contains_key(path.segments()) {
            return Err(VfsError::AlreadyExists);
        }
        let parent = &path.segments()[..path.segments().len() - 1];
        if !parent.is_empty() {
            match root.nodes.get(parent) {
                Some(node) if matches!(node.payload, NodePayload::Directory) => {}
                Some(_) => return Err(VfsError::NotDirectory),
                None => return Err(VfsError::NotFound),
            }
        }
        if root.nodes.len() >= limits.max_total_entries
            || root.direct_children_count(parent) >= limits.max_dir_entries
        {
            return Err(VfsError::QuotaExceeded);
        }
        root.nodes.insert(
            path.segments().to_vec(),
            MemoryNode {
                payload: NodePayload::File(Vec::new()),
                readable: true,
                writable: true,
                hidden: false,
                last_modified_millis: now_millis,
            },
        );
        Ok(())
    }

    fn mkdir(&mut self, path: &VfsPath, now_millis: i64) -> Result<(), VfsError> {
        if path.is_root() {
            return Err(VfsError::AlreadyExists);
        }
        let limits = self.limits;
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        if root.nodes.contains_key(path.segments()) {
            return Err(VfsError::AlreadyExists);
        }
        let parent = &path.segments()[..path.segments().len() - 1];
        if !parent.is_empty() {
            match root.nodes.get(parent) {
                Some(node) if matches!(node.payload, NodePayload::Directory) => {}
                Some(_) => return Err(VfsError::NotDirectory),
                None => return Err(VfsError::NotFound),
            }
        }
        if root.nodes.len() >= limits.max_total_entries
            || root.direct_children_count(parent) >= limits.max_dir_entries
        {
            return Err(VfsError::QuotaExceeded);
        }
        root.nodes.insert(
            path.segments().to_vec(),
            MemoryNode {
                payload: NodePayload::Directory,
                readable: true,
                writable: true,
                hidden: false,
                last_modified_millis: now_millis,
            },
        );
        Ok(())
    }

    fn delete(&mut self, path: &VfsPath) -> Result<(), VfsError> {
        if path.is_root() {
            return Err(VfsError::PermissionDenied);
        }
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        let Some(node) = root.nodes.get(path.segments()) else {
            return Err(VfsError::NotFound);
        };
        if matches!(node.payload, NodePayload::Directory) {
            let prefix = path.segments();
            let has_child = root
                .nodes
                .keys()
                .any(|k| k.len() > prefix.len() && k[..prefix.len()] == *prefix);
            if has_child {
                return Err(VfsError::DirectoryNotEmpty);
            }
        }
        if let Some(removed) = root.nodes.remove(path.segments()) {
            if let NodePayload::File(bytes) = removed.payload {
                root.used_bytes = root.used_bytes.saturating_sub(bytes.len() as u64);
            }
        }
        Ok(())
    }

    fn rename(&mut self, from: &VfsPath, to: &VfsPath) -> Result<(), VfsError> {
        if from.is_root() || to.is_root() {
            return Err(VfsError::PermissionDenied);
        }
        if !from.root().eq_ignore_ascii_case(to.root())
            || from.segments()[..from.segments().len() - 1]
                != to.segments()[..to.segments().len() - 1]
        {
            return Err(VfsError::InvalidName);
        }
        let root = self.root_mut(from.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        if !root.nodes.contains_key(from.segments()) {
            return Err(VfsError::NotFound);
        }
        if from.segments() == to.segments() {
            return Ok(());
        }
        if root.nodes.contains_key(to.segments()) {
            return Err(VfsError::AlreadyExists);
        }
        let from_prefix = from.segments().to_vec();
        let to_prefix = to.segments().to_vec();
        let matching_keys: Vec<Vec<String>> = root
            .nodes
            .keys()
            .filter(|k| k.len() >= from_prefix.len() && k[..from_prefix.len()] == from_prefix[..])
            .cloned()
            .collect();
        let mut moved = Vec::with_capacity(matching_keys.len());
        for old_key in matching_keys {
            if let Some(node) = root.nodes.remove(&old_key) {
                let mut new_key = to_prefix.clone();
                new_key.extend_from_slice(&old_key[from_prefix.len()..]);
                moved.push((new_key, node));
            }
        }
        for (new_key, node) in moved {
            root.nodes.insert(new_key, node);
        }
        Ok(())
    }

    fn truncate(&mut self, path: &VfsPath, new_len: u64, now_millis: i64) -> Result<(), VfsError> {
        if path.is_root() {
            return Err(VfsError::IsDirectory);
        }
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        let Some(node) = root.nodes.get_mut(path.segments()) else {
            return Err(VfsError::NotFound);
        };
        if !node.writable {
            return Err(VfsError::PermissionDenied);
        }
        let NodePayload::File(bytes) = &mut node.payload else {
            return Err(VfsError::IsDirectory);
        };
        let target = usize::try_from(new_len).unwrap_or(usize::MAX);
        if target < bytes.len() {
            let reclaimed = (bytes.len() - target) as u64;
            bytes.truncate(target);
            root.used_bytes = root.used_bytes.saturating_sub(reclaimed);
            node.last_modified_millis = now_millis;
        }
        Ok(())
    }

    fn set_attributes(&mut self, path: &VfsPath, attrs: VfsAttributePatch) -> Result<(), VfsError> {
        if path.is_root() {
            return Err(VfsError::PermissionDenied);
        }
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        let Some(node) = root.nodes.get_mut(path.segments()) else {
            return Err(VfsError::NotFound);
        };
        if let Some(r) = attrs.readable {
            node.readable = r;
        }
        if let Some(w) = attrs.writable {
            node.writable = w;
        }
        if let Some(h) = attrs.hidden {
            node.hidden = h;
        }
        Ok(())
    }

    fn read_at(&self, path: &VfsPath, offset: u64, dst: &mut [u8]) -> Result<usize, VfsError> {
        if path.is_root() {
            return Err(VfsError::IsDirectory);
        }
        let root = self.root_ref(path.root())?;
        if !root.access.can_read() {
            return Err(VfsError::PermissionDenied);
        }
        let Some(node) = root.nodes.get(path.segments()) else {
            return Err(VfsError::NotFound);
        };
        if !node.readable {
            return Err(VfsError::PermissionDenied);
        }
        let NodePayload::File(bytes) = &node.payload else {
            return Err(VfsError::IsDirectory);
        };
        let Ok(start) = usize::try_from(offset) else {
            return Ok(0);
        };
        if start >= bytes.len() || dst.is_empty() {
            return Ok(0);
        }
        let count = (bytes.len() - start).min(dst.len());
        dst[..count].copy_from_slice(&bytes[start..start + count]);
        Ok(count)
    }

    fn write_at(
        &mut self,
        path: &VfsPath,
        offset: u64,
        src: &[u8],
        now_millis: i64,
    ) -> Result<usize, VfsError> {
        if path.is_root() {
            return Err(VfsError::IsDirectory);
        }
        let max_file = self.limits.max_file_bytes;
        let root = self.root_mut(path.root())?;
        if !root.access.can_write() {
            return Err(VfsError::PermissionDenied);
        }
        let Some(node) = root.nodes.get_mut(path.segments()) else {
            return Err(VfsError::NotFound);
        };
        if !node.writable {
            return Err(VfsError::PermissionDenied);
        }
        let NodePayload::File(bytes) = &mut node.payload else {
            return Err(VfsError::IsDirectory);
        };
        if src.is_empty() {
            return Ok(0);
        }
        // Per JSR-75 openOutputStream(long): offsets past EOF clamp to current EOF (append).
        let clamped_offset = offset.min(bytes.len() as u64) as usize;
        let end = clamped_offset
            .checked_add(src.len())
            .ok_or(VfsError::QuotaExceeded)?;
        if (end as u64) > max_file {
            return Err(VfsError::QuotaExceeded);
        }
        let growth = end.saturating_sub(bytes.len()) as u64;
        if root.used_bytes.saturating_add(growth) > root.quota_bytes {
            return Err(VfsError::QuotaExceeded);
        }
        if end > bytes.len() {
            bytes
                .try_reserve(end - bytes.len())
                .map_err(|_| VfsError::AllocationFailed)?;
            bytes.resize(end, 0);
        }
        bytes[clamped_offset..end].copy_from_slice(src);
        root.used_bytes = root.used_bytes.saturating_add(growth);
        node.last_modified_millis = now_millis;
        Ok(src.len())
    }

    fn directory_properties(&self) -> Vec<(String, String)> {
        self.dir_properties
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::wildcard_match;

    #[test]
    fn rejects_traversal_remote_host_and_unsafe_urls() {
        for bad in [
            "",
            "http://example.com/a",
            "file://evil.host/c/file.txt",
            "file:///",
            "file:///c/../secret.txt",
            "file:///c/%2e%2e/secret.txt",
            "file:///c/./file.txt",
            "file:///c//file.txt",
            "file:///c/sub\\file.txt",
            "file:///c/file%00.txt",
            "file:///c/ads:stream",
            "file:///c/%ZZ",
            "file:///c/%FF",
        ] {
            assert!(VfsPath::parse_file_url(bad).is_err(), "must reject {bad:?}");
        }
    }

    #[test]
    fn parses_escaped_and_unescaped_urls_and_formats_jsr75_components() {
        let p = VfsPath::parse_file_url("file://localhost/c/My%20Saves/slot%201.dat").unwrap();
        assert_eq!(p.root(), "c");
        assert_eq!(p.segments(), &["My Saves", "slot 1.dat"]);
        assert_eq!(p.unescaped_path(), "/c/My Saves/");
        assert_eq!(p.unescaped_name(false), "slot 1.dat");
        assert_eq!(p.escaped_url(false), "file:///c/My%20Saves/slot%201.dat");

        let root = VfsPath::parse_file_url("file:///c/").unwrap();
        assert!(root.is_root());
        assert_eq!(root.unescaped_path(), "/");
        assert_eq!(root.unescaped_name(true), "c/");
        assert_eq!(root.escaped_url(true), "file:///c/");
        assert!(root.parent().is_none());

        let unicode = VfsPath::parse_file_url("file:///c/café/data.bin").unwrap();
        assert_eq!(unicode.unescaped_path(), "/c/café/");
        assert_eq!(unicode.escaped_url(false), "file:///c/caf%C3%A9/data.bin");
    }

    #[test]
    fn wildcard_matching_handles_multiple_stars() {
        assert!(wildcard_match("*", "anything.txt"));
        assert!(wildcard_match("*.dat", "save1.dat"));
        assert!(!wildcard_match("*.dat", "save1.txt"));
        assert!(wildcard_match("a*b*c", "axxxbyyyc"));
        assert!(!wildcard_match("a*b*c", "axxxbyyy"));
        assert!(wildcard_match("exact", "exact"));
        assert!(!wildcard_match("exact", "exact2"));
    }

    #[test]
    fn memory_vfs_enforces_quotas_permissions_and_in_place_writes() {
        let mut vfs = MemoryVfs::new(VfsLimits {
            max_file_bytes: 16,
            max_dir_entries: 4,
            max_total_entries: 8,
        });
        vfs.add_root("c", VfsAccess::ReadWrite, 20).unwrap();
        vfs.add_root("ro", VfsAccess::ReadOnly, 20).unwrap();

        let ro_file = VfsPath::parse_file_url("file:///ro/a.txt").unwrap();
        assert_eq!(
            vfs.create_file(&ro_file, 100),
            Err(VfsError::PermissionDenied)
        );

        let file = VfsPath::parse_file_url("file:///c/save.bin").unwrap();
        vfs.create_file(&file, 1_000).unwrap();
        assert_eq!(vfs.write_at(&file, 0, b"0123456789", 2_000), Ok(10));
        // In-place overwrite at offset 3 does NOT truncate tail
        assert_eq!(vfs.write_at(&file, 3, b"ABC", 3_000), Ok(3));
        // Offset past EOF appends cleanly
        assert_eq!(vfs.write_at(&file, 999, b"!", 4_000), Ok(1));
        let mut buf = [0u8; 16];
        let n = vfs.read_at(&file, 0, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"012ABC6789!");

        // Exceeding single-file cap rejected without mutating file
        assert_eq!(
            vfs.write_at(&file, 11, b"123456", 5_000),
            Err(VfsError::QuotaExceeded)
        );
        // Truncate reclaims quota
        vfs.truncate(&file, 4, 6_000).unwrap();
        assert_eq!(vfs.volume_stats("c").unwrap().used_bytes, 4);
        assert_eq!(vfs.volume_stats("c").unwrap().available_bytes, 16);
    }

    #[test]
    fn memory_vfs_binary_export_import_roundtrip_and_corruption_rejection() {
        let mut vfs = MemoryVfs::standard_phone_layout(1024 * 1024);
        let file = VfsPath::parse_file_url("file:///c/Photos/pic.png").unwrap();
        vfs.create_file(&file, 12345).unwrap();
        vfs.write_at(&file, 0, b"PNGDATA", 67890).unwrap();
        vfs.set_attributes(
            &file,
            VfsAttributePatch {
                hidden: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        let mut blob = vfs.export_bytes().unwrap();
        let restored = MemoryVfs::import_bytes(&blob).unwrap();
        let meta = restored.stat(&file).unwrap().unwrap();
        assert!(meta.hidden);
        assert_eq!(meta.size, 7);
        assert_eq!(meta.last_modified_millis, 67890);
        let mut buf = [0u8; 7];
        assert_eq!(restored.read_at(&file, 0, &mut buf).unwrap(), 7);
        assert_eq!(&buf, b"PNGDATA");

        // Flip a bit -> CRC must reject
        blob[12] ^= 0x01;
        assert_eq!(
            MemoryVfs::import_bytes(&blob).unwrap_err(),
            VfsError::CorruptImage
        );

        // Orphan child without parent directory must be rejected even with valid CRC.
        let mut orphan = MemoryVfs::new(VfsLimits::default());
        orphan.add_root("c", VfsAccess::ReadWrite, 1024).unwrap();
        let root = orphan.roots.get_mut("c").unwrap();
        root.nodes.insert(
            vec!["MissingDir".to_owned(), "file.txt".to_owned()],
            MemoryNode {
                payload: NodePayload::File(b"hi".to_vec()),
                readable: true,
                writable: true,
                hidden: false,
                last_modified_millis: 0,
            },
        );
        let orphan_blob = orphan.export_bytes().unwrap();
        assert_eq!(
            MemoryVfs::import_bytes(&orphan_blob).unwrap_err(),
            VfsError::CorruptImage
        );
    }
}
