// SPDX-License-Identifier: GPL-3.0-only

use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    error, rebuild_instance_layouts, ClassEnvironment, ClassId, ClassInfo, FieldConstantValue,
    FieldProgram, IntProgram, MethodDeclaration, PrepareError, PrepareErrorKind, ValueType,
};

use super::StaticFieldDeclaration;
use super::{
    CONNECTION, CONNECTION_FIELDS, CONNECTION_NAME, CONNECTOR, CONNECTOR_FIELDS, CONNECTOR_NAME,
    CONTENT_CONNECTION, CONTENT_CONNECTION_NAME, HTTP_CONNECTION, HTTP_CONNECTION_FIELDS,
    HTTP_CONNECTION_NAME, IMPLEMENTATION, IMPLEMENTATION_NAME, INPUT_CONNECTION,
    INPUT_CONNECTION_NAME, INPUT_FIELDS, INPUT_STREAM, INPUT_STREAM_NAME, NOT_FOUND_NAME,
    OUTPUT_CONNECTION, OUTPUT_CONNECTION_NAME, SECURITY, SECURITY_NAME, STREAM_CONNECTION,
    STREAM_CONNECTION_NAME,
};

pub(in crate::execution) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    const NAMES: [&[u8]; 8] = [
        CONNECTION_NAME,
        INPUT_CONNECTION_NAME,
        OUTPUT_CONNECTION_NAME,
        STREAM_CONNECTION_NAME,
        CONTENT_CONNECTION_NAME,
        HTTP_CONNECTION_NAME,
        CONNECTOR_NAME,
        NOT_FOUND_NAME,
    ];
    crate::execution::vm::references(classes, &NAMES)
        || classes.iter().any(|class| {
            class
                .constant_pool
                .iter()
                .any(|c| matches!(c, Constant::Utf8(bytes) if NAMES.contains(bytes)))
        })
}

pub(in crate::execution) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(IMPLEMENTATION).is_some()
}

pub(in crate::execution) fn register_classes(environment: &mut ClassEnvironment) {
    let interfaces = [
        (
            CONNECTION,
            CONNECTION_NAME,
            Vec::new(),
            vec![method(b"close", b"()V", 0x0401)],
        ),
        (
            INPUT_CONNECTION,
            INPUT_CONNECTION_NAME,
            vec![CONNECTION],
            vec![
                method(b"openInputStream", b"()Ljava/io/InputStream;", 0x0401),
                method(
                    b"openDataInputStream",
                    b"()Ljava/io/DataInputStream;",
                    0x0401,
                ),
            ],
        ),
        (
            OUTPUT_CONNECTION,
            OUTPUT_CONNECTION_NAME,
            vec![CONNECTION],
            vec![
                method(b"openOutputStream", b"()Ljava/io/OutputStream;", 0x0401),
                method(
                    b"openDataOutputStream",
                    b"()Ljava/io/DataOutputStream;",
                    0x0401,
                ),
            ],
        ),
        (
            STREAM_CONNECTION,
            STREAM_CONNECTION_NAME,
            vec![INPUT_CONNECTION, OUTPUT_CONNECTION],
            Vec::new(),
        ),
        (
            CONTENT_CONNECTION,
            CONTENT_CONNECTION_NAME,
            vec![STREAM_CONNECTION],
            vec![
                method(b"getType", b"()Ljava/lang/String;", 0x0401),
                method(b"getEncoding", b"()Ljava/lang/String;", 0x0401),
                method(b"getLength", b"()J", 0x0401),
            ],
        ),
        (
            HTTP_CONNECTION,
            HTTP_CONNECTION_NAME,
            vec![CONTENT_CONNECTION],
            http_interface_methods(),
        ),
    ];
    for (id, name, interfaces, methods) in interfaces {
        environment.by_name.insert(name.to_vec(), id);
        crate::execution::vm::ensure_midp_slot(
            environment,
            ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: 0x0601,
                superclass: None,
                interfaces,
                is_interface: true,
                is_abstract: true,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods,
            },
        );
    }

    for (id, name, superclass, interfaces, methods, is_interface, is_abstract) in [
        (
            IMPLEMENTATION,
            IMPLEMENTATION_NAME,
            Some(ClassId::Object),
            vec![HTTP_CONNECTION],
            http_implementation_methods(),
            false,
            false,
        ),
        (
            INPUT_STREAM,
            INPUT_STREAM_NAME,
            Some(ClassId::InputStream),
            Vec::new(),
            input_methods(),
            false,
            false,
        ),
        (
            CONNECTOR,
            CONNECTOR_NAME,
            Some(ClassId::Object),
            Vec::new(),
            vec![
                method(
                    b"open",
                    b"(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"open",
                    b"(Ljava/lang/String;I)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"open",
                    b"(Ljava/lang/String;IZ)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"openInputStream",
                    b"(Ljava/lang/String;)Ljava/io/InputStream;",
                    0x0009,
                ),
                method(
                    b"openDataInputStream",
                    b"(Ljava/lang/String;)Ljava/io/DataInputStream;",
                    0x0009,
                ),
                method(
                    b"openOutputStream",
                    b"(Ljava/lang/String;)Ljava/io/OutputStream;",
                    0x0009,
                ),
                method(
                    b"openDataOutputStream",
                    b"(Ljava/lang/String;)Ljava/io/DataOutputStream;",
                    0x0009,
                ),
            ],
            false,
            false,
        ),
        (
            SECURITY,
            SECURITY_NAME,
            Some(ClassId::RuntimeException),
            Vec::new(),
            Vec::new(),
            false,
            false,
        ),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        crate::execution::vm::ensure_midp_slot(
            environment,
            ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: if is_interface { 0x0601 } else { 0x0001 },
                superclass,
                interfaces,
                is_interface,
                is_abstract,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods,
            },
        );
    }
    environment.enable_connection_not_found_exception();
}

