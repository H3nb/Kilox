// SPDX-License-Identifier: GPL-3.0-only
//! Profile boundary for the core VM (L3.4b1: state move).
//!
//! `IntMachine` holds its profile-owned state behind `Box<dyn VmProfile>`
//! instead of MIDP-typed fields. The MIDP implementation
//! (`execution::midp_profile::MidpProfileState`) owns the UI, media player
//! registry, 3D runtime/renderer slots, foreground override, and the
//! deterministic `MidpObjectArena`. Pure CLDC programs use [`NoProfile`],
//! whose arena stays empty because no profile objects can be allocated.

use std::any::Any;
use std::fmt::Debug;

use super::super::midp_arena::MidpObjectArena;
use super::super::midp_profile::MidpProfileState;
use super::super::midp_ui::ui::UiState;
use super::super::natives::{m3g::M3gRuntime, Renderer3dSlot};
use super::ObjectId;

/// Profile state hosted by a machine. Implementations must be deterministic:
/// iteration order derives from `Vec` storage only, never hash maps.
pub(in crate::execution) trait VmProfile: Send + Any + Debug {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn arena(&self) -> &MidpObjectArena;
    fn arena_mut(&mut self) -> &mut MidpObjectArena;
    fn ui(&self) -> Option<&UiState> {
        None
    }
    fn ui_mut(&mut self) -> Option<&mut UiState> {
        None
    }
    fn player_objects(&self) -> &[ObjectId];
    fn player_objects_mut(&mut self) -> &mut Vec<ObjectId>;
    fn renderer_3d_mut(&mut self) -> &mut Option<Renderer3dSlot>;
    fn m3g_runtime_mut(&mut self) -> &mut Option<M3gRuntime>;
    fn uses_media_flag(&self) -> bool {
        false
    }
    /// Downcast helper for call sites that must split-borrow disjoint
    /// profile fields (e.g. UI state and the 3D renderer) in one call.
    fn midp_mut(&mut self) -> Option<&mut MidpProfileState> {
        self.as_any_mut().downcast_mut()
    }
    /// Whether this profile currently holds a UI session. Used only for
    /// cross-implementation equality, mirroring the pre-trait field compare.
    fn has_ui(&self) -> bool {
        false
    }
    fn fork_detached(&self) -> Box<dyn VmProfile>;
    fn state_eq(&self, other: &dyn VmProfile) -> bool;
}

/// Zero-state profile for pure CLDC programs and reference preparations.
#[derive(Debug, Default)]
pub(in crate::execution) struct NoProfile {
    arena: MidpObjectArena,
    player_objects: Vec<ObjectId>,
    renderer_3d: Option<Renderer3dSlot>,
    m3g_runtime: Option<M3gRuntime>,
}

impl VmProfile for NoProfile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn arena(&self) -> &MidpObjectArena {
        &self.arena
    }

    fn arena_mut(&mut self) -> &mut MidpObjectArena {
        &mut self.arena
    }

    fn player_objects(&self) -> &[ObjectId] {
        &self.player_objects
    }

    fn player_objects_mut(&mut self) -> &mut Vec<ObjectId> {
        &mut self.player_objects
    }

    fn renderer_3d_mut(&mut self) -> &mut Option<Renderer3dSlot> {
        &mut self.renderer_3d
    }

    fn m3g_runtime_mut(&mut self) -> &mut Option<M3gRuntime> {
        &mut self.m3g_runtime
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self {
            arena: self.arena.clone(),
            player_objects: self.player_objects.clone(),
            renderer_3d: None,
            m3g_runtime: None,
        })
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        self.arena == *other.arena() && !other.has_ui()
    }
}
