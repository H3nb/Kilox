// SPDX-License-Identifier: GPL-3.0-only
//! Typed access for MIDP and its native bindings.

use super::MidpProfileState;
use crate::execution::midp_arena::MidpObjectArena;
use crate::execution::midp_ui::ui::UiState;
use crate::execution::natives::{m3g::M3gRuntime, Renderer3dSlot};
use crate::execution::vm::{ExecutionError, IntMachine, ObjectId, VmProfile};

impl dyn VmProfile {
    pub(in crate::execution) fn midp(&self) -> Option<&MidpProfileState> {
        self.as_any().downcast_ref()
    }

    pub(in crate::execution) fn midp_mut(&mut self) -> Option<&mut MidpProfileState> {
        self.as_any_mut().downcast_mut()
    }

    pub(in crate::execution) fn arena(&self) -> &MidpObjectArena {
        static EMPTY: MidpObjectArena = MidpObjectArena::EMPTY;
        self.midp().map_or(&EMPTY, |state| &state.arena)
    }

    pub(in crate::execution) fn arena_mut(
        &mut self,
    ) -> Result<&mut MidpObjectArena, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.arena)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }

    pub(in crate::execution) fn ui(&self) -> Option<&UiState> {
        self.midp()?.ui.as_ref()
    }

    pub(in crate::execution) fn ui_mut(&mut self) -> Option<&mut UiState> {
        self.midp_mut()?.ui.as_mut()
    }

    pub(in crate::execution) fn player_objects(&self) -> &[ObjectId] {
        self.midp().map_or(&[], |state| &state.player_objects)
    }

    pub(in crate::execution) fn renderer_3d_mut(&mut self) -> Option<&mut Renderer3dSlot> {
        self.midp_mut()?.renderer_3d.as_mut()
    }

    pub(in crate::execution) fn renderer_slot(
        &mut self,
    ) -> Result<&mut Option<Renderer3dSlot>, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.renderer_3d)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }

    pub(in crate::execution) fn m3g_runtime_mut(&mut self) -> Option<&mut M3gRuntime> {
        self.midp_mut()?.m3g_runtime.as_mut()
    }

    pub(in crate::execution) fn m3g_slot(
        &mut self,
    ) -> Result<&mut Option<M3gRuntime>, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.m3g_runtime)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }
}

impl IntMachine {
    /// Installs the host renderer for M3G, OpenGL ES 1.1, and Mascot Capsule v3.
    pub fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        if let Some(profile) = self.profile.midp_mut() {
            profile.renderer_3d = Some(Renderer3dSlot::new(renderer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{
        midp_media,
        vm::{IntProgram, NoProfile},
    };

    #[test]
    fn single_guest_program_constructs_the_registered_profile() -> Result<(), String> {
        let mut program = IntProgram::prepare_reference_program_from_bytes(
            include_bytes!("../../../../../tests/fixtures/compiled/ReferenceIdentity.class"),
            b"evaluate",
            b"()I",
        )
        .map_err(|error| format!("{error:?}"))?;
        assert_eq!(std::mem::size_of::<NoProfile>(), 0);
        let plain = IntMachine::new(program.clone());
        assert!(plain.profile.as_any().is::<NoProfile>());
        assert!(!plain.profile.uses_media_flag());

        program.class_environment.enable_midlet();
        midp_media::register(&mut program.class_environment, false);
        assert_eq!(program.class_environment.guest_offset, 0);
        let mut profiled = IntMachine::new(program);
        assert!(profiled.profile.uses_media_flag());
        assert_eq!(profiled.run(100), Some(0));
        Ok(())
    }
}