fn method(name: &[u8], descriptor: &[u8], access_flags: u16) -> MethodDeclaration {
    MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags,
        program_method: None,
    }
}

fn http_interface_methods() -> Vec<MethodDeclaration> {
    [
        (b"getURL".as_slice(), b"()Ljava/lang/String;".as_slice()),
        (b"getProtocol", b"()Ljava/lang/String;"),
        (b"getHost", b"()Ljava/lang/String;"),
        (b"getFile", b"()Ljava/lang/String;"),
        (b"getRef", b"()Ljava/lang/String;"),
        (b"getQuery", b"()Ljava/lang/String;"),
        (b"getPort", b"()I"),
        (b"getRequestMethod", b"()Ljava/lang/String;"),
        (b"setRequestMethod", b"(Ljava/lang/String;)V"),
        (
            b"getRequestProperty",
            b"(Ljava/lang/String;)Ljava/lang/String;",
        ),
        (
            b"setRequestProperty",
            b"(Ljava/lang/String;Ljava/lang/String;)V",
        ),
        (b"getResponseCode", b"()I"),
        (b"getResponseMessage", b"()Ljava/lang/String;"),
        (b"getHeaderField", b"(Ljava/lang/String;)Ljava/lang/String;"),
        (b"getHeaderField", b"(I)Ljava/lang/String;"),
        (b"getHeaderFieldInt", b"(Ljava/lang/String;I)I"),
        (b"getHeaderFieldDate", b"(Ljava/lang/String;J)J"),
        (b"getHeaderFieldKey", b"(I)Ljava/lang/String;"),
        (b"getExpiration", b"()J"),
        (b"getDate", b"()J"),
        (b"getLastModified", b"()J"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0401))
    .collect()
}

