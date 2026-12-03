// SPDX-License-Identifier: GPL-3.0-only
//! RMS interface declarations from classlib with stable bootstrap identities.

use super::*;

const FILTER_NAME: &[u8] = b"javax/microedition/rms/RecordFilter";
const COMPARATOR_NAME: &[u8] = b"javax/microedition/rms/RecordComparator";
const ENUMERATION_NAME: &[u8] = b"javax/microedition/rms/RecordEnumeration";

pub(in crate::execution) fn is_fixed_interface(name: &[u8]) -> bool {
    matches!(name, FILTER_NAME | ENUMERATION_NAME)
}

pub(in crate::execution) fn register_classes(
    environment: &mut ClassEnvironment,
    archive: &PackageArchive<'_>,
) -> Result<(), PrepareError> {
    register_interface(environment, archive, ClassId::RecordFilter, FILTER_NAME)?;
    register_comparator(environment);
    let enumeration = register_interface(
        environment,
        archive,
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

fn register_comparator(environment: &mut ClassEnvironment) {
    let id = ClassId::RecordComparator;
    let name = COMPARATOR_NAME;
    environment.by_name.insert(name.to_vec(), id);
    environment.bootstrap.push(ClassInfo {
        id,
        name: name.to_vec(),
        access_flags: 0x0601,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: true,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: vec![MethodDeclaration {
            name: b"compare".to_vec(),
            descriptor: b"([B[B)I".to_vec(),
            access_flags: 0x0401,
            program_method: None,
        }],
    });
}

fn invalid_interface() -> PrepareError {
    error(
        0,
        PrepareErrorKind::UnsupportedMethod("invalid embedded RMS interface"),
    )
}

fn register_interface<'a>(
    environment: &'a mut ClassEnvironment,
    archive: &PackageArchive<'_>,
    id: ClassId,
    name: &[u8],
) -> Result<&'a ClassInfo, PrepareError> {
    let binary_name = std::str::from_utf8(name).map_err(|_| invalid_interface())?;
    let entry = format!("{binary_name}.class");
    let bytes = archive
        .read(&entry)
        .map_err(|_| invalid_interface())?
        .ok_or_else(invalid_interface)?;
    let class = parse_class(&bytes).map_err(|_| invalid_interface())?;
    if class.class_name_bytes() != Some(name)
        || class.access_flags != 0x0601
        || referenced_class_name(&class, class.super_class, 0)? != b"java/lang/Object"
        || !class.interfaces.is_empty()
        || !class.fields.is_empty()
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
    // Keep these two interface identities out of the user/classlib index space.
    // Frames and type references in frozen checkpoints use their fixed IDs.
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
