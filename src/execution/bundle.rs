// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[cfg(test)]
pub(super) fn build_class_environment(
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

pub(super) fn build_class_environment_with_guest_count(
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
    environment.guest_class_count = guest_class_count;
    vector::register(&mut environment, class_files);
    hashtable::register(&mut environment, class_files);
    if random::referenced(class_files) {
        environment.enable_random();
    }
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
    input_stream_reader::register(&mut environment);
    if writer::referenced(class_files) {
        writer::register(&mut environment);
    }
    data_input::register(&mut environment);
    data_output::register(&mut environment);
    if http_referenced {
        http_connection::register_classes(&mut environment);
    }
    checked_exception::register(&mut environment, class_files);
    if form::references(class_files, &[b"java/util/Enumeration"]) {
        environment.enable_enumeration();
        vector::enumeration::register(&mut environment, class_files);
    }
    command::register_classes(&mut environment);
    rms_binding::register_classes(&mut environment);
    rms_enumeration::register_classes(&mut environment);
    class_reflection::register_classes(&mut environment);
    timer::register(&mut environment);
    let media = allow_session_services && media::referenced(class_files);
    let media_listeners = media && media::listeners_referenced(class_files);
    boxed_integral::Kind::Long.register_if_used(&mut environment, class_files, media_listeners);
    boxed_integral::Kind::Int.register_if_used(&mut environment, class_files, false);
    boxed_integral::Kind::Byte.register_if_used(&mut environment, class_files, false);
    object_methods::register(&mut environment);
    if media {
        media::register(&mut environment, media_listeners);
    }
    print_stream::register(&mut environment, class_files)?;
    let command_referenced = command::referenced_in_bundle(class_files);
    let command_object_referenced = command::command_object_referenced_in_bundle(class_files);
    let lists = midlet && form::references(class_files, &[list::NAME]);
    let (form_referenced, text_fields, choices, alerts) = if midlet {
        form::referenced_in_bundle(class_files)
    } else {
        (false, false, false, false)
    };
    let layer_referenced = layer_sprite::references_layer(class_files);
    let sprite_referenced = layer_sprite::references_sprite(class_files);
    if midlet
        && (command_referenced
            || form_referenced
            || lists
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
        if form_referenced || lists {
            form_binding::register_classes(&mut environment, text_fields, choices || lists, alerts);
        }
        if lists {
            list::register_class(&mut environment);
        }
    }
    if layer_referenced || sprite_referenced {
        layer_sprite::register_classes(&mut environment, sprite_referenced);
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
        let id = ClassId::User(u16::try_from(index).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("class bundle count limit"),
            )
        })?);
        let is_interface = class.access_flags & ACC_INTERFACE != 0;
        if is_interface && class.access_flags & ACC_ABSTRACT == 0 {
            return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
        }
        environment.by_name.insert(name.to_vec(), id);
        environment.users.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: class.access_flags,
            superclass: None,
            interfaces: Vec::new(),
            is_interface,
            is_abstract: class.access_flags & ACC_ABSTRACT != 0,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }

    for (index, class) in class_files.iter().enumerate() {
        let id = ClassId::User(index as u16);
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
                && (is_lcdui_object_class(parent)
                    || matches!(parent, ClassId::Display | ClassId::Displayable)
                    || matches!(parent, ClassId::Screen | ClassId::Item))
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
        let owner = ClassId::User(class_index as u16);
        let owner_name = class.class_name_bytes().unwrap_or(b"<unknown>");
        let class_fields_start = fields.len();
        if class_index < guest_class_count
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
            validate_field_name(name, 0)?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))?;
            let value_type = parse_field_descriptor(descriptor, &environment).ok_or_else(|| {
                diagnostics::record_prepare_detail(format!(
                    "field '{}.{}:{}' uses unsupported or missing type",
                    diagnostics::fmt_name(owner_name),
                    diagnostics::fmt_name(name),
                    diagnostics::fmt_name(descriptor)
                ));
                error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("field descriptor outside bundle subset"),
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
        let owner = ClassId::User(class_index as u16);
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
            let name_kind = method_name_kind(name, 0)?;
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
                    || parse_reference_descriptor_in(descriptor, &environment)
                        .is_none_or(|(_, result)| result != ReturnType::Void)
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
                    || parse_reference_descriptor_in(descriptor, &environment).is_none()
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
                let signature = parse_reference_descriptor_in(descriptor, &environment)
                    .ok_or_else(|| {
                        error(
                            0,
                            PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset"),
                        )
                    })?;
                let _ = signature;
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
    vector::install_fields(&mut environment, &mut fields)?;
    hashtable::install_fields(&mut environment, &mut fields)?;
    vector::enumeration::install_fields(&mut environment, &mut fields)?;
    let input_stream_reader_referenced = input_stream_reader::referenced(class_files);
    reader::install_lock(
        &mut environment,
        &mut fields,
        input_stream_reader_referenced,
    )?;
    input_stream_reader::install_fields(
        &mut environment,
        &mut fields,
        input_stream_reader_referenced,
    )?;
    writer::install_lock(&mut environment, &mut fields)?;
    reference::install_field(&mut environment, &mut fields)?;
    layer_sprite::install_fields(&mut environment, &mut fields)?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    if thread_referenced {
        java_thread::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if command_object_referenced || alerts || lists {
        command::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if alerts {
        alert_constants::register(&mut environment, &mut fields)?;
    }
    if lists {
        list::register_constant(&mut environment, &mut fields)?;
    }
    font::register_constants(class_files, &mut environment, &mut fields)?;
    let allocates_byte_array_output = class_files.iter().enumerate().any(|(index, class)| {
        let references_class = class.constant_pool.iter().any(|constant| {
            matches!(constant, Constant::Class { name_index }
                if class.utf8_bytes(*name_index)
                    == Some(b"java/io/ByteArrayOutputStream".as_slice()))
        });
        references_class
            && class.methods.iter().any(|member| {
                let (Some(code), Some(descriptor)) = (
                    member.code.as_ref(),
                    class.utf8_bytes(member.descriptor_index),
                ) else {
                    return false;
                };
                let Some((parameters, return_type)) =
                    parse_reference_descriptor_in(descriptor, &environment)
                else {
                    return false;
                };
                MethodProgram::decode_typed_with_admission(
                    code,
                    parameters,
                    return_type,
                    ClassId::User(index as u16),
                    class.utf8_bytes(member.name_index) == Some(b"<init>".as_slice()),
                    OpcodeAdmission {
                        calls: true,
                        references: true,
                        monitors: true,
                        large_methods: midlet,
                    },
                    member.access_flags & ACC_STATIC != 0,
                )
                .is_ok_and(|method| {
                    method.instructions.iter().any(|instruction| {
                        matches!(instruction.op, Op::New(cp)
                            if referenced_class_name(class, cp, instruction.pc).ok()
                                == Some(b"java/io/ByteArrayOutputStream".as_slice()))
                    })
                })
            })
    });
    if print_stream::has_standard(&environment)
        || allocates_byte_array_output
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::ByteArrayOutputStream))
        || fields.iter().any(|field| {
            matches!(
                field.value_type,
                ValueType::Reference(ClassId::ByteArrayOutputStream)
            )
        })
    {
        byte_io::ensure_fields(&mut environment, &mut fields, 0)?;
    } else {
        rebuild_instance_layouts(&mut environment, &mut fields)?;
    }
    print_stream::install_fields(&mut environment, &mut fields)?;
    if media
        || class_files.iter().any(|class| {
            class.constant_pool.iter().any(|constant| {
                matches!(
                    constant, Constant::Class { name_index }
                        if class.utf8_bytes(*name_index) == Some(byte_input::BUFFER_NAME)
                )
            })
        })
    {
        byte_input::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            matches!(
                constant, Constant::Class { name_index }
                    if class.utf8_bytes(*name_index) == Some(data_input::STREAM_NAME)
            )
        })
    }) {
        data_input::ensure_field(&mut environment, &mut fields, 0)?;
    }
    if class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            matches!(
                constant, Constant::Class { name_index }
                    if class.utf8_bytes(*name_index) == Some(data_output::STREAM_NAME)
            )
        })
    }) {
        data_output::ensure_field(&mut environment, &mut fields, 0)?;
    }
    if timer::referenced(class_files) {
        timer::enable_fields(&mut environment, &mut fields)?;
    }
    ui::displayable::install_displayable_fields(&mut environment, &mut fields, class_files)?;
    form_binding::install_item_fields(&mut environment, &mut fields)?;
    Ok((environment, fields))
}

pub(super) fn rebuild_instance_layouts(
    environment: &mut ClassEnvironment,
    fields: &mut [FieldProgram],
) -> Result<(), PrepareError> {
    for index in bundle_hierarchy_order(environment)? {
        let info = &environment.users[index];
        let mut layout = info
            .superclass
            .and_then(|parent| environment.class(parent))
            .map_or_else(Vec::new, |parent| parent.instance_layout.clone());
        for &field_id in &info.declared_fields {
            let field = &mut fields[field_id];
            if !field.is_static {
                field.slot = layout.len();
                layout.push(field_id);
            }
        }
        let class = &mut environment.users[index];
        class.instance_field_count = layout.len();
        class.instance_layout = layout;
    }
    Ok(())
}

