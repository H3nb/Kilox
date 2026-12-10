// SPDX-License-Identifier: GPL-3.0-only
//! MIDP profile state hosted behind `vm::VmProfile` (L3.4b1: state move).
//!
//! Holds every MIDP-typed field that used to live directly on `IntMachine`
//! and `SchedulerMachine`: the UI session, media player registry, media
//! usage flag, M3G runtime, the host 3D renderer slot, the scheduler UI
//! foreground override, and the deterministic profile object arena.

use crate::execution::midp_arena::MidpObjectArena;
use crate::execution::midp_ui::ui::UiState;
use crate::execution::natives::{m3g::M3gRuntime, Renderer3dSlot};
use crate::execution::vm::{ObjectId, VmProfile};

#[derive(Debug, Default)]
pub(in crate::execution) struct MidpProfileState {
    pub(in crate::execution) ui: Option<UiState>,
    pub(in crate::execution) player_objects: Vec<ObjectId>,
    pub(in crate::execution) uses_media: bool,
    pub(in crate::execution) m3g_runtime: Option<M3gRuntime>,
    pub(in crate::execution) renderer_3d: Option<Renderer3dSlot>,
    pub(in crate::execution) ui_foreground_override: Option<bool>,
    pub(in crate::execution) arena: MidpObjectArena,
}

impl VmProfile for MidpProfileState {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn arena(&self) -> &MidpObjectArena {
        &self.arena
    }

    fn arena_mut(&mut self) -> &mut MidpObjectArena {
        &mut self.arena
    }

    fn ui(&self) -> Option<&UiState> {
        self.ui.as_ref()
    }

    fn ui_mut(&mut self) -> Option<&mut UiState> {
        self.ui.as_mut()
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

    fn uses_media_flag(&self) -> bool {
        self.uses_media
    }

    fn has_ui(&self) -> bool {
        self.ui.is_some()
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self {
            ui: self.ui.clone(),
            player_objects: self.player_objects.clone(),
            uses_media: self.uses_media,
            // Detached forks start without a bound 3D runtime or renderer,
            // matching the pre-trait `fork_detached` field resets.
            m3g_runtime: None,
            renderer_3d: None,
            ui_foreground_override: self.ui_foreground_override,
            arena: self.arena.clone(),
        })
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        match other.as_any().downcast_ref::<Self>() {
            Some(other) => self.ui == other.ui && self.arena == other.arena,
            None => *self.arena() == *other.arena() && !self.has_ui() && !other.has_ui(),
        }
    }
}
