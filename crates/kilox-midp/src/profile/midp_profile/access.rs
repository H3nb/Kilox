// SPDX-License-Identifier: GPL-3.0-only
//! Typed access for MIDP and its native bindings.

use super::{calls::MidpCall, MidpClass, MidpProfileState};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_arena::MidpObjectArena;
use crate::profile::midp_net_rms::RmsCall;
use crate::profile::midp_ui::ui::UiState;
use crate::profile::native_api::m3g_pass::M3gRuntime;
use crate::profile::natives::{self, Renderer3dSlot};
use crate::profile::vm::{ExecutionError, IntMachine, MidletNotification, ObjectId, VmProfile};

/// Transient, deterministic 2D/3D native call counters for MIDP diagnostics.
/// Not serialized into snapshots; reset to defaults on snapshot restore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MidpPerfStats {
    pub get_rgb_calls: u64,
    pub draw_rgb_calls: u64,
    pub m3g_render_calls: u64,
}

pub(crate) trait MidpStateExt {
    fn midp(&self) -> Option<&MidpProfileState>;
    fn midp_mut(&mut self) -> Option<&mut MidpProfileState>;
    fn arena(&self) -> &MidpObjectArena;
    fn arena_mut(&mut self) -> Result<&mut MidpObjectArena, ExecutionError>;
    fn ui(&self) -> Option<&UiState>;
    fn ui_mut(&mut self) -> Option<&mut UiState>;
    fn player_objects(&self) -> &[ObjectId];
    fn renderer_3d_mut(&mut self) -> Option<&mut Renderer3dSlot>;
    fn renderer_slot(&mut self) -> Result<&mut Option<Renderer3dSlot>, ExecutionError>;
    fn m3g_runtime_mut(&mut self) -> Option<&mut M3gRuntime>;
    fn m3g_slot(&mut self) -> Result<&mut Option<M3gRuntime>, ExecutionError>;
}

impl MidpStateExt for dyn VmProfile + '_ {
    fn midp(&self) -> Option<&MidpProfileState> {
        self.as_any().downcast_ref()
    }
    fn midp_mut(&mut self) -> Option<&mut MidpProfileState> {
        self.as_any_mut().downcast_mut()
    }
    fn arena(&self) -> &MidpObjectArena {
        static EMPTY: MidpObjectArena = MidpObjectArena::EMPTY;
        self.midp().map_or(&EMPTY, |state| &state.arena)
    }
    fn arena_mut(&mut self) -> Result<&mut MidpObjectArena, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.arena)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }
    fn ui(&self) -> Option<&UiState> {
        self.midp()?.ui.as_ref()
    }
    fn ui_mut(&mut self) -> Option<&mut UiState> {
        self.midp_mut()?.ui.as_mut()
    }
    fn player_objects(&self) -> &[ObjectId] {
        self.midp().map_or(&[], |state| &state.player_objects)
    }
    fn renderer_3d_mut(&mut self) -> Option<&mut Renderer3dSlot> {
        self.midp_mut()?.renderer_3d.as_mut()
    }
    fn renderer_slot(&mut self) -> Result<&mut Option<Renderer3dSlot>, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.renderer_3d)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }
    fn m3g_runtime_mut(&mut self) -> Option<&mut M3gRuntime> {
        self.midp_mut()?.m3g_runtime.as_mut()
    }
    fn m3g_slot(&mut self) -> Result<&mut Option<M3gRuntime>, ExecutionError> {
        self.midp_mut()
            .map(|state| &mut state.m3g_runtime)
            .ok_or(ExecutionError::UnsupportedClassOperation)
    }
}

pub trait RendererExt {
    fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>);
}

impl RendererExt for IntMachine {
    fn set_renderer_3d(&mut self, renderer: Box<dyn kilox_host::Renderer3d + Send>) {
        self.profile.set_renderer_3d(renderer);
    }
}

pub trait SchedulerImagesExt {
    fn image(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::image::RasterImage>;
    fn graphics_target(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<crate::profile::vm::HostObjectHandle>;
    fn graphics_state(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::GraphicsState>;
}

impl SchedulerImagesExt for crate::profile::vm::SchedulerMachine {
    fn image(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::image::RasterImage> {
        self.engine.image(self.object_id(handle)?)
    }
    fn graphics_target(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<crate::profile::vm::HostObjectHandle> {
        self.engine
            .graphics_target(self.object_id(handle)?)
            .map(|id| self.engine.host_handle(id))
    }
    fn graphics_state(
        &self,
        handle: crate::profile::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::GraphicsState> {
        self.engine.graphics_state(self.object_id(handle)?)
    }
}

pub trait MidletProgramExt {
    /// Includes implicit property reads to identify the owner of an RMS store.
    fn uses_midlet_app_property(&self) -> bool;
}

impl MidletProgramExt for crate::profile::vm::IntProgram {
    fn uses_midlet_app_property(&self) -> bool {
        self.methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    MidpCall::resolve(instruction.op, &self.class_environment),
                    Some(
                        MidpCall::MidletAppProperty(..)
                            | MidpCall::RmsCall(RmsCall::OpenRecordStoreShared)
                    )
                )
            })
    }
}

pub trait MidletLifecycleExt {
    fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool;
    fn supports_midlet_notification(&self, requested: MidletNotification) -> bool;
    fn backlight_level(&self) -> Option<u8>;
}

impl MidletLifecycleExt for crate::profile::vm::SchedulerMachine {
    fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(
            id,
            self.engine.midp_id(MidpClass::MidletStateChangeException),
        )
    }
    fn supports_midlet_notification(&self, requested: MidletNotification) -> bool {
        self.engine.program.methods.iter().flat_map(|method| &method.instructions)
            .any(|instruction| matches!(MidpCall::resolve(instruction.op, &self.engine.program.class_environment), Some(MidpCall::MidletNotify(notification, _)) if notification == requested))
    }
    fn backlight_level(&self) -> Option<u8> {
        natives::device_backlight_level(&self.engine.program, &self.engine.static_fields)
    }
}

pub(crate) fn create_midp_profile(program: &crate::profile::vm::IntProgram) -> Box<dyn VmProfile> {
    Box::new(MidpProfileState {
        uses_media: crate::profile::midp_media::uses(program),
        ..MidpProfileState::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{
        midp_media,
        vm::{IntProgram, NoProfile},
    };

    #[test]
    fn single_guest_program_constructs_the_registered_profile() -> Result<(), String> {
        let mut program = IntProgram::prepare_reference_program_from_bytes(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/compiled/ReferenceIdentity.class"
            )),
            b"evaluate",
            b"()I",
        )
        .map_err(|error| format!("{error:?}"))?;
        assert_eq!(std::mem::size_of::<NoProfile>(), 0);
        let plain = IntMachine::new(program.clone());
        assert!(plain.profile.as_any().is::<NoProfile>());
        assert!(!plain.profile.uses_media_flag());

        program.class_environment.profile_factory = crate::profile::factory();
        program.class_environment.enable_midlet();
        midp_media::register(&mut program.class_environment, false);
        assert_eq!(program.class_environment.guest_offset, 0);
        let mut profiled = IntMachine::new(program);
        assert!(profiled.profile.uses_media_flag());
        assert_eq!(profiled.run(100), Some(0));
        Ok(())
    }
}