pub(super) fn inherit_bootstrap_fields(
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

pub(super) fn prepare_bundle_program(
    class_files: &[ClassFile<'_>],
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
) -> Result<IntProgram, PrepareError> {
    let classlib_buffers = classlib::collect_needed_classes(class_files)?;
    if classlib_buffers.is_empty() {
        return prepare_bundle_program_inner(
            class_files,
            class_files.len(),
            roots,
            callbacks,
            mode,
        );
    }
    let mut all_classes: Vec<ClassFile<'_>> =
        Vec::with_capacity(class_files.len() + classlib_buffers.len());
    all_classes.extend(class_files.iter().cloned());
    for bytes in &classlib_buffers {
        let parsed = parse_class(bytes).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid classlib class"),
            )
        })?;
        all_classes.push(parsed);
    }
    prepare_bundle_program_inner(&all_classes, class_files.len(), roots, callbacks, mode)
}

fn prepare_bundle_program_inner(
    class_files: &[ClassFile<'_>],
    guest_class_count: usize,
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
) -> Result<IntProgram, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SUPER: u16 = 0x0020;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;

    if roots.is_empty() || guest_class_count == 0 {
        return Err(error(0, PrepareErrorKind::MethodNotFound));
    }
    diagnostics::clear_prepare_detail();
    let midlet = mode == BundleMode::MidletSession;
    let constructor_launch = matches!(
        mode,
        BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let allow_session_services = matches!(
        mode,
        BundleMode::Session | BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let mut string_literals = Vec::new();
    let (mut environment, mut fields) = build_class_environment_with_guest_count(
        class_files,
        guest_class_count,
        allow_session_services,
        midlet,
        &mut string_literals,
    )?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    let mut root_members = Vec::new();
    let mut root_ids = Vec::new();
    let mut seen_roots = BTreeMap::new();
    root_members
        .try_reserve_exact(roots.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (class_name, name, descriptor) in roots {
        if !constructor_launch
            && (*descriptor != b"()I"
                || method_name_kind(name, 0)? != MethodNameKind::Ordinary
                || seen_roots
                    .insert((*class_name, *name, *descriptor), ())
                    .is_some())
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "root must be a unique public static ()I method",
                ),
            ));
        }
        let owner = environment
            .id_for_name(class_name)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        let info = environment
            .class(owner)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if info.access_flags & ACC_PUBLIC == 0 {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("entry class must be public"),
            ));
        }
        if midlet && !environment.is_class_assignable(owner, ClassId::Midlet) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a MIDlet subclass"),
            ));
        }
        if constructor_launch
            && (!matches!(owner, ClassId::User(_))
                || info.is_abstract
                || info.is_interface
                || environment.is_throwable(owner))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a concrete application class"),
            ));
        }
        let member_index = info
            .methods
            .iter()
            .position(|method| method.name == *name && method.descriptor == *descriptor)
            .ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
        let declaration = &info.methods[member_index];
        let required_access = if constructor_launch {
            ACC_PUBLIC
        } else {
            ACC_PUBLIC | ACC_STATIC
        };
        if declaration.access_flags
            & (ACC_PUBLIC | ACC_STATIC | ACC_ABSTRACT | ACC_SYNCHRONIZED | ACC_NATIVE)
            != required_access
            || info.is_interface
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch method has unsupported access flags"),
            ));
        }
        root_members.push((owner, member_index));
    }

    let object_constructor = MethodProgram {
        instructions: vec![Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        code_len: 1,
        max_stack: 0,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Object,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let throwable_constructor = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(1),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Throwable,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let mut methods = vec![None, Some(object_constructor), Some(throwable_constructor)];
    let mut method_ids = BTreeMap::<(ClassId, usize), usize>::new();
    let mut pending = VecDeque::new();
    for (position, (owner, member_index)) in root_members.iter().copied().enumerate() {
        let method_id = if position == 0 {
            0
        } else {
            methods.push(None);
            methods.len() - 1
        };
        method_ids.insert((owner, member_index), method_id);
        pending.push_back((owner, member_index));
        root_ids.push(method_id);
    }
    register_bootstrap_constructors(&mut environment, roots.len());
    methods.push(Some(bootstrap_super_constructor(ClassId::Exception, 2)));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::RuntimeException,
        roots.len() + 2,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NullPointerException,
        roots.len() + 3,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalMonitorStateException,
        roots.len() + 3,
    )));
    if midlet {
        let method_id = methods.len();
        let mut constructor = bootstrap_super_constructor(ClassId::Midlet, 1);
        constructor.access_flags = 0x0004;
        methods.push(Some(constructor));
        environment
            .class_mut(ClassId::Midlet)
            .expect("MIDlet bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0004,
                program_method: Some(method_id),
            });
    }
    if environment
        .class(ClassId::MidletStateChangeException)
        .is_some()
    {
        let method_id = methods.len();
        methods.push(Some(bootstrap_super_constructor(
            ClassId::MidletStateChangeException,
            roots.len() + 2,
        )));
        environment
            .class_mut(ClassId::MidletStateChangeException)
            .expect("MIDletStateChangeException bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(method_id),
            });
    }

    ui::register_methods(&mut environment);
    if environment.class(ClassId::Form).is_some() {
        form_binding::register_methods(&mut environment);
    }

    for ((owner, member_index), method_id) in &method_ids {
        let declaration = environment
            .class_mut(*owner)
            .and_then(|class| class.methods.get_mut(*member_index))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
        declaration.program_method = Some(*method_id);
    }

    let mut call_sites = Vec::new();
    let mut stack_maps = BTreeMap::new();
    let mut user_method_count = root_members.len();
    let mut reflection_callers = std::collections::BTreeSet::new();
    let mut queue = BundleMethodQueue {
        class_files,
        environment: &mut environment,
        methods: &mut methods,
        queued: &mut pending,
        method_ids: &mut method_ids,
        user_method_count: &mut user_method_count,
        fields: &mut fields,
        call_sites: &mut call_sites,
    };
    if thread_referenced {
        java_thread::prepare_run_methods(&mut queue, 0)?;
    }
    for &(owner, _) in &root_members {
        class_init::enqueue(owner, &mut queue)?;
    }
    for callback in callbacks {
        let (owner, member_index) = callback_member(queue.environment, callback)?;
        enqueue_bundle_method(owner, member_index, &mut queue, 0)?;
    }
    let canvas_classes = queue
        .environment
        .users
        .iter()
        .filter(|c| {
            !c.is_abstract
                && !c.is_interface
                && queue.environment.is_assignable(c.id, ClassId::Canvas)
        })
        .map(|c| c.id)
        .collect::<Vec<_>>();
    for &class in &canvas_classes {
        for &(name, descriptor) in ui::CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, class, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            enqueue_bundle_method(owner, index, &mut queue, 0)?;
        }
    }
    ui::prepare_listeners(&mut queue, ClassId::CommandListener, command::ACTION)?;
    ui::prepare_listeners(
        &mut queue,
        ClassId::ItemStateListener,
        form_binding::ITEM_STATE_CHANGED,
    )?;
    if ui::references_call_serially(class_files) {
        ui::prepare_listeners(&mut queue, ClassId::Runnable, (b"run", b"()V"))?;
    }
    let mut pointer_canvases = allow_session_services.then_some(canvas_classes);
    let mut media_listeners = media::uses_listeners(&environment);
    loop {
        let Some((owner, member_index)) = pending.pop_front() else {
            // Append these callbacks after the existing method closure to
            // preserve method identities used by older checkpoints.
            let mut queue = BundleMethodQueue {
                class_files,
                environment: &mut environment,
                methods: &mut methods,
                queued: &mut pending,
                method_ids: &mut method_ids,
                user_method_count: &mut user_method_count,
                fields: &mut fields,
                call_sites: &mut call_sites,
            };
            if let Some(canvases) = pointer_canvases.take() {
                ui::prepare_pointer_callbacks(&mut queue, &canvases)?;
            } else if std::mem::take(&mut media_listeners) {
                ui::prepare_listeners(&mut queue, ClassId::PlayerListener, media::UPDATE)?;
            } else {
                break;
            }
            continue;
        };
        let method_id = *method_ids
            .get(&(owner, member_index))
            .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        let class_index = match owner {
            ClassId::User(index) => usize::from(index),
            _ => unreachable!(),
        };
        let class = &class_files[class_index];
        let member = &class.methods[member_index];
        let mut method_diag = diagnostics::MethodContextGuard::new(
            class,
            class.utf8_bytes(member.name_index).unwrap_or(b"<unknown>"),
            class
                .utf8_bytes(member.descriptor_index)
                .unwrap_or(b"<unknown>"),
        );
        let declaration = &environment.class(owner).expect("known owner").methods[member_index];
        let is_constructor = declaration.name == b"<init>";
        let is_static = declaration.access_flags & ACC_STATIC != 0;
        if declaration.access_flags & ACC_NATIVE != 0 {
            if environment.is_bootstrap_class(owner) {
                let owner_name = environment.class_name(owner).expect("known native owner");
                let native_id = natives::NativeId::resolve(
                    owner_name,
                    &declaration.name,
                    &declaration.descriptor,
                )
                .ok_or_else(|| {
                    error(
                        0,
                        PrepareErrorKind::UnsupportedNativeMethod(
                            "unregistered classlib native method",
                        ),
                    )
                })?;
                let (parameters, return_type) =
                    parse_reference_descriptor_in(&declaration.descriptor, &environment)
                        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
                methods[method_id] = Some(natives::build_method_program(
                    native_id,
                    owner,
                    declaration,
                    parameters,
                    return_type,
                    is_static,
                ));
                method_diag.finish();
                continue;
            }
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("native methods are unsupported"),
            ));
        }
        if declaration.access_flags & ACC_SYNCHRONIZED != 0 && is_constructor {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("synchronized constructors are unsupported"),
            ));
        }
        let (parameters, return_type, catch_classes) = bundle_method_shape(
            class,
            member,
            &environment,
            owner,
            is_static,
            is_constructor,
        )?;
        let code = member.code.as_ref().expect("checked Code");
        let stack_map = stack_map::attribute(class, code)?;
        let mut method = MethodProgram::decode_typed_with_admission(
            code,
            parameters,
            return_type,
            owner,
            is_constructor,
            OpcodeAdmission {
                calls: true,
                references: true,
                monitors: mode != BundleMode::Singleton,
                large_methods: midlet,
            },
            is_static,
        )?;
        method.access_flags = declaration.access_flags;
        method.name = declaration.name.clone();
        method.descriptor = declaration.descriptor.clone();
        let initializes_interface = method.name == b"<clinit>";
        let mut active_classes = std::collections::BTreeSet::new();
        if method.exception_handlers.len() != catch_classes.len() {
            return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
        }
        for (handler, catch_class) in method.exception_handlers.iter_mut().zip(catch_classes) {
            handler.catch_class = catch_class;
        }

        for instruction in &mut method.instructions {
            method_diag.set_instruction(instruction.pc, instruction.op);
            match instruction.op {
                Op::LoadConstant(cp) => {
                    instruction.op = match class.constant_pool.get(cp as usize) {
                        Some(Constant::Integer(value)) => Op::Push(*value),
                        Some(Constant::String { .. }) => {
                            strings::literal(class, cp, &mut string_literals, instruction.pc)?
                        }
                        Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                        Some(Constant::Class { .. }) => {
                            let name = referenced_class_name(class, cp, instruction.pc)?;
                            let target = environment.id_for_name(name).ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                            })?;
                            class_reflection::ensure_field(
                                &mut environment,
                                &mut fields,
                                instruction.pc,
                            )?;
                            Op::ClassCall(class_reflection::ClassCall::Literal(target))
                        }
                        _ => {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstantReference,
                            ))
                        }
                    };
                }
                Op::WideConstant(cp) => {
                    instruction.op = match class.constant_pool.get(cp as usize) {
                        Some(Constant::Long(value)) => Op::PushLong(*value),
                        Some(Constant::Double(bits)) => Op::PushDouble(*bits),
                        _ => {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstantReference,
                            ))
                        }
                    };
                }
                Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let target = environment.id_for_name(name).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                    })?;
                    if !class_is_accessible_from(&environment, target, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    instruction.op = if matches!(instruction.op, Op::CheckCastConstant(_)) {
                        Op::CheckCast(target)
                    } else {
                        Op::InstanceOf(target)
                    };
                }
                Op::New(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let allocated = environment.id_for_name(name).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                    })?;
                    if !class_is_accessible_from(&environment, allocated, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    let info = environment.class(allocated).expect("resolved class");
                    if midlet && environment.is_class_assignable(allocated, ClassId::Midlet) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "guest MIDlet creation unsupported",
                            ),
                        ));
                    }
                    if info.is_interface
                        || info.is_abstract
                        || matches!(
                            allocated,
                            ClassId::Class
                                | ClassId::Math
                                | ClassId::PcmPlayer
                                | ClassId::MediaManager
                        )
                        || is_array_class(allocated)
                        || is_lcdui_object_class(allocated)
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    if byte_io::is_class(allocated) {
                        byte_io::ensure_fields(&mut environment, &mut fields, instruction.pc)?;
                    }
                    instruction.op = Op::AllocateObject(allocated);
                    active_classes.insert(allocated);
                }
                Op::NewReferenceArrayConstant(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let component = environment
                        .id_for_name(name)
                        .filter(|component| {
                            class_is_accessible_from(&environment, *component, owner)
                        })
                        .ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                        })?;
                    let array =
                        environment
                            .prepare_anewarray(component, name)?
                            .ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "anewarray component outside supported array dimensions",
                                    ),
                                )
                            })?;
                    instruction.op = if array == ClassId::ObjectArray {
                        Op::NewArray(ArrayKind::Reference)
                    } else {
                        Op::NewTypedArray(array)
                    };
                }
                Op::NewMultiArrayConstant { index, dimensions } => {
                    let at = instruction.pc;
                    let name = referenced_class_name(class, index, at)?;
                    let target = environment
                        .id_for_name(name)
                        .filter(|&id| {
                            is_array_class(id) && class_is_accessible_from(&environment, id, owner)
                        })
                        .ok_or_else(|| error(at, PrepareErrorKind::InvalidClassReference))?;
                    if dimensions == 0 || usize::from(dimensions) > multi_array::rank(name) {
                        return Err(error(at, PrepareErrorKind::InvalidClassReference));
                    }
                    instruction.op = Op::NewMultiArray {
                        class: target,
                        dimensions,
                    };
                }
                Op::GetField(cp, _)
                | Op::PutField(cp, _)
                | Op::GetStatic(cp)
                | Op::PutStatic(cp) => {
                    let (field_owner_name, name, descriptor) =
                        field_reference(class, cp as u16, instruction.pc)?;
                    if field_owner_name == math::CLASS_NAME {
                        instruction.op =
                            math::read_constant(instruction.op, name, descriptor, instruction.pc)?;
                        continue;
                    }
                    if let Some(stroke) = lcdui::stroke_constant(field_owner_name, name, descriptor)
                    {
                        if !matches!(instruction.op, Op::GetStatic(_)) {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidFieldReference,
                            ));
                        }
                        instruction.op = Op::Push(stroke);
                        continue;
                    }
                    let field_owner =
                        environment.id_for_name(field_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                        })?;
                    if !class_is_accessible_from(&environment, field_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let field_id =
                        match environment.resolve_field(&fields, field_owner, name, descriptor) {
                            Some(field_id) => field_id,
                            None => java_thread::resolve_priority_constant(
                                &mut environment,
                                &mut fields,
                                field_owner,
                                name,
                                descriptor,
                                instruction.pc,
                            )?
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedField)
                            })?,
                        };
                    let field = &fields[field_id];
                    let is_static = matches!(instruction.op, Op::GetStatic(_) | Op::PutStatic(_));
                    let is_write = matches!(instruction.op, Op::PutField(..) | Op::PutStatic(_));
                    if field.is_static != is_static
                        || !member_is_accessible_from(
                            &environment,
                            field.owner,
                            field.access_flags,
                            owner,
                        )
                        || (is_write && field.access_flags & ACC_FINAL != 0 && field.owner != owner)
                        || (is_write
                            && is_static
                            && !initializes_interface
                            && environment
                                .class(field.owner)
                                .is_some_and(|class| class.is_interface))
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    if is_static {
                        active_classes.insert(field.owner);
                    }
                    instruction.op = match instruction.op {
                        Op::GetField(..) => Op::GetField(field_id, field_owner),
                        Op::PutField(..) => Op::PutField(field_id, field_owner),
                        Op::GetStatic(_) => Op::GetStatic(field_id),
                        Op::PutStatic(_) => Op::PutStatic(field_id),
                        _ => unreachable!(),
                    };
                }
                Op::Invoke(cp) => {
                    let (target_owner, name, descriptor) =
                        method_reference(class, cp, instruction.pc)?;
                    if let Some(call) = MathCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::Math(call);
                        continue;
                    }
                    if let Some(call) = DoubleTextCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::DoubleText(call);
                        continue;
                    }
                    if let Some(call) = FloatTextCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::FloatText(call);
                        continue;
                    }
                    if let Some(call) = StringCall::resolve_static(target_owner, name, descriptor) {
                        instruction.op = Op::StringCall(call);
                        continue;
                    }
                    if strings::resolves_object_value(target_owner, name, descriptor) {
                        let mut queue = BundleMethodQueue {
                            class_files,
                            environment: &mut environment,
                            methods: &mut methods,
                            queued: &mut pending,
                            method_ids: &mut method_ids,
                            user_method_count: &mut user_method_count,
                            fields: &mut fields,
                            call_sites: &mut call_sites,
                        };
                        instruction.op = Op::Call(strings::enqueue_object_value(
                            &mut queue,
                            &mut string_literals,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if let Some(call) = ScalarBitsCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::ScalarBits(call);
                        continue;
                    }
                    if let Some(call) =
                        boxed_integral::Call::resolve(target_owner, name, descriptor, true)
                    {
                        instruction.op = Op::BoxedIntegral(call);
                        continue;
                    }
                    if let Some(call) = ClassCall::resolve_static(target_owner, name, descriptor) {
                        class_reflection::ensure_field(
                            &mut environment,
                            &mut fields,
                            instruction.pc,
                        )?;
                        instruction.op = Op::ClassCall(call);
                        continue;
                    }
                    if let Some(call) = http_connection::open_call(target_owner, name, descriptor) {
                        if !allow_session_services {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "HTTP connections require a package session",
                                ),
                            ));
                        }
                        instruction.op = Op::HttpCall(call);
                        continue;
                    }
                    if let Some(call) = RmsCall::resolve(target_owner, name, descriptor, true) {
                        if call == RmsCall::EnumerateRecords {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            instruction.op = Op::Call(rms_enumeration::enqueue_factory(
                                &mut queue,
                                instruction.pc,
                            )?);
                        } else {
                            instruction.op = Op::RmsCall(call);
                        }
                        continue;
                    }
                    if image_stream::resolves(target_owner, name, descriptor) {
                        let mut queue = BundleMethodQueue {
                            class_files,
                            environment: &mut environment,
                            methods: &mut methods,
                            queued: &mut pending,
                            method_ids: &mut method_ids,
                            user_method_count: &mut user_method_count,
                            fields: &mut fields,
                            call_sites: &mut call_sites,
                        };
                        instruction.op =
                            Op::Call(image_stream::enqueue(&mut queue, instruction.pc)?);
                        continue;
                    }
                    if let Some(call) = LcduiCall::resolve(target_owner, name, descriptor, true) {
                        instruction.op = Op::Lcdui(call);
                        continue;
                    }
                    if is_system_arraycopy(target_owner, name, descriptor) {
                        instruction.op = Op::ArrayCopy;
                        continue;
                    }
                    if is_system_gc(target_owner, name, descriptor)
                        && matches!(
                            environment.id_for_name(target_owner),
                            None | Some(ClassId::System)
                        )
                    {
                        instruction.op = Op::SystemGc;
                        continue;
                    }
                    if (target_owner, name, descriptor)
                        == (b"java/lang/System".as_slice(), b"currentTimeMillis", b"()J")
                        && matches!(
                            environment.id_for_name(target_owner),
                            None | Some(ClassId::System)
                        )
                    {
                        if !allow_session_services {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "System.currentTimeMillis requires a package session",
                                ),
                            ));
                        }
                        instruction.op = Op::CurrentTimeMillis;
                        continue;
                    }
                    if let Some(call) = SystemCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::SystemCall(call);
                        continue;
                    }
                    if midlet
                        && device_control::resolves(target_owner, name, descriptor)
                        && environment.id_for_name(target_owner).is_none()
                    {
                        instruction.op = Op::SetBacklight(device_control::level_slot(
                            &environment,
                            &mut fields,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if midlet
                        && target_owner == b"com/nokia/mid/ui/DeviceControl"
                        && environment.id_for_name(target_owner).is_none()
                    {
                        if let Some(native_id) =
                            natives::NativeId::resolve(target_owner, name, descriptor)
                        {
                            let target_id = natives::inline_static_target(
                                native_id,
                                name,
                                descriptor,
                                &environment,
                                &mut methods,
                                instruction.pc,
                            )?;
                            instruction.op = Op::Call(target_id);
                            continue;
                        }
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let (declaring_owner, target_index) =
                        resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedMethod)
                            })?;
                    if declaring_owner == ClassId::RecordStore {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "RecordStore calls require the exact API owner",
                            ),
                        ));
                    }
                    let target = &environment
                        .class(declaring_owner)
                        .expect("declaring class")
                        .methods[target_index];
                    check_guest_method_access(
                        &environment,
                        declaring_owner,
                        target,
                        owner,
                        instruction.pc,
                    )?;
                    if target.access_flags & ACC_STATIC == 0 {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if target.access_flags & ACC_NATIVE != 0 {
                        let owner_name = environment
                            .class_name(declaring_owner)
                            .expect("known native owner");
                        if environment.is_bootstrap_class(declaring_owner)
                            && natives::NativeId::resolve(owner_name, name, descriptor).is_some()
                        {
                            // Fall through to enqueue and invoke the registered classlib native wrapper.
                        } else {
                            let service = SessionService::resolve(owner_name, name, descriptor)
                                .ok_or_else(|| {
                                    error(instruction.pc, PrepareErrorKind::InvalidNativeMethod)
                                })?;
                            instruction.op = Op::SessionCall(service);
                            continue;
                        }
                    }
                    let target_id = match target.program_method {
                        Some(id) => id,
                        None => {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            enqueue_bundle_method(
                                declaring_owner,
                                target_index,
                                &mut queue,
                                instruction.pc,
                            )
                        }?,
                    };
                    instruction.op = Op::Call(target_id);
                    active_classes.insert(declaring_owner);
                }
                Op::InvokeSpecial(cp) => {
                    let BundleMethodReference {
                        owner: target_owner_name,
                        name,
                        descriptor,
                        interface: interface_ref,
                    } = bundle_method_reference(class, cp, instruction.pc)?;
                    if interface_ref {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_class = environment.class(symbolic_owner).expect("symbolic owner");
                    if symbolic_class.is_interface {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if symbolic_owner == ClassId::String && name == b"<init>" {
                        instruction.op = Op::Call(strings::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::StringBuffer && name == b"<init>" {
                        instruction.op = Op::Call(string_buffer::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::Command && name == b"<init>" {
                        instruction.op = Op::Call(command::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::NumberFormatException
                        && name == b"<init>"
                        && descriptor == b"()V"
                    {
                        instruction.op = Op::Call(number_format_exception_constructor_target(
                            &mut environment,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if name == b"<init>" {
                        if parse_reference_descriptor_in(descriptor, &environment)
                            .is_none_or(|(_, result)| result != ReturnType::Void)
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstructor,
                            ));
                        }
                        let declaration =
                            environment.declared_method(symbolic_owner, name, descriptor);
                        if let Some(method) = declaration {
                            if is_protected_method(method.access_flags)
                                && !same_runtime_package(&environment, symbolic_owner, owner)
                                && (!is_constructor
                                    || !environment
                                        .is_constructor_delegation(owner, symbolic_owner))
                            {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "protected constructor requires superclass initialization",
                                    ),
                                ));
                            }
                            if !member_is_accessible_from(
                                &environment,
                                symbolic_owner,
                                method.access_flags,
                                owner,
                            ) {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidConstructor,
                                ));
                            }
                        }
                        let target = if let Some(id) =
                            declaration.and_then(|method| method.program_method)
                        {
                            id
                        } else if let Some(member_index) =
                            environment.class(symbolic_owner).and_then(|info| {
                                info.methods.iter().position(|method| {
                                    method.name == name && method.descriptor == descriptor
                                })
                            })
                        {
                            {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                enqueue_bundle_method(
                                    symbolic_owner,
                                    member_index,
                                    &mut queue,
                                    instruction.pc,
                                )
                            }?
                        } else if descriptor == b"()V"
                            && superclass(symbolic_owner) == Some(ClassId::RuntimeException)
                        {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            ensure_runtime_exception_constructor(
                                &mut queue,
                                symbolic_owner,
                                instruction.pc,
                            )?
                        } else if !matches!(symbolic_owner, ClassId::User(_))
                            && environment.is_throwable(symbolic_owner)
                            && (descriptor == b"()V"
                                || descriptor == b"(Ljava/lang/String;)V"
                                || (matches!(
                                    symbolic_owner,
                                    ClassId::ArrayIndexOutOfBoundsException
                                        | ClassId::StringIndexOutOfBoundsException
                                ) && descriptor == b"(I)V"))
                        {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            checked_exception::ensure_bootstrap_throwable_constructor(
                                &mut queue,
                                symbolic_owner,
                                descriptor,
                                instruction.pc,
                            )?
                        } else {
                            return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
                        };
                        instruction.op = Op::Call(target);
                    } else {
                        let invalid_reference =
                            || error(instruction.pc, PrepareErrorKind::InvalidMethodReference);
                        let unresolved =
                            || error(instruction.pc, PrepareErrorKind::UnresolvedMethod);
                        if !environment.is_class_assignable(owner, symbolic_owner) {
                            return Err(invalid_reference());
                        }
                        let (resolved_owner, resolved_index) =
                            resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                                .ok_or_else(unresolved)?;
                        if resolved_owner == ClassId::Midlet
                            && is_midlet_app_property(name, descriptor)
                        {
                            instruction.op = Op::MidletAppProperty(symbolic_owner);
                            continue;
                        }
                        if resolved_owner == ClassId::Midlet
                            && is_midlet_platform_request(name, descriptor)
                        {
                            instruction.op = Op::MidletPlatformRequest(symbolic_owner);
                            continue;
                        }
                        if resolved_owner == ClassId::Object {
                            if let Some(call) = ObjectMonitorCall::resolve(name, descriptor) {
                                instruction.op = Op::ObjectMonitor(call);
                                continue;
                            }
                        }
                        if let Some(call @ ClassCall::GetClass(_)) =
                            ClassCall::resolve_virtual(resolved_owner, owner, name, descriptor)
                        {
                            class_reflection::ensure_field(
                                &mut environment,
                                &mut fields,
                                instruction.pc,
                            )?;
                            instruction.op = Op::ClassCall(call);
                            continue;
                        }
                        let declaration = &environment
                            .class(resolved_owner)
                            .expect("resolved owner")
                            .methods[resolved_index];
                        let protected_get_graphics =
                            game_canvas_binding::permits_protected_get_graphics(
                                &environment,
                                owner,
                                resolved_owner,
                                declaration.access_flags,
                                name,
                                descriptor,
                            );
                        let protected_guest = !protected_get_graphics
                            && check_guest_method_access(
                                &environment,
                                resolved_owner,
                                declaration,
                                owner,
                                instruction.pc,
                            )?;
                        let package_private = is_package_private_method(declaration.access_flags);
                        let access_matches = if resolved_owner == owner {
                            declaration.access_flags & ACC_STATIC == 0
                        } else if protected_get_graphics || protected_guest || package_private {
                            declaration.access_flags & (ACC_PRIVATE | ACC_STATIC) == 0
                        } else {
                            declaration.access_flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_STATIC)
                                == ACC_PUBLIC
                        };
                        if !environment.is_class_assignable(owner, resolved_owner)
                            || !access_matches
                        {
                            return Err(invalid_reference());
                        }
                        let caller = environment.class(owner).expect("caller");
                        let (target_owner, target_index) = if resolved_owner != owner
                            && caller.access_flags & ACC_SUPER != 0
                        {
                            let direct_super = caller.superclass.ok_or_else(invalid_reference)?;
                            select_class_implementation(
                                &environment,
                                direct_super,
                                name,
                                descriptor,
                            )
                            .ok_or_else(unresolved)?
                        } else {
                            (resolved_owner, resolved_index)
                        };
                        if target_owner == ClassId::Object
                            && object_methods::missing_description_override(
                                &environment,
                                caller.superclass.unwrap_or(symbolic_owner),
                                name,
                                descriptor,
                            )
                        {
                            return Err(unresolved());
                        }
                        let target_flags = environment
                            .class(target_owner)
                            .expect("method owner")
                            .methods[target_index]
                            .access_flags;
                        if !protected_get_graphics
                            && !protected_guest
                            && !package_private
                            && !member_is_accessible_from(
                                &environment,
                                target_owner,
                                target_flags,
                                owner,
                            )
                        {
                            reject_protected_guest_call(target_flags, instruction.pc)?;
                        }
                        if target_owner == ClassId::Midlet {
                            if let Some(notification) =
                                MidletNotification::resolve(name, descriptor)
                            {
                                instruction.op = Op::MidletNotify(notification, owner);
                                continue;
                            }
                        }
                        let target_id = environment
                            .class(target_owner)
                            .expect("method owner")
                            .methods[target_index]
                            .program_method
                            .map_or_else(
                                || {
                                    let mut queue = BundleMethodQueue {
                                        class_files,
                                        environment: &mut environment,
                                        methods: &mut methods,
                                        queued: &mut pending,
                                        method_ids: &mut method_ids,
                                        user_method_count: &mut user_method_count,
                                        fields: &mut fields,
                                        call_sites: &mut call_sites,
                                    };
                                    enqueue_bundle_method(
                                        target_owner,
                                        target_index,
                                        &mut queue,
                                        instruction.pc,
                                    )
                                },
                                Ok,
                            )?;
                        let (parameters, return_type) =
                            parse_reference_descriptor_in(descriptor, &environment).ok_or_else(
                                || error(instruction.pc, PrepareErrorKind::InvalidMethodReference),
                            )?;
                        call_sites.push(CallSiteProgram {
                            owner,
                            kind: CallKind::Special,
                            name: name.to_vec(),
                            descriptor: descriptor.to_vec(),
                            parameters,
                            return_type,
                            targets: vec![(owner, target_id)],
                        });
                        instruction.op = Op::CallInstance(call_sites.len() - 1);
                    }
                }
                Op::InvokeVirtual(cp) | Op::InvokeInterface { index: cp, .. } => {
                    let is_interface_instruction =
                        matches!(instruction.op, Op::InvokeInterface { .. });
                    let BundleMethodReference {
                        owner: target_owner_name,
                        name,
                        descriptor,
                        interface: interface_ref,
                    } = bundle_method_reference(class, cp, instruction.pc)?;
                    if is_interface_instruction != interface_ref
                        || method_reference_name_kind(name, instruction.pc)?
                            != MethodNameKind::Ordinary
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let owner_is_interface = environment
                        .class(symbolic_owner)
                        .is_some_and(|info| info.is_interface);
                    if owner_is_interface != is_interface_instruction {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if let Some(reason) =
                        http_connection::unsupported_member(target_owner_name, name, descriptor)
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(reason),
                        ));
                    }
                    if !is_interface_instruction {
                        if let Some(call) = boxed_integral::Call::resolve(
                            target_owner_name,
                            name,
                            descriptor,
                            false,
                        ) {
                            instruction.op = Op::BoxedIntegral(call);
                            continue;
                        }
                        if let Some(call) =
                            RmsCall::resolve(target_owner_name, name, descriptor, false)
                        {
                            if call == RmsCall::EnumerateRecords {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                instruction.op = Op::Call(rms_enumeration::enqueue_factory(
                                    &mut queue,
                                    instruction.pc,
                                )?);
                            } else {
                                instruction.op = Op::RmsCall(call);
                            }
                            continue;
                        }
                        if let Some(call) = StringCall::resolve(target_owner_name, name, descriptor)
                        {
                            instruction.op = Op::StringCall(call);
                            continue;
                        }
                        if let Some(call) =
                            LcduiCall::resolve(target_owner_name, name, descriptor, false)
                        {
                            instruction.op = Op::Lcdui(call);
                            continue;
                        }
                    }
                    let resolved =
                        resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedMethod)
                            })?;
                    if resolved.0 == ClassId::Object {
                        if let Some(call) = ObjectMonitorCall::resolve(name, descriptor) {
                            instruction.op = Op::ObjectMonitor(call);
                            continue;
                        }
                    }
                    if let Some(call) =
                        ClassCall::resolve_virtual(resolved.0, symbolic_owner, name, descriptor)
                    {
                        if matches!(call, ClassCall::GetClass(_)) {
                            class_reflection::ensure_field(
                                &mut environment,
                                &mut fields,
                                instruction.pc,
                            )?;
                        }
                        if call == ClassCall::GetResourceAsStream && !allow_session_services {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "class resources require a package session",
                                ),
                            ));
                        }
                        if call == ClassCall::NewInstance && reflection_callers.insert(owner) {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            class_reflection::prepare_factories(&mut queue, owner, instruction.pc)?;
                        }
                        instruction.op = Op::ClassCall(call);
                        continue;
                    }
                    if resolved.0 == ClassId::RecordStore {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "RecordStore calls require the exact API owner",
                            ),
                        ));
                    }
                    let declaration = &environment
                        .class(resolved.0)
                        .expect("resolved owner")
                        .methods[resolved.1];
                    let protected_get_graphics =
                        game_canvas_binding::permits_protected_get_graphics(
                            &environment,
                            owner,
                            resolved.0,
                            declaration.access_flags,
                            name,
                            descriptor,
                        );
                    let protected_guest = !protected_get_graphics
                        && check_guest_method_access(
                            &environment,
                            resolved.0,
                            declaration,
                            owner,
                            instruction.pc,
                        )?;
                    if declaration.access_flags & ACC_STATIC != 0
                        || (is_interface_instruction && declaration.access_flags & ACC_PRIVATE != 0)
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let (parameters, return_type) = if matches!(
                        (resolved.0, name, descriptor),
                        (ClassId::Displayable, b"isShown", b"()Z")
                            | (ClassId::Thread, b"isAlive", b"()Z")
                    ) {
                        (Vec::new(), ReturnType::Int)
                    } else {
                        parse_reference_descriptor_in(descriptor, &environment).ok_or_else(
                            || error(instruction.pc, PrepareErrorKind::InvalidMethodReference),
                        )?
                    };
                    if let Op::InvokeInterface {
                        count, reserved, ..
                    } = instruction.op
                    {
                        let words = parameters
                            .iter()
                            .map(|parameter| parameter.local_slots())
                            .sum::<usize>()
                            + 1;
                        if reserved != 0 || usize::from(count) != words {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidMethodReference,
                            ));
                        }
                    }
                    if !is_interface_instruction && resolved.0 == ClassId::Midlet {
                        if is_midlet_app_property(name, descriptor) {
                            instruction.op = Op::MidletAppProperty(symbolic_owner);
                            continue;
                        }
                        if is_midlet_platform_request(name, descriptor) {
                            instruction.op = Op::MidletPlatformRequest(symbolic_owner);
                            continue;
                        }
                        if let Some(notification) = MidletNotification::resolve(name, descriptor) {
                            instruction.op = Op::MidletNotify(notification, symbolic_owner);
                            continue;
                        }
                    }
                    // ProGuard and some obfuscators rewrite private helper calls
                    // to `invokevirtual`; JVMS treats private methods as non-virtual
                    // within the declaring class, so route them through `Special`.
                    if declaration.access_flags & ACC_PRIVATE != 0 {
                        let target_id = match declaration.program_method {
                            Some(id) => id,
                            None => {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                enqueue_bundle_method(
                                    resolved.0,
                                    resolved.1,
                                    &mut queue,
                                    instruction.pc,
                                )?
                            }
                        };
                        let site_id = call_sites.len();
                        call_sites.push(CallSiteProgram {
                            owner: symbolic_owner,
                            kind: CallKind::Special,
                            name: name.to_vec(),
                            descriptor: descriptor.to_vec(),
                            parameters,
                            return_type,
                            targets: vec![(resolved.0, target_id)],
                        });
                        instruction.op = Op::CallInstance(site_id);
                        continue;
                    }
                    // JVMS Second Edition invokevirtual only considers a declaring
                    // class whose code can access the resolved method.
                    let package_private = is_package_private_method(declaration.access_flags);
                    let receiver_owner = if protected_get_graphics {
                        owner
                    } else if protected_guest {
                        protected_receiver_owner(&environment, resolved.0, symbolic_owner, owner)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                            })?
                    } else {
                        symbolic_owner
                    };
                    let mut targets = Vec::new();
                    let object_method = object_methods::supports(name, descriptor);
                    let receiver_classes = environment
                        .users
                        .iter()
                        .chain(environment.bootstrap.iter().filter(|c| {
                            object_method
                                || matches!(
                                    c.id,
                                    ClassId::StringBuffer
                                        | ClassId::PackageInputStream
                                        | ClassId::Vector
                                        | ClassId::Stack
                                        | ClassId::VectorEnumeration
                                        | ClassId::Hashtable
                                        | ClassId::WeakReference
                                        | ClassId::Random
                                        | ClassId::PcmPlayer
                                        | ClassId::Display
                                        | ClassId::Sprite
                                        | ClassId::Form
                                        | ClassId::StringItem
                                        | ClassId::TextField
                                        | ClassId::ChoiceGroup
                                        | ClassId::List
                                        | ClassId::Alert
                                        | ClassId::AlertType
                                        | ClassId::HttpConnectionImpl
                                        | ClassId::HttpInputStream
                                        | ClassId::RecordEnumerationImpl
                                )
                                || (c.id == ClassId::Thread && !c.declared_fields.is_empty())
                                || (c.id == ClassId::ByteArrayOutputStream
                                    && !c.declared_fields.is_empty())
                                || (c.id == ClassId::ByteArrayInputStream
                                    && byte_input::has_layout(&environment))
                                || (c.id == ClassId::DataInputStream
                                    && data_input::has_layout(&environment))
                                || (c.id == ClassId::InputStreamReader
                                    && input_stream_reader::has_layout(&environment))
                                || (c.id == ClassId::DataOutputStream
                                    && data_output::has_layout(&environment))
                                || (c.id == ClassId::PrintStream
                                    && print_stream::has_layout(&environment))
                                || (c.id == ClassId::Command && !c.declared_fields.is_empty())
                                || (c.id == ClassId::Timer && timer::has_layout(&environment, c.id))
                                || (checked_exception::is_dispatch_method(name, descriptor)
                                    && environment.is_throwable(c.id))
                        }))
                        .chain(
                            environment
                                .typed_arrays
                                .iter()
                                .filter_map(|(info, _)| object_method.then_some(info)),
                        )
                        .map(|info| info.id)
                        .collect::<Vec<_>>();
                    for receiver_class in receiver_classes {
                        let receiver = environment
                            .class(receiver_class)
                            .expect("bundle receiver class");
                        if receiver.is_interface
                            || receiver.is_abstract
                            || !environment.is_assignable(receiver_class, symbolic_owner)
                            || !environment.is_assignable(receiver_class, receiver_owner)
                        {
                            continue;
                        }
                        let Some((implementation_owner, implementation_index)) =
                            select_instance_method(
                                &environment,
                                receiver_class,
                                name,
                                descriptor,
                                package_private.then_some(resolved.0),
                            )
                        else {
                            continue;
                        };
                        if implementation_owner == ClassId::Object
                            && object_methods::missing_description_override(
                                &environment,
                                receiver_class,
                                name,
                                descriptor,
                            )
                        {
                            continue;
                        }
                        let implementation = &environment
                            .class(implementation_owner)
                            .expect("implementation owner")
                            .methods[implementation_index];
                        let implementation_flags = implementation.access_flags;
                        let existing_target = implementation.program_method;
                        let accessible_visibility = implementation_flags & ACC_PUBLIC != 0
                            || is_protected_method(implementation_flags)
                                && !is_interface_instruction
                            || package_private && !is_interface_instruction;
                        if !accessible_visibility || implementation_flags & ACC_ABSTRACT != 0 {
                            continue;
                        }
                        let target_id = match existing_target {
                            Some(id) => id,
                            None => {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                enqueue_bundle_method(
                                    implementation_owner,
                                    implementation_index,
                                    &mut queue,
                                    instruction.pc,
                                )
                            }?,
                        };
                        targets.push((receiver_class, target_id));
                    }
                    // An interface declaration resolves independently of the receiver's
                    // implementation. Dispatch checks for a target when the call runs.
                    if !is_interface_instruction
                        && targets.is_empty()
                        && (is_array_class(receiver_owner)
                            || environment
                                .bootstrap
                                .iter()
                                .chain(&environment.users)
                                .any(|info| {
                                    !info.is_interface
                                        && !info.is_abstract
                                        && environment.is_assignable(info.id, symbolic_owner)
                                        && environment.is_assignable(info.id, receiver_owner)
                                }))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
                    }
                    let site_id = call_sites.len();
                    call_sites.push(CallSiteProgram {
                        owner: receiver_owner,
                        kind: if is_interface_instruction {
                            CallKind::Interface
                        } else {
                            CallKind::Virtual
                        },
                        name: name.to_vec(),
                        descriptor: descriptor.to_vec(),
                        parameters,
                        return_type,
                        targets,
                    });
                    instruction.op = Op::CallInstance(site_id);
                }
                _ => {}
            }
        }
        method_diag.clear_instruction();
        if let Some(info) = stack_map {
            let frames = stack_map::decode(info, &method, class, &environment)?;
            stack_maps.insert(method_id, frames);
        }
        methods[method_id] = Some(method);
        let mut queue = BundleMethodQueue {
            class_files,
            environment: &mut environment,
            methods: &mut methods,
            queued: &mut pending,
            method_ids: &mut method_ids,
            user_method_count: &mut user_method_count,
            fields: &mut fields,
            call_sites: &mut call_sites,
        };
        for class in active_classes {
            class_init::enqueue(class, &mut queue)?;
        }
        method_diag.finish();
    }

    let methods = methods
        .into_iter()
        .map(|method| method.ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod)))
        .collect::<Result<Vec<_>, _>>()?;
    for (id, method) in methods.iter().enumerate() {
        let stack_map = stack_maps.get(&id).map_or(&[][..], Vec::as_slice);
        if let Err(err) = method.validate_with_environment(
            &methods,
            &fields,
            &environment,
            &call_sites,
            stack_map,
        ) {
            let owner_name = environment
                .class_name(method.owner)
                .map(diagnostics::fmt_name)
                .unwrap_or_else(|| "<unknown>".to_string());
            diagnostics::record_prepare_detail(format!(
                "verification failed in {owner_name}.{}{} (pc={})",
                diagnostics::fmt_name(&method.name),
                diagnostics::fmt_name(&method.descriptor),
                err.pc
            ));
            return Err(err);
        }
    }
    Ok(IntProgram {
        methods,
        entry: root_ids[0],
        entries: root_ids,
        fields,
        call_sites,
        class_environment: environment,
        string_literals,
        checkpoint_identity: None,
    })
}

