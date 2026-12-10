// SPDX-License-Identifier: GPL-3.0-only
//! Session-scoped JSR-75 `VirtualFileSystem` holder and cached system properties.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::collections::BTreeMap;

use kilox_host::VirtualFileSystem;

use super::HeadlessSession;

/// Holds an explicitly attached [`VirtualFileSystem`] along with its cached
/// JSR-75 system properties so `System.getProperty(...)` stays allocation-free.
pub(super) struct VfsSlot {
    vfs: Box<dyn VirtualFileSystem>,
    properties: BTreeMap<String, Box<[u8]>>,
}

impl VfsSlot {
    pub(super) fn new(vfs: Box<dyn VirtualFileSystem>) -> Self {
        let mut properties = BTreeMap::new();
        properties.insert(
            "microedition.io.file.FileConnection.version".to_owned(),
            b"1.0".as_slice().into(),
        );
        properties.insert("file.separator".to_owned(), b"/".as_slice().into());
        for (key, value) in vfs.directory_properties() {
            properties.insert(key, value.into_bytes().into_boxed_slice());
        }
        Self { vfs, properties }
    }

    pub(super) fn vfs(&self) -> &dyn VirtualFileSystem {
        self.vfs.as_ref()
    }

    pub(super) fn vfs_mut(&mut self) -> &mut dyn VirtualFileSystem {
        self.vfs.as_mut()
    }

    pub(super) fn system_property(&self, key: &[u16]) -> Option<&[u8]> {
        let key_str = String::from_utf16(key).ok()?;
        self.properties.get(&key_str).map(Box::as_ref)
    }

    pub(super) fn check_permission(&self, permission: &[u16]) -> Option<i32> {
        let matches = |name: &str| permission.iter().copied().eq(name.encode_utf16());
        if matches("javax.microedition.io.Connector.file.read") {
            let allowed = self.vfs.roots().iter().any(|r| r.access.can_read());
            return Some(i32::from(allowed));
        }
        if matches("javax.microedition.io.Connector.file.write") {
            let allowed = self.vfs.roots().iter().any(|r| r.access.can_write());
            return Some(i32::from(allowed));
        }
        None
    }
}

impl HeadlessSession {
    /// Attaches an explicit virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub fn set_vfs<V: VirtualFileSystem + 'static>(&mut self, vfs: V) {
        self.vfs = Some(VfsSlot::new(Box::new(vfs)));
    }

    /// Attaches a boxed virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub fn set_vfs_box(&mut self, vfs: Box<dyn VirtualFileSystem>) {
        self.vfs = Some(VfsSlot::new(vfs));
    }

    /// Removes the attached virtual filesystem.
    pub fn clear_vfs(&mut self) {
        self.vfs = None;
    }

    /// Returns a shared reference to the attached virtual filesystem, if any.
    pub fn vfs(&self) -> Option<&dyn VirtualFileSystem> {
        self.vfs.as_ref().map(VfsSlot::vfs)
    }

    /// Returns a mutable reference to the attached virtual filesystem, if any.
    pub fn vfs_mut(&mut self) -> Option<&mut dyn VirtualFileSystem> {
        self.vfs.as_mut().map(VfsSlot::vfs_mut)
    }
}
