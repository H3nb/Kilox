// SPDX-License-Identifier: GPL-3.0-only
//! Typed access for MIDP and its native bindings.

use super::{calls::MidpCall, MidpClass, MidpProfileState};
use crate::execution::midp_arena::MidpObjectArena;
use crate::execution::midp_ui::{command, form_binding, ui::UiState};
use crate::execution::natives::{self, Renderer3dSlot};
use crate::execution::profile_native::m3g_pass::M3gRuntime;
use crate::execution::vm::{
    ExecutionError, IntMachine, MidletNotification, ObjectId, OwnedCallbackArgument, Value,
    VmProfile,
};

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
        let software = self.renderer_factory();
        if let Some(profile) = self.profile.midp_mut() {
            profile.renderer_3d = Some(Renderer3dSlot::new(renderer, software));
        }
    }
}

impl crate::execution::vm::SchedulerMachine {
    /// Borrows the image on the shared heap without granting mutable host access.
    pub fn image(
        &self,
        handle: crate::execution::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::image::RasterImage> {
        self.engine.image(self.object_id(handle)?)
    }

    pub fn graphics_target(
        &self,
        handle: crate::execution::vm::HostObjectHandle,
    ) -> Option<crate::execution::vm::HostObjectHandle> {
        self.engine
            .graphics_target(self.object_id(handle)?)
            .map(|id| self.engine.host_handle(id))
    }

    pub fn graphics_state(
        &self,
        handle: crate::execution::vm::HostObjectHandle,
    ) -> Option<&crate::graphics::GraphicsState> {
        self.engine.graphics_state(self.object_id(handle)?)
    }
}

impl crate::execution::vm::IntProgram {
    pub fn uses_midlet_app_property(&self) -> bool {
        self.methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    MidpCall::resolve(instruction.op, &self.class_environment),
                    Some(MidpCall::MidletAppProperty(..))
                )
            })
    }
}

impl crate::execution::vm::SchedulerMachine {
    pub fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(
            id,
            self.engine.midp_id(MidpClass::MidletStateChangeException),
        )
    }
    pub fn supports_midlet_notification(&self, requested: MidletNotification) -> bool {
        self.engine.program.methods.iter().flat_map(|method| &method.instructions)
            .any(|instruction| matches!(MidpCall::resolve(instruction.op, &self.engine.program.class_environment), Some(MidpCall::MidletNotify(notification, _)) if notification == requested))
    }
    pub fn backlight_level(&self) -> Option<u8> {
        natives::device_backlight_level(&self.engine.program, &self.engine.static_fields)
    }
}

impl OwnedCallbackArgument {
    pub(in crate::execution) fn into_frame_arguments(self) -> (&'static [u8], [Value; 3], usize) {
        match self {
            Self::None => (b"()V", [Value::Null; 3], 0),
            Self::Int(value) => (b"(I)V", [Value::Int(value), Value::Null, Value::Null], 1),
            Self::Boolean(value) => (
                b"(Z)V",
                [Value::Int(i32::from(value)), Value::Null, Value::Null],
                1,
            ),
            Self::IntPair(first, second) => (
                b"(II)V",
                [Value::Int(first), Value::Int(second), Value::Null],
                2,
            ),
            Self::Graphics(id) => (
                b"(Ljavax/microedition/lcdui/Graphics;)V",
                [Value::Object(id), Value::Null, Value::Null],
                1,
            ),
            Self::GraphicsSize(id, width, height) => (
                b"(Ljavax/microedition/lcdui/Graphics;II)V",
                [Value::Object(id), Value::Int(width), Value::Int(height)],
                3,
            ),
            Self::Item(id) => (
                form_binding::ITEM_STATE_CHANGED.1,
                [Value::Object(id), Value::Null, Value::Null],
                1,
            ),
            Self::Command(command, canvas) => (
                command::ACTION.1,
                [Value::Object(command), Value::Object(canvas), Value::Null],
                2,
            ),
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
