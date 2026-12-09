// SPDX-License-Identifier: GPL-3.0-only
//! Generic native method registry for clean-room Java `classlib/` classes.
//!
//! Pure-Java standard library classes in `classlib/` declare `native` hooks for
//! low-level VM or host operations. All such hooks resolve through this single
//! registry and execute through `Op::NativeCall(NativeId)` instead of adding
//! per-class `Op` or `ClassId` enum variants.

mod dispatch;
pub(super) mod gc_budget;
mod gles;
pub(super) mod m3g;
mod mascot;
mod nokia;
mod registry;
mod render_target;
pub(in crate::execution) mod vfs;

use std::ops::{Deref, DerefMut};

use crate::execution::midp_ui::lcdui::LcduiFault;

pub(super) use dispatch::{device_backlight_level, invoke, record_user_activity};
pub(super) use registry::{build_method_program, NativeId};

/// Host 3D backend and an optional software renderer for CPU-owned images.
pub(in crate::execution) struct Renderer3dSlot {
    primary: Box<dyn kilox_host::Renderer3d + Send>,
    immediate_images: Option<Box<dyn kilox_host::Renderer3d + Send>>,
}

impl Renderer3dSlot {
    pub(in crate::execution) fn new(renderer: Box<dyn kilox_host::Renderer3d + Send>) -> Self {
        Self {
            primary: renderer,
            immediate_images: None,
        }
    }

    /// Default CPU backend factory; the sole concrete `SoftwareRenderer3d` reference in `kilox-vm`.
    pub(in crate::execution) fn default_software() -> Self {
        Self::new(Self::software())
    }

    fn software() -> Box<dyn kilox_host::Renderer3d + Send> {
        Box::new(kilox_3d::SoftwareRenderer3d::new())
    }

    fn for_mascot(&mut self, place: render_target::Place) -> &mut dyn kilox_host::Renderer3d {
        if matches!(place, render_target::Place::Image(_))
            && self.primary.prefers_cpu_immediate_images()
        {
            &mut **self.immediate_images.get_or_insert_with(Self::software)
        } else {
            &mut *self.primary
        }
    }

    pub(super) fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.primary.retain_textures(live);
        if let Some(images) = &mut self.immediate_images {
            images.retain_textures(live);
        }
    }

    pub(super) fn invalidate_caches(&mut self) {
        self.primary.invalidate_caches();
        if let Some(images) = &mut self.immediate_images {
            images.invalidate_caches();
        }
    }
}

impl std::fmt::Debug for Renderer3dSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer3dSlot(..)")
    }
}

impl Deref for Renderer3dSlot {
    type Target = dyn kilox_host::Renderer3d + Send;

    fn deref(&self) -> &Self::Target {
        &*self.primary
    }
}

impl DerefMut for Renderer3dSlot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.primary
    }
}
