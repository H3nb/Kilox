// SPDX-License-Identifier: GPL-3.0-only

#[path = "linker/bootstrap.rs"]
mod bootstrap;
#[path = "linker/classlib_support.rs"]
mod classlib_support;
#[path = "linker/compile.rs"]
mod compile;
#[path = "linker/env_builder.rs"]
mod env_builder;
#[path = "linker/rewrite_static.rs"]
mod rewrite_static;
#[path = "linker/rewrite_virtual.rs"]
mod rewrite_virtual;

use super::*;
use crate::execution::midp_media as media;
use crate::execution::midp_net_rms::{http_connection, rms_binding, RmsCall};
use crate::execution::midp_profile::{calls::MidpCall, MIDLET_STATE_CHANGE_EXCEPTION};
use crate::execution::midp_ui::{
    command, font, form, form_binding, form_items, game_canvas_binding, image_stream,
    is_lcdui_object_class, lcdui, nokia_touch, ui, LcduiCall,
};
use crate::execution::vm::ProfileBootstrap;

pub(in crate::execution) struct MidpLinker;

impl ProfileBootstrap for MidpLinker {
    fn build_environment(
        &self,
        profile: ProfileFactory,
        classes: &[ClassFile<'_>],
        count: usize,
        services: bool,
        application: bool,
        strings: &mut Vec<JavaString>,
    ) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
        env_builder::build_class_environment_with_guest_count(
            profile,
            classes,
            count,
            services,
            application,
            strings,
        )
    }

    fn prepare_bundle(
        &self,
        profile: ProfileFactory,
        classes: &[ClassFile<'_>],
        count: usize,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
    ) -> Result<IntProgram, PrepareError> {
        bootstrap::prepare_bundle_program_inner(profile, classes, count, roots, callbacks, mode)
    }

    fn enqueue_builtin(
        &self,
        owner: ClassId,
        member_index: usize,
        queue: &mut BundleMethodQueue<'_, '_>,
        pc: usize,
    ) -> Option<Result<usize, PrepareError>> {
        if owner == queue.environment.midp_id(MidpClass::GameCanvas) {
            return Some(game_canvas_binding::enqueue_builtin(
                owner,
                member_index,
                queue,
                pc,
            ));
        }
        if form_binding::is_class(owner, queue.environment) {
            return Some(form_binding::enqueue_builtin(
                owner,
                member_index,
                queue,
                pc,
            ));
        }
        if ui::is_ui_class(owner, queue.environment) {
            return Some(ui::enqueue_builtin(owner, member_index, queue, pc));
        }
        if owner == queue.environment.midp_id(MidpClass::Command) {
            return Some(command::enqueue_builtin(owner, member_index, queue, pc));
        }
        if http_connection::is_class(owner, &queue.environment.midp_classes()) {
            return Some(http_connection::enqueue_builtin(
                owner,
                member_index,
                queue,
                pc,
            ));
        }
        if [
            queue.environment.midp_id(MidpClass::MediaManager),
            queue.environment.midp_id(MidpClass::PcmPlayer),
        ]
        .contains(&owner)
        {
            return Some(media::enqueue(owner, member_index, queue, pc));
        }
        None
    }

    fn permits_allocation(&self, environment: &ClassEnvironment, class: ClassId) -> bool {
        ![
            environment.midp_id(MidpClass::PcmPlayer),
            environment.midp_id(MidpClass::MediaManager),
        ]
        .contains(&class)
            && !is_lcdui_object_class(class, environment)
    }

    fn supplemental_classlib_classes(
        &self,
        classes: &[ClassFile<'_>],
        mode: BundleMode,
        referenced: &dyn Fn(&[u8]) -> bool,
        enqueue: &mut dyn FnMut(&'static [u8]),
    ) {
        if http_connection::referenced(classes) {
            for name in [
                http_connection::DATA_INPUT_STREAM,
                http_connection::DATA_OUTPUT_STREAM,
                http_connection::KILOX_CONNECTOR_NAME,
            ] {
                enqueue(name);
            }
        }
        if mode == BundleMode::MidletSession && referenced(b"javax/microedition/lcdui/Form") {
            for name in [form_items::STRING_ITEM_NAME, form_items::IMAGE_ITEM_NAME] {
                enqueue(name);
            }
        }
    }

    fn companion_class(&self, name: &[u8]) -> Option<&'static [u8]> {
        classlib_support::companion_class(name)
    }

    fn method_support_class(&self, name: &[u8], descriptor: &[u8]) -> Option<&'static [u8]> {
        classlib_support::method_support_class(name, descriptor)
    }

    fn host_callback_descriptor(&self, descriptor: &[u8]) -> bool {
        matches!(
            descriptor,
            b"(Ljavax/microedition/lcdui/Graphics;)V" | b"(Ljavax/microedition/lcdui/Graphics;II)V"
        )
    }

    fn direct_call(&self, method: &MethodProgram, env: &ClassEnvironment) -> Option<ProfileCallId> {
        if ui::builtin_call(method, env).is_none()
            && http_connection::native_call(method, env).is_none()
        {
            return None;
        }
        method
            .instructions
            .iter()
            .find_map(|instruction| match instruction.op {
                Op::ProfileCall(id) => Some(id),
                _ => None,
            })
    }

    fn static_text(&self, field: &FieldProgram, env: &ClassEnvironment) -> Option<&'static [u8]> {
        http_connection::static_string(field, env)
    }

    fn owns_callback(&self, method: &MethodProgram, env: &ClassEnvironment) -> bool {
        method.owner == env.midp_id(MidpClass::Canvas)
            && ui::is_canvas_callback((method.name.as_slice(), method.descriptor.as_slice()))
            || game_canvas_binding::is_default_paint(method, env)
    }

    fn callback_signature(&self, method: &MethodProgram) -> bool {
        ui::is_listener_callback(method) || media::is_listener_callback(method)
    }

    fn host_owns_callback(
        &self,
        env: &ClassEnvironment,
        class: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> bool {
        ui::is_canvas_callback((name, descriptor))
            && env.is_assignable(class, env.midp_id(MidpClass::Canvas))
    }

    fn named_exception(&self, env: &ClassEnvironment, class: ClassId) -> Option<&'static str> {
        env.midp_classes().exception_name(class)
    }

    fn register_standard_classes(&self, env: &mut ClassEnvironment) {
        env.enable_lcdui_objects();
        byte_io::register_classes(env);
        byte_input::register_classes(env, true);
        reader::register(env);
        writer::register(env);
        http_connection::register_classes(env);
        command::register_classes(env);
        rms_binding::register_classes(env);
        class_reflection::register_classes(env);
        media::register(env, true);
        env.enable_ui();
        form_binding::register_classes(env, true);
        env.enable_midlet();
        env.enable_midlet_state_change_exception();
        env.enable_enumeration();
        env.enable_connection_not_found_exception();
    }

    fn may_allocate_string(&self, program: &IntProgram) -> bool {
        http_connection::uses(program) || media::uses_listeners(&program.class_environment)
    }

    fn reserved_reference_class(&self, name: &[u8]) -> bool {
        crate::execution::midp_profile::reserved_reference_class_name(name)
    }

    fn excludes_eager_array(&self, classes: &[Option<ClassId>], class: ClassId) -> bool {
        let ids = crate::execution::midp_profile::MidpClassIds(classes);
        http_connection::is_class(class, &ids) || self.late_eager_array(classes, class)
    }

    fn late_eager_array(&self, classes: &[Option<ClassId>], class: ClassId) -> bool {
        font::is_class(
            class,
            &crate::execution::midp_profile::MidpClassIds(classes),
        )
    }
}