pub(super) struct BundleMethodReference<'bytes> {
    pub(super) owner: &'bytes [u8],
    pub(super) name: &'bytes [u8],
    pub(super) descriptor: &'bytes [u8],
    pub(super) interface: bool,
}

pub(super) fn bundle_method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<BundleMethodReference<'bytes>, PrepareError> {
    let (class_index, name_and_type_index, interface_ref) =
        match class.constant_pool.get(cp_index as usize) {
            Some(Constant::Methodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, false),
            Some(Constant::InterfaceMethodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, true),
            _ => return Err(error(pc, PrepareErrorKind::InvalidMethodReference)),
        };
    let owner = referenced_class_name(class, class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok(BundleMethodReference {
        owner,
        name,
        descriptor,
        interface: interface_ref,
    })
}

pub(super) fn bundle_hierarchy_order(
    environment: &ClassEnvironment,
) -> Result<Vec<usize>, PrepareError> {
    let count = environment.users.len();
    let mut remaining_parents = vec![0; count];
    let mut dependents = vec![Vec::new(); count];
    for (index, info) in environment.users.iter().enumerate() {
        for class in info.superclass.iter().chain(&info.interfaces) {
            if let ClassId::User(parent) = *class {
                dependents[usize::from(parent)].push(index);
                remaining_parents[index] += 1;
            }
        }
    }
    let mut order = Vec::with_capacity(count);
    order.extend((0..count).filter(|&index| remaining_parents[index] == 0));
    let mut next = 0;
    while let Some(&index) = order.get(next) {
        for &dependent in &dependents[index] {
            remaining_parents[dependent] -= 1;
            if remaining_parents[dependent] == 0 {
                order.push(dependent);
            }
        }
        next += 1;
    }
    if order.len() != count {
        return Err(error(0, PrepareErrorKind::InvalidClassReference));
    }
    Ok(order)
}