fn http_implementation_methods() -> Vec<MethodDeclaration> {
    [
        (b"close".as_slice(), b"()V".as_slice()),
        (b"openInputStream", b"()Ljava/io/InputStream;"),
        (b"openDataInputStream", b"()Ljava/io/DataInputStream;"),
        (b"getLength", b"()J"),
        (b"getURL", b"()Ljava/lang/String;"),
        (b"getProtocol", b"()Ljava/lang/String;"),
        (b"getHost", b"()Ljava/lang/String;"),
        (b"getFile", b"()Ljava/lang/String;"),
        (b"getRef", b"()Ljava/lang/String;"),
        (b"getQuery", b"()Ljava/lang/String;"),
        (b"getPort", b"()I"),
        (b"getRequestMethod", b"()Ljava/lang/String;"),
        (b"setRequestMethod", b"(Ljava/lang/String;)V"),
        (
            b"getRequestProperty",
            b"(Ljava/lang/String;)Ljava/lang/String;",
        ),
        (
            b"setRequestProperty",
            b"(Ljava/lang/String;Ljava/lang/String;)V",
        ),
        (b"getResponseCode", b"()I"),
        (b"getResponseMessage", b"()Ljava/lang/String;"),
        (b"getType", b"()Ljava/lang/String;"),
        (b"getEncoding", b"()Ljava/lang/String;"),
        (b"getHeaderField", b"(Ljava/lang/String;)Ljava/lang/String;"),
        (b"getHeaderField", b"(I)Ljava/lang/String;"),
        (b"getHeaderFieldInt", b"(Ljava/lang/String;I)I"),
        (b"getHeaderFieldDate", b"(Ljava/lang/String;J)J"),
        (b"getHeaderFieldKey", b"(I)Ljava/lang/String;"),
        (b"getExpiration", b"()J"),
        (b"getDate", b"()J"),
        (b"getLastModified", b"()J"),
        (b"openOutputStream", b"()Ljava/io/OutputStream;"),
        (b"openDataOutputStream", b"()Ljava/io/DataOutputStream;"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0001))
    .collect()
}

fn input_methods() -> Vec<MethodDeclaration> {
    [
        (b"read".as_slice(), b"()I".as_slice()),
        (b"read", b"([BII)I"),
        (b"skip", b"(J)J"),
        (b"available", b"()I"),
        (b"mark", b"(I)V"),
        (b"markSupported", b"()Z"),
        (b"reset", b"()V"),
        (b"close", b"()V"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0001))
    .collect()
}

pub(in crate::execution) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    ensure_class_fields(environment, fields, IMPLEMENTATION, CONNECTION_FIELDS, pc)?;
    ensure_class_fields(environment, fields, INPUT_STREAM, INPUT_FIELDS, pc)?;
    let mut static_slot = 0;
    ensure_static_fields(
        environment,
        fields,
        CONNECTOR,
        CONNECTOR_FIELDS,
        &mut static_slot,
        pc,
    )?;
    ensure_static_fields(
        environment,
        fields,
        HTTP_CONNECTION,
        HTTP_CONNECTION_FIELDS,
        &mut static_slot,
        pc,
    )?;
    Ok(static_slot)
}

fn ensure_static_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    owner: ClassId,
    declarations: &[StaticFieldDeclaration],
    next_slot: &mut usize,
    pc: usize,
) -> Result<(), PrepareError> {
    let existing = environment
        .class(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .declared_fields
        .iter()
        .filter(|id| fields[**id].is_static)
        .count();
    if existing == declarations.len() {
        *next_slot += existing;
        return Ok(());
    }
    if existing != 0
        || fields.len().saturating_add(declarations.len()) > environment.bundle_limits().fields
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let info = environment.class_mut(owner).expect("registered HTTP class");
    info.declared_fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    for &(name, descriptor, value_type, constant_value) in declarations {
        let id = fields.len();
        fields.push(FieldProgram {
            owner,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: constant_value.map(FieldConstantValue::Primitive),
            access_flags: 0x0019,
            is_static: true,
            slot: *next_slot,
        });
        info.declared_fields.push(id);
        *next_slot += 1;
    }
    Ok(())
}

pub(in crate::execution) fn static_string(field: &FieldProgram) -> Option<&'static [u8]> {
    if field.owner != HTTP_CONNECTION || field.descriptor != b"Ljava/lang/String;" {
        return None;
    }
    match field.name.as_slice() {
        b"GET" => Some(b"GET"),
        b"HEAD" => Some(b"HEAD"),
        b"POST" => Some(b"POST"),
        _ => None,
    }
}

fn ensure_class_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    class: ClassId,
    declarations: &[(&[u8], &[u8], ValueType)],
    pc: usize,
) -> Result<(), PrepareError> {
    if environment
        .class(class)
        .is_some_and(|info| info.instance_layout.len() == declarations.len())
    {
        return Ok(());
    }
    if fields.len().saturating_add(declarations.len()) > environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, &(name, descriptor, value_type)) in declarations.iter().enumerate() {
        fields.push(FieldProgram {
            owner: class,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
    }
    let info = environment.class_mut(class).expect("registered HTTP class");
    info.instance_layout = (start..fields.len()).collect();
    info.declared_fields.clone_from(&info.instance_layout);
    info.instance_field_count = declarations.len();
    rebuild_instance_layouts(environment, fields)
}
