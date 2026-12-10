// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

#[cfg(test)]
pub(in crate::execution) fn build_class_environment(
    class_files: &[ClassFile<'_>],
    allow_session_services: bool,
    midlet: bool,
    string_literals: &mut Vec<JavaString>,
) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
    build_class_environment_with_guest_count(
        class_files,
        class_files.len(),
        allow_session_services,
        midlet,
        string_literals,
    )
}

pub(in crate::execution) fn build_class_environment_with_guest_count(
    class_files: &[ClassFile<'_>],
    guest_class_count: usize,
    allow_session_services: bool,
    midlet: bool,
    string_literals: &mut Vec<JavaString>,
) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_VOLATILE: u16 = 0x0040;
    const ACC_BRIDGE: u16 = 0x0040;
    const ACC_TRANSIENT: u16 = 0x0080;
    const ACC_VARARGS: u16 = 0x0080;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_INTERFACE: u16 = 0x0200;
    const ACC_ABSTRACT: u16 = 0x0400;
    const ACC_STRICT: u16 = 0x0800;
    const ACC_SYNTHETIC: u16 = 0x1000;
    const ACC_ENUM: u16 = 0x4000;
    const CLASS_FLAGS: u16 =
        ACC_PUBLIC | ACC_FINAL | 0x0020 | ACC_INTERFACE | ACC_ABSTRACT | ACC_SYNTHETIC | ACC_ENUM;

    let limits = BundleLimits::for_midlet(midlet);
    if guest_class_count == 0 || guest_class_count > limits.classes {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("class bundle count limit"),
        ));
    }

    let mut environment = ClassEnvironment::bootstrap();
    environment.enable_lcdui_objects();
    environment.guest_class_count = guest_class_count;
    environment.library_field_count = class_files[guest_class_count..]
        .iter()
        .map(|class| class.fields.len())
        .sum();
    reference::register(&mut environment, class_files);
    let http_referenced = http_connection::referenced(class_files);
    byte_io::register_classes(&mut environment);
    if midlet && !http_referenced && references_midlet_platform_request(class_files) {
        environment.enable_connection_not_found_exception();
    }
    byte_input::register_classes(
        &mut environment,
        allow_session_services && class_reflection::resource_referenced(class_files),
    );
    reader::register(&mut environment);
    if writer::referenced(class_files) {
        writer::register(&mut environment);
    }
    if http_referenced {
        http_connection::register_classes(&mut environment);
    }
    checked_exception::register(&mut environment, class_files);
    if references(class_files, &[b"java/util/Enumeration"]) {
        environment.enable_enumeration();
    }
    command::register_classes(&mut environment);
    rms_binding::register_classes(&mut environment);
    class_reflection::register_classes(&mut environment);
    let media = allow_session_services && media::referenced(class_files);
    let media_listeners = media && media::listeners_referenced(class_files);
    boxed_integral::Kind::Long.register_if_used(&mut environment, class_files, media_listeners);
    boxed_integral::Kind::Int.register_if_used(&mut environment, class_files, false);
    boxed_integral::Kind::Byte.register_if_used(&mut environment, class_files, false);
    object_methods::register(&mut environment);
    if media {
        media::register(&mut environment, media_listeners);
    }
    standard_streams::register(&mut environment, class_files)?;
    let command_referenced = command::referenced_in_bundle(class_files);
    let command_object_referenced = command::command_object_referenced_in_bundle(class_files);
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
            form_binding::register_classes(&mut environment, item_state_listener);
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
    environment.guest_offset = environment.users.len();
    environment
        .users
        .try_reserve_exact(class_files.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (index, class) in class_files.iter().enumerate() {
        let name = class
            .class_name_bytes()
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if index < guest_class_count
            && midlet
            && (name.starts_with(b"java/") || name.starts_with(b"javax/"))
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if !is_supported_version(class.major_version, class.minor_version) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "class bundle requires version 45.x or 46.0 through 48.0",
                ),
            ));
        }
        if class.access_flags & !CLASS_FLAGS != 0
            || class.access_flags & ACC_FINAL != 0 && class.access_flags & ACC_ABSTRACT != 0
        {
            return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
        }
        if name.is_empty()
            || name.contains(&b'.')
            || name.contains(&b';')
            || name.contains(&b'[')
            || name.starts_with(b"/")
            || name.ends_with(b"/")
            || name.windows(2).any(|part| part == b"//")
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if environment.by_name.contains_key(name)
            || (index < guest_class_count
                && (name == DOUBLE_CLASS_NAME || name == FLOAT_CLASS_NAME))
            || name == SYSTEM_CLASS_NAME
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        let id = ClassId::User(
            u16::try_from(index + environment.guest_offset).map_err(|_| {
                error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("class bundle count limit"),
                )
            })?,
        );
        let is_interface = class.access_flags & ACC_INTERFACE != 0;
        if is_interface && class.access_flags & ACC_ABSTRACT == 0 {
            return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
        }
        environment.by_name.insert(name.to_vec(), id);
        let info = ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: class.access_flags,
            superclass: None,
            interfaces: Vec::new(),
            is_interface,
            is_abstract: class.access_flags & ACC_ABSTRACT != 0,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        };
        environment.users.push(info);
    }

    for (index, class) in class_files.iter().enumerate() {
        let id = ClassId::User((index + environment.guest_offset) as u16);
        let this_name = class.class_name_bytes().unwrap_or(b"<unknown>");
        let is_interface = environment.class(id).expect("inserted class").is_interface;
        let superclass = if class.super_class == 0 {
            None
        } else {
            let name = referenced_class_name(class, class.super_class, 0)?;
            let parent = environment.id_for_name(name).ok_or_else(|| {
                diagnostics::record_prepare_detail(format!(
                    "class '{}' extends missing class '{}'",
                    diagnostics::fmt_name(this_name),
                    diagnostics::fmt_name(name)
                ));
                error(0, PrepareErrorKind::InvalidClassReference)
            })?;
            if parent == ClassId::Reference || !class_is_accessible_from(&environment, parent, id) {
                diagnostics::record_prepare_detail(format!(
                    "class '{}' cannot access superclass '{}'",
                    diagnostics::fmt_name(this_name),
                    diagnostics::fmt_name(name)
                ));
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            if index < guest_class_count
                && (is_lcdui_object_class(parent, &environment)
                    || [
                        environment.midp_id(MidpClass::Display),
                        environment.midp_id(MidpClass::Displayable),
                    ]
                    .contains(&parent)
                    || [
                        environment.midp_id(MidpClass::Screen),
                        environment.midp_id(MidpClass::Item),
                    ]
                    .contains(&parent))
            {
                diagnostics::record_prepare_detail(format!(
                    "class '{}' cannot subclass platform class '{}'",
                    diagnostics::fmt_name(this_name),
                    diagnostics::fmt_name(name)
                ));
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("LCDUI platform subclassing unsupported"),
                ));
            }
            if is_interface {
                if parent != ClassId::Object {
                    return Err(error(0, PrepareErrorKind::InvalidClassReference));
                }
                None
            } else {
                if environment.class(parent).is_none_or(|parent| {
                    parent.is_interface || parent.access_flags & ACC_FINAL != 0
                }) {
                    return Err(error(0, PrepareErrorKind::InvalidClassReference));
                }
                Some(parent)
            }
        };
        if !is_interface && superclass.is_none() {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        let mut interfaces = Vec::new();
        interfaces
            .try_reserve_exact(class.interfaces.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for interface_index in &class.interfaces {
            let name = referenced_class_name(class, *interface_index, 0)?;
            let interface = environment.id_for_name(name).ok_or_else(|| {
                diagnostics::record_prepare_detail(format!(
                    "class '{}' implements missing interface '{}'",
                    diagnostics::fmt_name(this_name),
                    diagnostics::fmt_name(name)
                ));
                error(0, PrepareErrorKind::InvalidClassReference)
            })?;
            if !class_is_accessible_from(&environment, interface, id) {
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            if !environment
                .class(interface)
                .is_some_and(|info| info.is_interface)
            {
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            interfaces.push(interface);
        }
        let info = environment.class_mut(id).expect("inserted class");
        info.superclass = superclass;
        info.interfaces = interfaces;
    }

    bundle_hierarchy_order(&environment)?;
    environment.enable_typed_arrays();
    environment.enable_descriptor_arrays(class_files)?;

    let mut fields = Vec::new();
    let mut static_slot = if http_referenced {
        http_connection::ensure_fields(&mut environment, &mut fields, 0)?
    } else {
        0
    };
    for (class_index, class) in class_files.iter().enumerate() {
        let owner = ClassId::User((class_index + environment.guest_offset) as u16);
        let owner_name = class.class_name_bytes().unwrap_or(b"<unknown>");
        let class_fields_start = fields.len();
        // ByteArrayOutputStream's layout has always shared the bundle field quota.
        let counts_toward_limit =
            class_index < guest_class_count || owner_name == b"java/io/ByteArrayOutputStream";
        if counts_toward_limit
            && class.fields.len() > limits.fields.saturating_sub(class_fields_start)
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("field count limit"),
            ));
        }
        for member in &class.fields {
            let name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldName))?;
            validate_field_name_in(name, 0, midlet)?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))?;
            let value_type =
                lazy_link::parse_field_descriptor_in_mode(descriptor, &environment, midlet)
                    .ok_or_else(|| {
                        diagnostics::record_prepare_detail(format!(
                            "field '{}.{}:{}' uses unsupported or missing type",
                            diagnostics::fmt_name(owner_name),
                            diagnostics::fmt_name(name),
                            diagnostics::fmt_name(descriptor)
                        ));
                        error(
                            0,
                            PrepareErrorKind::UnsupportedMethod(
                                "field descriptor outside bundle subset",
                            ),
                        )
                    })?;
            let visibility = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;
            let allowed = visibility
                | ACC_STATIC
                | ACC_FINAL
                | ACC_VOLATILE
                | ACC_TRANSIENT
                | ACC_SYNTHETIC
                | ACC_ENUM;
            let final_volatile = ACC_FINAL | ACC_VOLATILE;
            if (member.access_flags & visibility).count_ones() > 1
                || member.access_flags & !allowed != 0
                || member.access_flags & final_volatile == final_volatile
            {
                return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
            }
            if environment
                .class(owner)
                .is_some_and(|info| info.is_interface)
                && member.access_flags != (ACC_PUBLIC | ACC_STATIC | ACC_FINAL)
            {
                return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
            }
            if fields[class_fields_start..]
                .iter()
                .any(|field: &FieldProgram| field.name == name && field.descriptor == descriptor)
            {
                return Err(error(0, PrepareErrorKind::DuplicateField));
            }
            let field_id = fields.len();
            let is_static = member.access_flags & ACC_STATIC != 0;
            let constant_value =
                field_constant_value(class, member, descriptor, is_static, string_literals)?;
            let slot = if is_static {
                let slot = static_slot;
                static_slot += 1;
                slot
            } else {
                0
            };
            fields.push(FieldProgram {
                owner,
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                value_type,
                constant_value,
                access_flags: member.access_flags,
                is_static,
                slot,
            });
            environment
                .class_mut(owner)
                .expect("known owner")
                .declared_fields
                .push(field_id);
        }
    }

    let mut declared_method_count = 0usize;
    for (class_index, class) in class_files.iter().enumerate() {
        let owner = ClassId::User((class_index + environment.guest_offset) as u16);
        let owner_is_interface = environment.class(owner).expect("known owner").is_interface;
        if class_index < guest_class_count {
            if class.methods.len() > limits.methods.saturating_sub(declared_method_count) {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("declared method count limit"),
                ));
            }
            declared_method_count += class.methods.len();
        }
        let mut declarations = Vec::new();
        declarations
            .try_reserve_exact(class.methods.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for member in &class.methods {
            let name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let name_kind = method_name_kind_in(name, 0, midlet)?;
            let is_constructor = name_kind == MethodNameKind::Constructor;
            if name_kind == MethodNameKind::ClassInitializer {
                if descriptor != b"()V" {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("class initializer descriptor"),
                    ));
                }
                if member.code.is_none() {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("missing Code"),
                    ));
                }
            } else if is_constructor {
                if owner_is_interface
                    || lazy_link::parse_reference_descriptor_in_mode(
                        descriptor,
                        &environment,
                        midlet,
                    )
                    .is_none_or(|(parameters, result)| {
                        result != ReturnType::Void
                            || parameter_local_slots(&parameters, true) > MAX_PARAMETER_SLOTS
                    })
                    || !matches!(
                        member.access_flags,
                        0 | ACC_PUBLIC | ACC_PROTECTED | ACC_PRIVATE
                    )
                    || member.code.is_none()
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod(
                            "constructor outside supported void subset",
                        ),
                    ));
                }
            } else if class_index >= guest_class_count && member.access_flags & ACC_NATIVE != 0 {
                let owner_name = environment.class_name(owner).expect("known bundle owner");
                if owner_is_interface
                    || member.code.is_some()
                    || parse_reference_descriptor_in(descriptor, &environment).is_none_or(
                        |(parameters, _)| {
                            parameter_local_slots(
                                &parameters,
                                member.access_flags & ACC_STATIC == 0,
                            ) > MAX_PARAMETER_SLOTS
                        },
                    )
                    || natives::NativeId::resolve(owner_name, name, descriptor).is_none()
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedNativeMethod(
                            "unregistered classlib native method",
                        ),
                    ));
                }
            } else if allow_session_services && member.access_flags & ACC_NATIVE != 0 {
                let owner_name = environment.class_name(owner).expect("known bundle owner");
                if owner_is_interface
                    || member.access_flags != (ACC_PUBLIC | ACC_STATIC | ACC_NATIVE)
                    || member.code.is_some()
                    || SessionService::resolve(owner_name, name, descriptor).is_none()
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedNativeMethod(
                            "native declaration outside session services",
                        ),
                    ));
                }
            } else {
                let signature =
                    lazy_link::parse_reference_descriptor_in_mode(descriptor, &environment, midlet)
                        .ok_or_else(|| {
                            error(
                                0,
                                PrepareErrorKind::UnsupportedMethod(
                                    "descriptor outside bundle subset",
                                ),
                            )
                        })?;
                if parameter_local_slots(&signature.0, member.access_flags & ACC_STATIC == 0)
                    > MAX_PARAMETER_SLOTS
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod(
                            "descriptor exceeds JVM parameter slots",
                        ),
                    ));
                }
                const VISIBILITY: u16 = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;
                const ALLOWED: u16 = VISIBILITY
                    | ACC_STATIC
                    | ACC_FINAL
                    | ACC_SYNCHRONIZED
                    | ACC_BRIDGE
                    | ACC_VARARGS
                    | ACC_ABSTRACT
                    | ACC_STRICT
                    | ACC_SYNTHETIC;
                if member.access_flags & !ALLOWED != 0
                    || (member.access_flags & VISIBILITY).count_ones() > 1
                {
                    return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
                }
                let is_abstract = member.access_flags & ACC_ABSTRACT != 0;
                if owner_is_interface {
                    if member.access_flags != (ACC_PUBLIC | ACC_ABSTRACT) || member.code.is_some() {
                        return Err(error(
                            0,
                            PrepareErrorKind::UnsupportedMethod(
                                "interfaces admit only public abstract methods",
                            ),
                        ));
                    }
                } else if is_abstract {
                    if member.access_flags & !VISIBILITY != ACC_ABSTRACT
                        || member.access_flags & ACC_PRIVATE != 0
                        || class.access_flags & ACC_ABSTRACT == 0
                        || member.code.is_some()
                    {
                        return Err(error(
                            0,
                            PrepareErrorKind::UnsupportedMethod(
                                "abstract methods require a public abstract class declaration",
                            ),
                        ));
                    }
                } else if member.code.is_none() {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("missing Code"),
                    ));
                }
            }
            if declarations.iter().any(|method: &MethodDeclaration| {
                method.name == name && method.descriptor == descriptor
            }) {
                return Err(error(0, PrepareErrorKind::AmbiguousMethod));
            }
            declarations.push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: if name_kind == MethodNameKind::ClassInitializer {
                    // JVMS Second Edition §4.6 ignores these flags except ACC_STRICT.
                    ACC_STATIC | (member.access_flags & 0x0800)
                } else {
                    member.access_flags
                },
                program_method: None,
            });
        }
        environment.class_mut(owner).expect("known owner").methods = declarations;
    }
    for class in &environment.users {
        for method in &class.methods {
            if method.name == b"<init>" || method.access_flags & (ACC_PRIVATE | ACC_STATIC) != 0 {
                continue;
            }
            let mut parent = class.superclass;
            while let Some(id) = parent {
                if environment
                    .declared_method(id, &method.name, &method.descriptor)
                    .is_some_and(|base| {
                        base.access_flags & (ACC_FINAL | ACC_STATIC | ACC_PRIVATE) == ACC_FINAL
                            && member_is_accessible_from(
                                &environment,
                                id,
                                base.access_flags,
                                class.id,
                            )
                    })
                {
                    return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
                }
                parent = environment.class(id).and_then(|info| info.superclass);
            }
        }
    }

    boxed_integral::install_fields(&mut environment, &mut fields, static_slot)?;
    reader::install_lock(&mut environment, &mut fields)?;
    writer::install_lock(&mut environment, &mut fields)?;
    reference::install_field(&mut environment, &mut fields)?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    if thread_referenced {
        java_thread::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if command_object_referenced {
        command::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    font::register_constants(class_files, &mut environment, &mut fields)?;
    if standard_streams::has_standard(&environment) {
        byte_io::ensure_fields(&mut environment, &mut fields, 0)?;
    } else {
        rebuild_instance_layouts(&mut environment, &mut fields)?;
    }
    standard_streams::install_fields(&mut environment, &mut fields)?;
    ui::displayable::install_displayable_fields(&mut environment, &mut fields, class_files)?;
    form_binding::install_item_fields(&mut environment, &mut fields)?;
    Ok((environment, fields))
}

pub(in crate::execution) fn rebuild_instance_layouts(
    environment: &mut ClassEnvironment,
    fields: &mut [FieldProgram],
) -> Result<(), PrepareError> {
    for index in bundle_hierarchy_order(environment)? {
        let info = &environment.users[index];
        let parent = info.superclass.and_then(|parent| environment.class(parent));
        let profile_backed_fields =
            info.profile_backed_fields || parent.is_some_and(|class| class.profile_backed_fields);
        let mut layout = parent.map_or_else(Vec::new, |parent| parent.instance_layout.clone());
        for &field_id in &info.declared_fields {
            let field = &mut fields[field_id];
            if !field.is_static {
                field.slot = layout.len();
                layout.push(field_id);
            }
        }
        let class = &mut environment.users[index];
        class.profile_backed_fields = profile_backed_fields;
        class.instance_field_count = layout.len();
        class.instance_layout = layout;
    }
    Ok(())
}

pub(in crate::execution) fn inherit_bootstrap_fields(
    environment: &mut ClassEnvironment,
    base: ClassId,
    subclasses: &[ClassId],
) {
    let Some(layout) = environment
        .class(base)
        .map(|info| info.instance_layout.clone())
    else {
        return;
    };
    for &subclass in subclasses {
        if let Some(info) = environment.class_mut(subclass) {
            debug_assert!(info.instance_layout.is_empty());
            info.instance_field_count = layout.len();
            info.instance_layout.clone_from(&layout);
        }
    }
}
