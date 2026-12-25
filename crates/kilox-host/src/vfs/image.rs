// SPDX-License-Identifier: MPL-2.0
//! Deterministic, CRC-32-verified binary image codec for [`MemoryVfs`].

use super::{
    memory::{MemoryNode, MemoryRoot, NodePayload},
    validate_root_name, validate_segment, MemoryVfs, VfsAccess, VfsError, VfsLimits, MAX_VFS_DEPTH,
    MAX_VFS_URL_BYTES,
};

const IMAGE_MAGIC: &[u8; 8] = b"KLOXVFS1";
const IMAGE_VERSION: u32 = 1;
const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_ROOTS: usize = 16;
const MAX_IMAGE_ENTRIES: usize = 65_536;

fn push_image_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), VfsError> {
    if out.len().saturating_add(bytes.len()).saturating_add(4) > MAX_IMAGE_BYTES {
        return Err(VfsError::QuotaExceeded);
    }
    out.try_reserve(bytes.len())
        .map_err(|_| VfsError::AllocationFailed)?;
    out.extend_from_slice(bytes);
    Ok(())
}

impl MemoryVfs {
    /// Serializes the entire virtual filesystem state into a deterministic, CRC-32-checked image.
    pub fn export_bytes(&self) -> Result<Vec<u8>, VfsError> {
        let mut out = Vec::new();
        out.extend_from_slice(IMAGE_MAGIC);
        out.extend_from_slice(&IMAGE_VERSION.to_le_bytes());
        out.extend_from_slice(&self.limits.max_file_bytes.to_le_bytes());
        out.extend_from_slice(&(self.limits.max_dir_entries as u32).to_le_bytes());
        out.extend_from_slice(&(self.limits.max_total_entries as u32).to_le_bytes());

        out.extend_from_slice(&(self.dir_properties.len() as u32).to_le_bytes());
        for (k, v) in &self.dir_properties {
            write_str(&mut out, k)?;
            write_str(&mut out, v)?;
        }

        out.extend_from_slice(&(self.roots.len() as u32).to_le_bytes());
        for root in self.roots.values() {
            write_str(&mut out, &root.name)?;
            push_image_bytes(
                &mut out,
                &[match root.access {
                    VfsAccess::Denied => 0,
                    VfsAccess::ReadOnly => 1,
                    VfsAccess::ReadWrite => 2,
                }],
            )?;
            push_image_bytes(&mut out, &root.quota_bytes.to_le_bytes())?;
            push_image_bytes(&mut out, &root.last_modified_millis.to_le_bytes())?;
            push_image_bytes(&mut out, &(root.nodes.len() as u32).to_le_bytes())?;
            for (path, node) in &root.nodes {
                push_image_bytes(&mut out, &(path.len() as u32).to_le_bytes())?;
                for seg in path {
                    write_str(&mut out, seg)?;
                }
                let flags = u8::from(node.readable)
                    | (u8::from(node.writable) << 1)
                    | (u8::from(node.hidden) << 2)
                    | (u8::from(matches!(node.payload, NodePayload::Directory)) << 3);
                push_image_bytes(&mut out, &[flags])?;
                push_image_bytes(&mut out, &node.last_modified_millis.to_le_bytes())?;
                if let NodePayload::File(bytes) = &node.payload {
                    push_image_bytes(&mut out, &(bytes.len() as u32).to_le_bytes())?;
                    push_image_bytes(&mut out, bytes)?;
                }
            }
        }

        let crc = crc32_ieee(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        Ok(out)
    }

    /// Restores a [`MemoryVfs`] from bytes previously produced by [`MemoryVfs::export_bytes`].
    pub fn import_bytes(bytes: &[u8]) -> Result<Self, VfsError> {
        if bytes.len() < 12 || bytes.len() > MAX_IMAGE_BYTES {
            return Err(VfsError::CorruptImage);
        }
        let payload_len = bytes.len() - 4;
        let expected_crc = u32::from_le_bytes([
            bytes[payload_len],
            bytes[payload_len + 1],
            bytes[payload_len + 2],
            bytes[payload_len + 3],
        ]);
        if crc32_ieee(&bytes[..payload_len]) != expected_crc {
            return Err(VfsError::CorruptImage);
        }

        let mut cursor = Cursor::new(&bytes[..payload_len]);
        if cursor.read_exact(8)? != IMAGE_MAGIC {
            return Err(VfsError::CorruptImage);
        }
        if cursor.read_u32()? != IMAGE_VERSION {
            return Err(VfsError::CorruptImage);
        }
        let limits = VfsLimits {
            max_file_bytes: cursor.read_u64()?,
            max_dir_entries: cursor.read_u32()? as usize,
            max_total_entries: cursor.read_u32()? as usize,
        };
        if limits.max_file_bytes > MAX_IMAGE_BYTES as u64
            || limits.max_total_entries > MAX_IMAGE_ENTRIES
            || limits.max_dir_entries > limits.max_total_entries
        {
            return Err(VfsError::CorruptImage);
        }
        let mut vfs = Self::new(limits);

        let prop_count = cursor.read_u32()? as usize;
        if prop_count > 64 {
            return Err(VfsError::CorruptImage);
        }
        for _ in 0..prop_count {
            let k = cursor.read_str()?;
            let v = cursor.read_str()?;
            vfs.dir_properties.insert(k, v);
        }

        let root_count = cursor.read_u32()? as usize;
        if root_count > MAX_IMAGE_ROOTS {
            return Err(VfsError::CorruptImage);
        }
        let mut total_nodes = 0usize;
        for _ in 0..root_count {
            let name = cursor.read_str()?;
            validate_root_name(&name).map_err(|_| VfsError::CorruptImage)?;
            if vfs.roots.contains_key(&name) {
                return Err(VfsError::CorruptImage);
            }
            let access = match cursor.read_u8()? {
                0 => VfsAccess::Denied,
                1 => VfsAccess::ReadOnly,
                2 => VfsAccess::ReadWrite,
                _ => return Err(VfsError::CorruptImage),
            };
            let quota_bytes = cursor.read_u64()?;
            if quota_bytes > MAX_IMAGE_BYTES as u64 {
                return Err(VfsError::CorruptImage);
            }
            let last_modified_millis = cursor.read_i64()?;
            let node_count = cursor.read_u32()? as usize;
            total_nodes = total_nodes
                .checked_add(node_count)
                .filter(|&n| n <= limits.max_total_entries)
                .ok_or(VfsError::CorruptImage)?;
            let mut root = MemoryRoot::new(name.clone(), access, quota_bytes);
            root.last_modified_millis = last_modified_millis;
            for _ in 0..node_count {
                let depth = cursor.read_u32()? as usize;
                if depth == 0 || depth > MAX_VFS_DEPTH {
                    return Err(VfsError::CorruptImage);
                }
                let mut segs = Vec::new();
                segs.try_reserve_exact(depth)
                    .map_err(|_| VfsError::AllocationFailed)?;
                for _ in 0..depth {
                    let seg = cursor.read_str()?;
                    validate_segment(&seg).map_err(|_| VfsError::CorruptImage)?;
                    segs.push(seg);
                }
                if root.nodes.contains_key(&segs) {
                    return Err(VfsError::CorruptImage);
                }
                let flags = cursor.read_u8()?;
                let mtime = cursor.read_i64()?;
                let is_dir = (flags & 0x08) != 0;
                let payload = if is_dir {
                    NodePayload::Directory
                } else {
                    let len = cursor.read_u32()? as usize;
                    if (len as u64) > limits.max_file_bytes {
                        return Err(VfsError::CorruptImage);
                    }
                    let raw = cursor.read_exact(len)?;
                    let mut data = Vec::new();
                    data.try_reserve_exact(len)
                        .map_err(|_| VfsError::AllocationFailed)?;
                    data.extend_from_slice(raw);
                    root.used_bytes = root
                        .used_bytes
                        .checked_add(len as u64)
                        .filter(|&used| used <= root.quota_bytes)
                        .ok_or(VfsError::CorruptImage)?;
                    NodePayload::File(data)
                };
                root.nodes.insert(
                    segs,
                    MemoryNode {
                        payload,
                        readable: (flags & 0x01) != 0,
                        writable: (flags & 0x02) != 0,
                        hidden: (flags & 0x04) != 0,
                        last_modified_millis: mtime,
                    },
                );
            }
            for path in root.nodes.keys() {
                if path.len() > 1 {
                    let parent = &path[..path.len() - 1];
                    match root.nodes.get(parent) {
                        Some(node) if matches!(node.payload, NodePayload::Directory) => {}
                        _ => return Err(VfsError::CorruptImage),
                    }
                }
            }
            vfs.roots.insert(name, root);
        }
        if !cursor.is_empty() {
            return Err(VfsError::CorruptImage);
        }
        Ok(vfs)
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) -> Result<(), VfsError> {
    let len = u32::try_from(s.len()).map_err(|_| VfsError::QuotaExceeded)?;
    push_image_bytes(out, &len.to_le_bytes())?;
    push_image_bytes(out, s.as_bytes())
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos == self.data.len()
    }

    fn read_exact(&mut self, len: usize) -> Result<&'a [u8], VfsError> {
        let end = self.pos.checked_add(len).ok_or(VfsError::CorruptImage)?;
        let slice = self.data.get(self.pos..end).ok_or(VfsError::CorruptImage)?;
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, VfsError> {
        Ok(self.read_exact(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, VfsError> {
        let b = self.read_exact(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, VfsError> {
        let b = self.read_exact(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_i64(&mut self) -> Result<i64, VfsError> {
        Ok(self.read_u64()? as i64)
    }

    fn read_str(&mut self) -> Result<String, VfsError> {
        let len = self.read_u32()? as usize;
        if len > MAX_VFS_URL_BYTES {
            return Err(VfsError::CorruptImage);
        }
        let raw = self.read_exact(len)?;
        String::from_utf8(raw.to_vec()).map_err(|_| VfsError::CorruptImage)
    }
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}
