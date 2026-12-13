// SPDX-License-Identifier: GPL-3.0-only

use super::*;
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) fn register_bundle_classes(
    environment: &mut ClassEnvironment,
    class_files: &[ClassFile<'_>],
    allow_session_services: bool,
    midlet: bool,
) -> Result<(), PrepareError> {
    environment.enable_lcdui_objects();
    reference::register(environment, class_files);
    let http_referenced = http_connection::referenced(class_files);
    byte_io::register_classes(environment);
    if midlet
        && !http_referenced
        && super::lifecycle::references_midlet_platform_request(class_files)
    {
        environment.enable_connection_not_found_exception();
    }
    byte_input::register_classes(
        environment,
        allow_session_services && class_reflection::resource_referenced(class_files),
    );
    reader::register(environment);
    if writer::referenced(class_files) {
        writer::register(environment);
    }
    if http_referenced {
        http_connection::register_classes(environment);
    }
    checked_exception::register_with_security(environment, class_files, midlet)?;
    if references(class_files, &[b"java/util/Enumeration"]) {
        environment.enable_enumeration();
    }
    command::register_classes(environment);
    rms_binding::register_classes(environment);
    class_reflection::register_classes(environment)?;
    let media = allow_session_services && media::referenced(class_files);
    let media_listeners = media && media::listeners_referenced(class_files);
    boxed_integral::Kind::Long.register_if_used(environment, class_files, media_listeners);
    boxed_integral::Kind::Int.register_if_used(environment, class_files, false);
    boxed_integral::Kind::Byte.register_if_used(environment, class_files, false);
    object_methods::register(environment);
    if media {
        media::register(environment, media_listeners);
    }
    let command_referenced = command::referenced_in_bundle(class_files);
    let (form_referenced, item_state_listener) = if midlet {
        form::referenced_in_bundle(class_files)
    } else {
        (false, false)
    };
    if midlet
        && (command_referenced
            || form_referenced
            || class_files.iter().any(|class| {
                class.constant_pool.iter().any(|constant| match constant {
                    Constant::Class { name_index } => {
                        class.utf8_bytes(*name_index).is_some_and(|name| {
                            matches!(
                                name,
                                b"javax/microedition/lcdui/Canvas"
                                    | b"javax/microedition/lcdui/Display"
                                    | b"javax/microedition/lcdui/Displayable"
                                    | b"javax/microedition/lcdui/game/GameCanvas"
                            )
                        })
                    }
                    _ => false,
                })
            }))
    {
        environment.enable_ui();
        if form_referenced {
            form_binding::register_classes(environment, item_state_listener);
        }
    }
    if midlet {
        environment.enable_midlet();
        // Keep the earlier bootstrap/method identity for bundles that do not
        // reference the optional lifecycle exception.
        if class_files.iter().any(|class| {
            class.constant_pool.iter().any(|constant| match constant {
                Constant::Class { name_index } => {
                    class.utf8_bytes(*name_index) == Some(MIDLET_STATE_CHANGE_EXCEPTION)
                }
                _ => false,
            })
        }) {
            environment.enable_midlet_state_change_exception();
        }
    }
    // Resolve inherited printStackTrace only once all optional exception
    // types are known. Profile classes retain their original registration order.
    standard_streams::register(environment, class_files)
}

pub(super) fn install_early_bundle_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<usize, PrepareError> {
    if environment
        .midp_classes()
        .get(MidpClass::HttpConnectionImpl)
        .is_some()
    {
        http_connection::ensure_fields(environment, fields, 0)
    } else {
        Ok(0)
    }
}

pub(super) fn install_bundle_fields_before_layout(
    class_files: &[ClassFile<'_>],
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if command::command_object_referenced_in_bundle(class_files) {
        command::ensure_fields(environment, fields, 0)?;
    }
    font::register_constants(class_files, environment, fields)?;
    Ok(())
}

pub(super) fn install_bundle_fields_after_layout(
    class_files: &[ClassFile<'_>],
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    ui::displayable::install_displayable_fields(environment, fields, class_files)?;
    form_binding::install_item_fields(environment, fields)?;
    Ok(())
}

pub(super) fn install_bundle_methods(
    environment: &mut ClassEnvironment,
    methods: &mut Vec<Option<MethodProgram>>,
    root_count: usize,
    midlet: bool,
) -> Result<(), PrepareError> {
    if midlet {
        let method_id = methods.len();
        let mut constructor =
            bootstrap_super_constructor(environment.midp_id(MidpClass::Midlet), 1);
        constructor.access_flags = 0x0004;
        methods.push(Some(constructor));
        environment
            .class_mut(environment.midp_id(MidpClass::Midlet))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0004,
                program_method: Some(method_id),
            });
        let permission = MethodDeclaration {
            name: b"checkPermission".to_vec(),
            descriptor: b"(Ljava/lang/String;)I".to_vec(),
            access_flags: 0x0011,
            program_method: Some(methods.len()),
        };
        methods.push(Some(natives::build_method_program(
            crate::profile::natives::NativeId::MidletCheckPermission.in_vm(),
            environment.midp_id(MidpClass::Midlet),
            &permission,
            vec![ValueType::Reference(ClassId::String)],
            ReturnType::Int,
            false,
        )));
        environment
            .class_mut(environment.midp_id(MidpClass::Midlet))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .methods
            .push(permission);
    }
    if environment
        .class(environment.midp_id(MidpClass::MidletStateChangeException))
        .is_some()
    {
        let method_id = methods.len();
        methods.push(Some(bootstrap_super_constructor(
            environment.midp_id(MidpClass::MidletStateChangeException),
            root_count + 2,
        )));
        environment
            .class_mut(environment.midp_id(MidpClass::MidletStateChangeException))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(method_id),
            });
    }

    ui::register_methods(environment)?;
    if environment
        .class(environment.midp_id(MidpClass::Form))
        .is_some()
    {
        form_binding::register_methods(environment)?;
    }

    Ok(())
}