pub(super) fn bundle_method_shape(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    environment: &ClassEnvironment,
    owner: ClassId,
    is_static: bool,
    constructor: bool,
) -> Result<ReferenceMethodShape, PrepareError> {
    let descriptor = class
        .utf8_bytes(member.descriptor_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, environment)
        .ok_or_else(|| {
            error(
                0,
                if constructor {
                    PrepareErrorKind::InvalidConstructor
                } else {
                    PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset")
                },
            )
        })?;
    if constructor && return_type != ReturnType::Void {
        return Err(error(0, PrepareErrorKind::InvalidConstructor));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    let max_handlers = if environment.class(ClassId::Midlet).is_some() {
        MAX_MIDLET_EXCEPTION_HANDLERS
    } else {
        MAX_EXCEPTION_HANDLERS
    };
    if code.exceptions.len() > max_handlers {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(None);
            continue;
        }
        let name = referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let catch = environment.id_for_name(name).ok_or_else(|| {
            let owner_name = class.class_name_bytes().unwrap_or(b"<unknown>");
            let method_name = class.utf8_bytes(member.name_index).unwrap_or(b"<unknown>");
            diagnostics::record_prepare_detail(format!(
                "catch block in '{}.{}{}' references missing class '{}'",
                diagnostics::fmt_name(owner_name),
                diagnostics::fmt_name(method_name),
                diagnostics::fmt_name(descriptor),
                diagnostics::fmt_name(name)
            ));
            error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the closed bundle",
                ),
            )
        })?;
        if !class_is_accessible_from(environment, catch, owner) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidClassReference,
            ));
        }
        if catch == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !environment.is_throwable(catch) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class is not assignable to Throwable",
                ),
            ));
        }
        catch_classes.push(Some(catch));
    }
    let _ = (owner, is_static);
    Ok((parameters, return_type, catch_classes))
}

