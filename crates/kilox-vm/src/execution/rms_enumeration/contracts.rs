// SPDX-License-Identifier: GPL-3.0-only
//! RMS interface declarations from classlib with stable bootstrap identities.

use std::borrow::Cow;

use super::*;

const FILTER_NAME: &[u8] = b"javax/microedition/rms/RecordFilter";
const COMPARATOR_NAME: &[u8] = b"javax/microedition/rms/RecordComparator";
const ENUMERATION_NAME: &[u8] = b"javax/microedition/rms/RecordEnumeration";

pub(in crate::execution) fn is_fixed_interface(name: &[u8]) -> bool {
    matches!(name, FILTER_NAME | COMPARATOR_NAME | ENUMERATION_NAME)
}

pub(in crate::execution) fn register_classes(
    environment: &mut ClassEnvironment,
    archive: &PackageArchive<'_>,
) -> Result<(), PrepareError> {
    let filter = read_interface(archive, FILTER_NAME)?;
    let filter = parse_class(&filter).map_err(|_| invalid_interface())?;
    register_interface(environment, &filter, ClassId::RecordFilter, FILTER_NAME)?;
    let comparator = read_interface(archive, COMPARATOR_NAME)?;
    let comparator = parse_class(&comparator).map_err(|_| invalid_interface())?;
    register_interface(
        environment,
        &comparator,
        ClassId::RecordComparator,
        COMPARATOR_NAME,
    )?;
    let enumeration = read_interface(archive, ENUMERATION_NAME)?;
    let enumeration = parse_class(&enumeration).map_err(|_| invalid_interface())?;
    let enumeration = register_interface(
        environment,
        &enumeration,
        ClassId::RecordEnumeration,
        ENUMERATION_NAME,
    )?;
    let mut implementation_methods = enumeration.methods.clone();
    for method in &mut implementation_methods {
        if Call::resolve(&method.name, &method.descriptor).is_none() {
            return Err(invalid_interface());
        }
        method.access_flags = 0x0001;
    }
    environment
        .by_name
        .insert(IMPLEMENTATION_NAME.to_vec(), ClassId::RecordEnumerationImpl);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::RecordEnumerationImpl,
        name: IMPLEMENTATION_NAME.to_vec(),
        access_flags: 0x1000,
        superclass: Some(ClassId::Object),
        interfaces: vec![ClassId::RecordEnumeration],
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: implementation_methods,
    });
    Ok(())
}

pub(in crate::execution) fn install_constants(
    environment: &mut ClassEnvironment,
    archive: &PackageArchive<'_>,
    class_files: &[ClassFile<'_>],
    fields: &mut Vec<FieldProgram>,
    string_literals: &mut Vec<JavaString>,
) -> Result<(), PrepareError> {
    if !form::references(class_files, &[COMPARATOR_NAME]) {
        return Ok(());
    }
    // Append the library constants after guest and platform fields.
    let comparator = read_interface(archive, COMPARATOR_NAME)?;
    let comparator = parse_class(&comparator).map_err(|_| invalid_interface())?;
    let owner = ClassId::RecordComparator;
    let first = fields.len();
    let next_slot = fields.iter().filter(|field| field.is_static).count();
    for (index, field) in comparator.fields.iter().enumerate() {
        let name = comparator
            .utf8_bytes(field.name_index)
            .ok_or_else(invalid_interface)?;
        if field.access_flags != 0x0019
            || comparator.utf8_bytes(field.descriptor_index) != Some(b"I")
        {
            return Err(invalid_interface());
        }
        let constant = field_constant_value(&comparator, field, b"I", true, string_literals)?
            .ok_or_else(invalid_interface)?;
        fields.push(FieldProgram {
            owner,
            name: name.to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: Some(constant),
            access_flags: field.access_flags,
            is_static: true,
            slot: next_slot + index,
        });
    }
    environment
        .class_mut(owner)
        .ok_or_else(invalid_interface)?
        .declared_fields
        .extend(first..fields.len());
    environment.library_field_count += fields.len() - first;
    Ok(())
}

fn invalid_interface() -> PrepareError {
    error(
        0,
        PrepareErrorKind::UnsupportedMethod("invalid embedded RMS interface"),
    )
}

fn read_interface<'a>(
    archive: &PackageArchive<'a>,
    name: &[u8],
) -> Result<Cow<'a, [u8]>, PrepareError> {
    let binary_name = std::str::from_utf8(name).map_err(|_| invalid_interface())?;
    let entry = format!("{binary_name}.class");
    archive
        .read(&entry)
        .map_err(|_| invalid_interface())?
        .ok_or_else(invalid_interface)
}

fn register_interface<'a>(
    environment: &'a mut ClassEnvironment,
    class: &ClassFile<'_>,
    id: ClassId,
    name: &[u8],
) -> Result<&'a ClassInfo, PrepareError> {
    if class.class_name_bytes() != Some(name)
        || class.access_flags != 0x0601
        || referenced_class_name(class, class.super_class, 0)? != b"java/lang/Object"
        || !class.interfaces.is_empty()
        || (id != ClassId::RecordComparator && !class.fields.is_empty())
    {
        return Err(invalid_interface());
    }
    let mut methods = Vec::new();
    methods
        .try_reserve_exact(class.methods.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for method in &class.methods {
        if method.access_flags != 0x0401 || method.code.is_some() {
            return Err(invalid_interface());
        }
        methods.push(MethodDeclaration {
            name: class
                .utf8_bytes(method.name_index)
                .ok_or_else(invalid_interface)?
                .to_vec(),
            descriptor: class
                .utf8_bytes(method.descriptor_index)
                .ok_or_else(invalid_interface)?
                .to_vec(),
            access_flags: method.access_flags,
            program_method: None,
        });
    }
    // Native enumeration dispatch uses stable bootstrap interface identities.
    environment.by_name.insert(name.to_vec(), id);
    environment.bootstrap.push(ClassInfo {
        id,
        name: name.to_vec(),
        access_flags: class.access_flags,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: true,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods,
    });
    environment.bootstrap.last().ok_or_else(invalid_interface)
}
