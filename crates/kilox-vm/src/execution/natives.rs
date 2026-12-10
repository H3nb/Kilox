// SPDX-License-Identifier: GPL-3.0-only
//! Generic native method registry for clean-room Java `classlib/` classes.
//!
//! Pure-Java standard library classes in `classlib/` declare `native` hooks for
//! low-level VM or host operations. All such hooks resolve through this single
//! registry and execute through `Op::NativeCall(NativeId)` instead of adding
//! per-class `Op` or `ClassId` enum variants.

mod dispatch;
pub(super) mod gc_budget;
mod registry;
pub(super) mod render_target;

use std::ops::{Deref, DerefMut};

use crate::execution::profile_native::RendererFactory;
use crate::execution::vm::{ExecutionError, IntMachine};

pub(super) use dispatch::{device_backlight_level, invoke, record_user_activity};
pub(super) use registry::build_method_program;
pub use registry::NativeId;

/// Host 3D backend and an optional software renderer for CPU-owned images.
pub struct Renderer3dSlot {
    primary: Box<dyn kilox_host::Renderer3d + Send>,
    immediate_images: Option<Box<dyn kilox_host::Renderer3d + Send>>,
    software: Option<RendererFactory>,
}

impl Renderer3dSlot {
    pub(in crate::execution) fn new(
        renderer: Box<dyn kilox_host::Renderer3d + Send>,
        software: Option<RendererFactory>,
    ) -> Self {
        Self {
            primary: renderer,
            immediate_images: None,
            software,
        }
    }

    pub fn default_software(software: Option<RendererFactory>) -> Result<Self, ExecutionError> {
        let factory = software.ok_or(ExecutionError::UnsupportedClassOperation)?;
        Ok(Self::new(factory(), software))
    }

    pub fn for_mascot(&mut self, target: render_target::Info) -> &mut dyn kilox_host::Renderer3d {
        if matches!(target.place, render_target::Place::Image(_))
            && self.primary.prefers_cpu_immediate_images()
        {
            if let Some(software) = self.software {
                return &mut **self.immediate_images.get_or_insert_with(software);
            }
        }
        &mut *self.primary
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

impl IntMachine {
    pub(in crate::execution) fn renderer_factory(&self) -> Option<RendererFactory> {
        self.program
            .class_environment
            .profile_factory
            .native_bindings()
            .map(|bindings| bindings.renderer)
    }
}