pub(super) struct BundleMethodQueue<'a, 'bytes> {
    pub(super) class_files: &'a [ClassFile<'bytes>],
    pub(super) environment: &'a mut ClassEnvironment,
    pub(super) methods: &'a mut Vec<Option<MethodProgram>>,
    pub(super) queued: &'a mut VecDeque<(ClassId, usize)>,
    pub(super) method_ids: &'a mut BTreeMap<(ClassId, usize), usize>,
    pub(super) user_method_count: &'a mut usize,
    pub(super) fields: &'a mut Vec<FieldProgram>,
    pub(super) call_sites: &'a mut Vec<CallSiteProgram>,
}

pub(super) fn enqueue_bundle_method(
    owner: ClassId,
    member_index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(result) = object_methods::enqueue(owner, member_index, queue, pc) {
        return result;
    }
    if let Some(kind) = boxed_integral::Kind::of_class(owner).filter(|_| member_index == 0) {
        return boxed_integral::enqueue(kind, queue, pc);
    }
    if string_buffer::is_class(owner) {
        return string_buffer::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Random {
        return random::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::GameCanvas {
        return game_canvas_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if layer_sprite::is_class(owner) {
        return layer_sprite::enqueue_builtin(owner, member_index, queue, pc);
    }
    if form_binding::is_class(owner) {
        return form_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if ui::is_ui_class(owner) {
        return ui::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Command {
        return command::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Thread {
        return java_thread::enqueue_builtin(owner, member_index, queue, pc);
    }
    if http_connection::is_class(owner) {
        return http_connection::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_io::is_class(owner) {
        return byte_io::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_input::is_class(owner) {
        return byte_input::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::InputStreamReader {
        return input_stream_reader::enqueue(member_index, queue, pc);
    }
    if vector::is_class(owner) {
        return vector::enqueue(owner, member_index, queue, pc);
    }
    if owner == hashtable::CLASS {
        return hashtable::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::RecordEnumerationImpl {
        return rms_enumeration::enqueue_builtin(member_index, queue, pc);
    }
    if owner == ClassId::Reader {
        return reader::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::Writer {
        return writer::enqueue(member_index, queue, pc);
    }
    if reference::is_class(owner) {
        return reference::enqueue(owner, member_index, queue, pc);
    }
    if owner == ClassId::DataInputStream {
        return data_input::enqueue(member_index, queue, pc);
    }
    if timer::is_class(owner) {
        return timer::enqueue(owner, member_index, queue, pc);
    }
    if matches!(owner, ClassId::MediaManager | ClassId::PcmPlayer) {
        return media::enqueue(owner, member_index, queue, pc);
    }
    if owner == ClassId::DataOutputStream {
        return data_output::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::PrintStream {
        return print_stream::enqueue(member_index, queue, pc);
    }
    if checked_exception::is_class(owner) || owner == ClassId::Throwable {
        return checked_exception::enqueue(owner, member_index, queue, pc);
    }
    if let Some(id) = queue.method_ids.get(&(owner, member_index)) {
        return Ok(*id);
    }
    let is_guest = !queue.environment.is_bootstrap_class(owner);
    if is_guest && *queue.user_method_count >= queue.environment.bundle_limits().methods {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("reachable method count limit"),
        ));
    }
    let class_index = match owner {
        ClassId::User(index) => usize::from(index),
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    let member = queue
        .class_files
        .get(class_index)
        .and_then(|class| class.methods.get(member_index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if (member.code.is_none() && member.access_flags & 0x0100 == 0)
        || member.access_flags & 0x0400 != 0
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("abstract target has no executable body"),
        ));
    }
    let method_id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue
        .queued
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue.queued.push_back((owner, member_index));
    queue.method_ids.insert((owner, member_index), method_id);
    if let Some(declaration) = queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(member_index))
    {
        declaration.program_method = Some(method_id);
    } else {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if is_guest {
        *queue.user_method_count += 1;
    }
    Ok(method_id)
}

pub(super) fn supported_method_arguments(
    class: &ClassFile<'_>,
    member: &Member<'_>,
) -> Result<usize, PrepareError> {
    // JVMS Second Edition Â§4.6: at most one method visibility flag.
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let arguments = match class.utf8_bytes(member.descriptor_index) {
        Some(signature) if signature == b"()I" => 0,
        Some(signature) if signature == b"(I)I" => 1,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("signature must be ()I or (I)I"),
            ))
        }
    };
    let method_name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(method_name, 0)?;
    if member.access_flags & 0x0008 == 0 || member.access_flags & (0x0020 | 0x0100 | 0x0400) != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires static unsynchronized concrete method"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() || !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("handlers and nested attributes unsupported"),
        ));
    }
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_utf8<'a>(pool: &mut Vec<Constant<'a>>, bytes: &'a [u8]) -> u16 {
        let index = pool.len() as u16;
        pool.push(Constant::Utf8(bytes));
        index
    }

    fn push_class<'a>(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
        let utf8 = push_utf8(pool, name);
        let index = pool.len() as u16;
        pool.push(Constant::Class { name_index: utf8 });
        index
    }

    fn push_methodref<'a>(
        pool: &mut Vec<Constant<'a>>,
        class_index: u16,
        name: &'a [u8],
        descriptor: &'a [u8],
    ) -> u16 {
        let name_index = push_utf8(pool, name);
        let descriptor_index = push_utf8(pool, descriptor);
        let nat = pool.len() as u16;
        pool.push(Constant::NameAndType {
            name_index,
            descriptor_index,
        });
        let index = pool.len() as u16;
        pool.push(Constant::Methodref {
            class_index,
            name_and_type_index: nat,
        });
        index
    }

    fn simple_method<'a>(
        pool: &mut Vec<Constant<'a>>,
        access_flags: u16,
        name: &'a [u8],
        descriptor: &'a [u8],
        max_stack: u16,
        max_locals: u16,
        instructions: &'a [u8],
    ) -> Member<'a> {
        let name_index = push_utf8(pool, name);
        let descriptor_index = push_utf8(pool, descriptor);
        Member {
            access_flags,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: Some(Code {
                max_stack,
                max_locals,
                instructions,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            }),
        }
    }

    #[test]
    fn invokespecial_allows_non_private_method_in_same_class() {
        let mut pool = vec![Constant::Unusable];
        let this_class = push_class(&mut pool, b"SameSpec");
        let super_class = push_class(&mut pool, b"java/lang/Object");
        let obj_init = push_methodref(&mut pool, super_class, b"<init>", b"()V");
        let self_init = push_methodref(&mut pool, this_class, b"<init>", b"()V");
        let self_helper = push_methodref(&mut pool, this_class, b"helper", b"()I");

        let init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
        init_code[2..4].copy_from_slice(&obj_init.to_be_bytes());
        let helper_code: &[u8] = &[0x10, 42, 0xac];
        let entry_code = Box::leak(Box::new([0xbb, 0, 0, 0x59, 0xb7, 0, 0, 0xb7, 0, 0, 0xac]));
        entry_code[1..3].copy_from_slice(&this_class.to_be_bytes());
        entry_code[5..7].copy_from_slice(&self_init.to_be_bytes());
        entry_code[8..10].copy_from_slice(&self_helper.to_be_bytes());

        let methods = vec![
            simple_method(&mut pool, 0x0001, b"<init>", b"()V", 1, 1, init_code),
            simple_method(&mut pool, 0x0001, b"helper", b"()I", 1, 1, helper_code),
            simple_method(&mut pool, 0x0009, b"entry", b"()I", 2, 0, entry_code),
        ];
        let class = ClassFile {
            minor_version: 0,
            major_version: 45,
            constant_pool: pool,
            access_flags: 0x0021,
            this_class,
            super_class,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods,
            attributes: Vec::new(),
        };
        let program = prepare_bundle_program(
            &[class],
            &[(b"SameSpec", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap();
        let mut machine = IntMachine::new(program);
        assert_eq!(machine.run(1_000), Some(42));
    }

    #[test]
    fn invokevirtual_routes_same_class_private_method_and_rejects_cross_class_private() {
        let mut p_pool = vec![Constant::Unusable];
        let p_this = push_class(&mut p_pool, b"Parent");
        let p_super = push_class(&mut p_pool, b"java/lang/Object");
        let p_obj_init = push_methodref(&mut p_pool, p_super, b"<init>", b"()V");
        let p_secret = push_methodref(&mut p_pool, p_this, b"secret", b"()I");
        let p_init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
        p_init_code[2..4].copy_from_slice(&p_obj_init.to_be_bytes());
        let p_read_code = Box::leak(Box::new([0x2a, 0xb6, 0, 0, 0xac]));
        p_read_code[2..4].copy_from_slice(&p_secret.to_be_bytes());
        let parent = ClassFile {
            minor_version: 0,
            major_version: 45,
            methods: vec![
                simple_method(&mut p_pool, 0x0001, b"<init>", b"()V", 1, 1, p_init_code),
                simple_method(
                    &mut p_pool,
                    0x0002,
                    b"secret",
                    b"()I",
                    1,
                    1,
                    &[0x10, 77, 0xac],
                ),
                simple_method(
                    &mut p_pool,
                    0x0001,
                    b"readSecret",
                    b"()I",
                    1,
                    1,
                    p_read_code,
                ),
            ],
            constant_pool: p_pool,
            access_flags: 0x0021,
            this_class: p_this,
            super_class: p_super,
            interfaces: Vec::new(),
            fields: Vec::new(),
            attributes: Vec::new(),
        };

        let mut c_pool = vec![Constant::Unusable];
        let c_this = push_class(&mut c_pool, b"Child");
        let c_super = push_class(&mut c_pool, b"Parent");
        let c_super_init = push_methodref(&mut c_pool, c_super, b"<init>", b"()V");
        let c_init_ref = push_methodref(&mut c_pool, c_this, b"<init>", b"()V");
        let c_read_ref = push_methodref(&mut c_pool, c_super, b"readSecret", b"()I");
        let c_secret_ref = push_methodref(&mut c_pool, c_super, b"secret", b"()I");
        let c_init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
        c_init_code[2..4].copy_from_slice(&c_super_init.to_be_bytes());
        let c_entry_code = Box::leak(Box::new([0xbb, 0, 0, 0x59, 0xb7, 0, 0, 0xb6, 0, 0, 0xac]));
        c_entry_code[1..3].copy_from_slice(&c_this.to_be_bytes());
        c_entry_code[5..7].copy_from_slice(&c_init_ref.to_be_bytes());
        c_entry_code[8..10].copy_from_slice(&c_read_ref.to_be_bytes());
        let c_bad_code = Box::leak(Box::new([0x01, 0xb6, 0, 0, 0xac]));
        c_bad_code[2..4].copy_from_slice(&c_secret_ref.to_be_bytes());
        let child = ClassFile {
            minor_version: 0,
            major_version: 45,
            methods: vec![
                simple_method(&mut c_pool, 0x0001, b"<init>", b"()V", 1, 1, c_init_code),
                simple_method(
                    &mut c_pool,
                    0x0001,
                    b"secret",
                    b"()I",
                    1,
                    1,
                    &[0x10, 99, 0xac],
                ),
                simple_method(&mut c_pool, 0x0009, b"entry", b"()I", 2, 0, c_entry_code),
                simple_method(&mut c_pool, 0x0009, b"bad", b"()I", 1, 0, c_bad_code),
            ],
            constant_pool: c_pool,
            access_flags: 0x0021,
            this_class: c_this,
            super_class: c_super,
            interfaces: Vec::new(),
            fields: Vec::new(),
            attributes: Vec::new(),
        };

        let classes = [parent, child];
        let program = prepare_bundle_program(
            &classes,
            &[(b"Child", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap();
        let mut machine = IntMachine::new(program);
        assert_eq!(machine.run(1_000), Some(77));

        assert_eq!(
            prepare_bundle_program(
                &classes,
                &[(b"Child", b"bad", b"()I")],
                &[],
                BundleMode::Singleton,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::InvalidMethodReference
        );
    }

    #[test]
    fn constructor_putfield_before_super_executes_at_runtime() {
        let mut pool = vec![Constant::Unusable];
        let this_class = push_class(&mut pool, b"InnerInit");
        let super_class = push_class(&mut pool, b"java/lang/Object");
        let obj_init = push_methodref(&mut pool, super_class, b"<init>", b"()V");
        let self_init = push_methodref(&mut pool, this_class, b"<init>", b"(I)V");

        let field_name = push_utf8(&mut pool, b"x");
        let field_desc = push_utf8(&mut pool, b"I");
        let field_nat = {
            let idx = pool.len() as u16;
            pool.push(Constant::NameAndType {
                name_index: field_name,
                descriptor_index: field_desc,
            });
            idx
        };
        let field_ref = {
            let idx = pool.len() as u16;
            pool.push(Constant::Fieldref {
                class_index: this_class,
                name_and_type_index: field_nat,
            });
            idx
        };

        // <init>(I)V: aload_0; iload_1; putfield x; aload_0; invokespecial Object.<init>; return
        let init_code = Box::leak(Box::new([0x2a, 0x1b, 0xb5, 0, 0, 0x2a, 0xb7, 0, 0, 0xb1]));
        init_code[3..5].copy_from_slice(&field_ref.to_be_bytes());
        init_code[7..9].copy_from_slice(&obj_init.to_be_bytes());

        // entry()I: new InnerInit; dup; bipush 55; invokespecial <init>(I)V; getfield x; ireturn
        let entry_code = Box::leak(Box::new([
            0xbb, 0, 0, 0x59, 0x10, 55, 0xb7, 0, 0, 0xb4, 0, 0, 0xac,
        ]));
        entry_code[1..3].copy_from_slice(&this_class.to_be_bytes());
        entry_code[7..9].copy_from_slice(&self_init.to_be_bytes());
        entry_code[10..12].copy_from_slice(&field_ref.to_be_bytes());

        let class = ClassFile {
            minor_version: 0,
            major_version: 45,
            methods: vec![
                simple_method(&mut pool, 0x0001, b"<init>", b"(I)V", 2, 2, init_code),
                simple_method(&mut pool, 0x0009, b"entry", b"()I", 3, 0, entry_code),
            ],
            fields: vec![Member {
                access_flags: 0x0012,
                name_index: field_name,
                descriptor_index: field_desc,
                attributes: Vec::new(),
                code: None,
            }],
            constant_pool: pool,
            access_flags: 0x0021,
            this_class,
            super_class,
            interfaces: Vec::new(),
            attributes: Vec::new(),
        };
        let program = prepare_bundle_program(
            &[class],
            &[(b"InnerInit", b"entry", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap();
        let mut machine = IntMachine::new(program);
        assert_eq!(machine.run(1_000), Some(55));
    }
}
