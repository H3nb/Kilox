// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod callbacks;

pub(crate) mod invocation;
pub(crate) mod lifecycle;

pub(crate) mod environment;

pub(crate) mod classlib_support;

use crate::profile::midp_media as media;
use crate::profile::midp_net_rms::{http_connection, rms_binding, RmsCall};
use crate::profile::midp_profile::{calls::MidpCall, MIDLET_STATE_CHANGE_EXCEPTION};
use crate::profile::midp_ui::{
    command, font, form, form_binding, form_items, game_canvas_binding, image_stream,
    is_lcdui_object_class, nokia_touch, nokia_ui, ui, LcduiCall,
};
use crate::profile::vm::ProfileBootstrap;
use crate::profile::vm::*;

pub(crate) struct MidpLinker;

impl ProfileBootstrap for MidpLinker {
    fn graphics_callback_descriptor(&self) -> Option<&'static [u8]> {
        Some(ui::PAINT_CALLBACK.1)
    }

    fn default_system_property(
        &self,
        environment: &ClassEnvironment,
        services: Option<&dyn SessionServiceHandler>,
        key: &[u16],
    ) -> Option<&'static [u8]> {
        classlib_support::default_system_property(environment, services, key)
    }

    fn register_bundle_classes(
        &self,
        environment: &mut ClassEnvironment,
        class_files: &[ClassFile<'_>],
        allow_session_services: bool,
        midlet: bool,
    ) -> Result<(), PrepareError> {
        environment::register_bundle_classes(
            environment,
            class_files,
            allow_session_services,
            midlet,
        )
    }

    fn permits_platform_subclass(&self, environment: &ClassEnvironment, parent: ClassId) -> bool {
        !is_lcdui_object_class(parent, environment)
            && ![
                environment.midp_id(MidpClass::Display),
                environment.midp_id(MidpClass::Displayable),
                environment.midp_id(MidpClass::Screen),
                environment.midp_id(MidpClass::Item),
            ]
            .contains(&parent)
    }

    fn install_early_bundle_fields(
        &self,
        environment: &mut ClassEnvironment,
        fields: &mut Vec<FieldProgram>,
    ) -> Result<usize, PrepareError> {
        environment::install_early_bundle_fields(environment, fields)
    }

    fn install_bundle_fields_before_layout(
        &self,
        class_files: &[ClassFile<'_>],
        environment: &mut ClassEnvironment,
        fields: &mut Vec<FieldProgram>,
    ) -> Result<(), PrepareError> {
        environment::install_bundle_fields_before_layout(class_files, environment, fields)
    }

    fn install_bundle_fields_after_layout(
        &self,
        class_files: &[ClassFile<'_>],
        environment: &mut ClassEnvironment,
        fields: &mut Vec<FieldProgram>,
    ) -> Result<(), PrepareError> {
        environment::install_bundle_fields_after_layout(class_files, environment, fields)
    }

    fn install_bundle_methods(
        &self,
        environment: &mut ClassEnvironment,
        methods: &mut Vec<Option<MethodProgram>>,
        root_count: usize,
        midlet: bool,
    ) -> Result<(), PrepareError> {
        environment::install_bundle_methods(environment, methods, root_count, midlet)
    }

    fn prepare_bundle_callbacks(
        &self,
        queue: &mut BundleMethodQueue<'_, '_>,
        allow_session_services: bool,
    ) -> Result<Option<Box<dyn DeferredBundleMethods>>, PrepareError> {
        callbacks::prepare_bundle_callbacks(queue, allow_session_services)
    }

    fn integer_constant(&self, owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<i32> {
        crate::profile::midp_profile::constants::integer_constant(owner, name, descriptor)
    }

    fn lower_library_call(
        &self,
        (owner, name, descriptor): (&[u8], &[u8], &[u8]),
        is_static: bool,
        allow_session_services: bool,
        queue: &mut BundleMethodQueue<'_, '_>,
        pc: usize,
    ) -> Result<Option<Op>, PrepareError> {
        invocation::lower_library_call(
            (owner, name, descriptor),
            is_static,
            allow_session_services,
            queue,
            pc,
        )
    }

    fn unsupported_virtual_member(
        &self,
        (owner, name, descriptor): (&[u8], &[u8], &[u8]),
    ) -> Option<&'static str> {
        http_connection::unsupported_member(owner, name, descriptor)
    }

    fn requires_exact_owner(&self, env: &ClassEnvironment, class: ClassId) -> bool {
        class == env.midp_id(MidpClass::RecordStore)
    }

    fn lower_profile_constructor(
        &self,
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
        methods: &mut Vec<Option<MethodProgram>>,
        env: &mut ClassEnvironment,
        pc: usize,
    ) -> Result<Option<Op>, PrepareError> {
        invocation::lower_profile_constructor(owner, name, descriptor, methods, env, pc)
    }

    fn lower_application_call(
        &self,
        env: &mut ClassEnvironment,
        declaring: ClassId,
        receiver: ClassId,
        (name, descriptor): (&[u8], &[u8]),
        stage: ApplicationCallStage,
        pc: usize,
    ) -> Result<Option<Op>, PrepareError> {
        invocation::lower_application_call(env, declaring, receiver, (name, descriptor), stage, pc)
    }

    fn permits_protected_profile_call(
        &self,
        env: &ClassEnvironment,
        caller: ClassId,
        declaring: ClassId,
        access_flags: u16,
        name: &[u8],
        descriptor: &[u8],
    ) -> bool {
        game_canvas_binding::permits_protected_get_graphics(
            env,
            caller,
            declaring,
            access_flags,
            name,
            descriptor,
        )
    }

    fn has_integer_query(
        &self,
        env: &ClassEnvironment,
        declaring: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> bool {
        (name, descriptor) == (b"isShown", b"()Z")
            && declaring == env.midp_id(MidpClass::Displayable)
    }

    fn includes_builtin_receiver(&self, env: &ClassEnvironment, class: &ClassInfo) -> bool {
        [
            env.midp_id(MidpClass::PcmPlayer),
            env.midp_id(MidpClass::Display),
            env.midp_id(MidpClass::Form),
            env.midp_id(MidpClass::HttpConnectionImpl),
            env.midp_id(MidpClass::HttpInputStream),
        ]
        .contains(&class.id)
            || class.id == env.midp_id(MidpClass::Command) && !class.declared_fields.is_empty()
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
                http_connection::KILOX_HTTP_OUTPUT_STREAM_NAME,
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
            || (method.owner == env.midp_id(MidpClass::Displayable)
                && method.name == b"sizeChanged"
                && method.descriptor == b"(II)V")
            || game_canvas_binding::is_default_paint(method, env)
            // Display.callSerially accepts Thread as a Runnable, including
            // subclasses that inherit the built-in target-delegating run().
            || (method.owner == ClassId::Thread
                && method.name == b"run"
                && method.descriptor == b"()V")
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

    fn register_standard_classes(&self, env: &mut ClassEnvironment) -> Result<(), PrepareError> {
        env.enable_lcdui_objects();
        byte_io::register_classes(env);
        byte_input::register_classes(env, true);
        reader::register(env);
        writer::register(env);
        http_connection::register_classes(env);
        command::register_classes(env);
        rms_binding::register_classes(env);
        class_reflection::register_classes(env)?;
        media::register(env, true);
        env.enable_ui();
        form_binding::register_classes(env, true);
        env.enable_midlet();
        env.enable_midlet_state_change_exception();
        env.enable_enumeration();
        env.enable_connection_not_found_exception();
        Ok(())
    }

    fn may_allocate_string(&self, program: &IntProgram) -> bool {
        http_connection::uses(program) || media::uses_listeners(&program.class_environment)
    }

    fn excludes_eager_array(&self, classes: &[Option<ClassId>], class: ClassId) -> bool {
        let ids = crate::profile::midp_profile::MidpClassIds(classes);
        http_connection::is_class(class, &ids) || self.late_eager_array(classes, class)
    }

    fn late_eager_array(&self, classes: &[Option<ClassId>], class: ClassId) -> bool {
        font::is_class(class, &crate::profile::midp_profile::MidpClassIds(classes))
    }
}
