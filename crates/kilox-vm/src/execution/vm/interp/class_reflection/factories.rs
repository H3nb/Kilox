// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::super::gc::AllocationNeed;
use super::mirror_tags::class_from_tag;
use super::{ClassCall, CLASS_NAME, EMPTY_CONSTRUCTOR, FACTORY};

pub(super) fn empty_constructor(info: &ClassInfo) -> Option<(usize, &MethodDeclaration)> {
    info.methods
        .iter()
        .enumerate()
        .find(|(_, method)| method.name == b"<init>" && method.descriptor == EMPTY_CONSTRUCTOR)
}

pub(super) fn check_factory_access(
    environment: &ClassEnvironment,
    class: ClassId,
    caller: ClassId,
) -> Result<(), StringFault> {
    let Some(info) = environment.class(class) else {
        diagnostics::record_runtime_detail(format!(
            "check_factory_access missing class {class:?} caller {caller:?}"
        ));
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if info.is_abstract
        || info.is_interface
        || is_array_class(class)
        || matches!(class, ClassId::Class | ClassId::Math)
    {
        return Err(StringFault::Guest(ClassId::InstantiationException));
    }
    if !class_is_accessible_from(environment, class, caller) {
        return Err(StringFault::Guest(ClassId::IllegalAccessException));
    }
    let flags = match empty_constructor(info) {
        Some((_, declaration)) => declaration.access_flags,
        None if matches!(class, ClassId::String | ClassId::NumberFormatException) => 0x0001,
        None if environment.is_bundle_class(class) => {
            return Err(StringFault::Guest(ClassId::InstantiationException));
        }
        None => return Err(ExecutionError::UnsupportedClassOperation.into()),
    };
    // A cross-package protected superclass constructor is accessible on the
    // subclass's own receiver, so it cannot construct the declaring class here.
    if !member_is_accessible_from(environment, class, flags, caller)
        || is_protected_method(flags) && !same_runtime_package(environment, class, caller)
    {
        return Err(StringFault::Guest(ClassId::IllegalAccessException));
    }
    Ok(())
}

pub fn prepare_factories(
    queue: &mut BundleMethodQueue<'_, '_>,
    caller: ClassId,
    pc: usize,
) -> Result<(), PrepareError> {
    let environment = &*queue.environment;
    let candidates = environment
        .users
        .iter()
        .chain(&environment.bootstrap)
        .filter(|info| {
            let class = info.id;
            !environment.reflection_factories.contains_key(&class)
                && !environment.is_class_assignable(
                    class,
                    queue
                        .environment
                        .application_base
                        .unwrap_or(ClassId::User(u16::MAX)),
                )
                && (environment.is_bundle_class(class)
                    || matches!(
                        class,
                        ClassId::Object
                            | ClassId::Throwable
                            | ClassId::Exception
                            | ClassId::RuntimeException
                            | ClassId::NullPointerException
                            | ClassId::IllegalMonitorStateException
                            | ClassId::String
                            | ClassId::NumberFormatException
                    )
                    || checked_exception::is_class(class))
                && check_factory_access(environment, class, caller).is_ok()
        })
        .map(|info| info.id)
        .collect::<Vec<_>>();
    for class in candidates {
        let constructor = match class {
            ClassId::String => strings::constructor_target(EMPTY_CONSTRUCTOR, queue.methods, pc)?,
            ClassId::NumberFormatException => {
                number_format_exception_constructor_target(queue.environment, queue.methods, pc)?
            }
            _ => {
                let info = queue
                    .environment
                    .class(class)
                    .ok_or(prepare_invariant(0, "factory class"))?;
                let (index, method) =
                    empty_constructor(info).ok_or(prepare_invariant(0, "factory constructor"))?;
                match method.program_method {
                    Some(id) => id,
                    None => enqueue_bundle_method(class, index, queue, pc)?,
                }
            }
        };
        class_init::enqueue(class, queue)?;
        if queue.methods.len() >= u16::MAX as usize {
            return Err(error(
                pc,
                PrepareErrorKind::UnsupportedMethod("reflective method count limit"),
            ));
        }
        queue
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
        queue
            .environment
            .reflection_factories
            .insert(class, queue.methods.len());
        // Ordinary allocation and constructor instructions keep initialization,
        // collection, guest throws and the final reference on the VM stack.
        let ops = [
            Op::AllocateObject(class),
            Op::Duplicate,
            Op::Call(constructor),
            Op::ReturnReference,
        ];
        queue.methods.push(Some(MethodProgram {
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(pc, op)| Instruction { pc, op })
                .collect(),
            code_len: ops.len(),
            max_stack: 2,
            max_locals: 1,
            parameters: vec![ValueType::Reference(ClassId::Class)],
            return_type: ReturnType::Reference(ClassId::Object),
            owner: class,
            access_flags: 0x0008,
            is_static: true,
            constructor: false,
            name: FACTORY.to_vec(),
            descriptor: b"(Ljava/lang/Class;)Ljava/lang/Object;".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        }));
    }
    Ok(())
}

pub(super) fn factory_target(
    environment: &ClassEnvironment,
    class: ClassId,
    caller: ClassId,
) -> Result<usize, StringFault> {
    check_factory_access(environment, class, caller)?;
    environment
        .reflection_factories
        .get(&class)
        .copied()
        .ok_or(ExecutionError::UnsupportedClassOperation.into())
}

pub fn is_class(id: ClassId) -> bool {
    matches!(id, ClassId::Class | ClassId::ClassNotFoundException)
}

pub fn register_classes(environment: &mut ClassEnvironment) -> Result<(), PrepareError> {
    environment
        .class_mut(ClassId::Object)
        .ok_or_else(|| prepare_invariant(0, "bootstrap Object"))?
        .methods
        .push(ClassCall::GetClass(ClassId::Object).declaration());
    for (id, name, parent, access_flags, methods) in [
        (
            ClassId::Class,
            CLASS_NAME,
            ClassId::Object,
            0x0011,
            ClassCall::METHODS
                .into_iter()
                .map(ClassCall::declaration)
                .collect(),
        ),
        (
            ClassId::ClassNotFoundException,
            b"java/lang/ClassNotFoundException".as_slice(),
            ClassId::Exception,
            0x0001,
            Vec::new(),
        ),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            superclass: Some(parent),
            access_flags,
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods,
        });
    }
    Ok(())
}

pub fn resource_referenced(classes: &[ClassFile<'_>]) -> bool {
    let (name, descriptor) = ClassCall::GetResourceAsStream.signature();
    classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Constant::Methodref { .. })
                    && method_reference(class, index as u16, 0)
                        .is_ok_and(|reference| reference == (CLASS_NAME, name, descriptor))
            })
    })
}

pub fn ensure_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    let class = environment
        .class(ClassId::Class)
        .ok_or(prepare_invariant(0, "bootstrap Class"))?;
    if class.instance_field_count != 0 {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let field = fields.len();
    fields.push(FieldProgram {
        owner: ClassId::Class,
        name: b"type".to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0012,
        is_static: false,
        slot: 0,
    });
    let class = environment
        .class_mut(ClassId::Class)
        .ok_or(prepare_invariant(0, "bootstrap Class"))?;
    class.instance_field_count = 1;
    class.instance_layout.push(field);
    // Leave declared_fields empty. A guest Fieldref cannot reach this slot.
    Ok(())
}

pub fn represented_class(environment: &ClassEnvironment, object: &ObjectRecord) -> Option<ClassId> {
    if object.class != ClassId::Class || !object.construction_complete {
        return None;
    }
    let [raw] = object.instance_fields()? else {
        return None;
    };
    let tag = decode_int_field(*raw);
    let id = class_from_tag(usize::try_from(tag).ok()?, environment)?;
    environment.class(id).map(|_| id)
}

pub fn find_class_mirror(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    class: ClassId,
) -> Option<ObjectId> {
    objects
        .iter()
        .find(|object| represented_class(environment, object) == Some(class))
        .map(|object| object.id)
}

pub(super) fn binary_name_to_internal(units: &[u16]) -> Result<Option<Vec<u8>>, ExecutionError> {
    if units.is_empty() || units.len() > u16::MAX as usize || units.contains(&u16::from(b'/')) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(units.len() * 3)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    for &unit in units {
        match unit {
            0x2e => bytes.push(b'/'),
            1..=0x7f => bytes.push(unit as u8),
            0..=0x7ff => {
                bytes.push(0xc0 | (unit >> 6) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                bytes.push(0xe0 | (unit >> 12) as u8);
                bytes.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    Ok(Some(bytes))
}

pub(super) fn resolve_name(
    environment: &ClassEnvironment,
    name: &JavaString,
) -> Result<ClassId, StringFault> {
    binary_name_to_internal(name.as_units())?
        .and_then(|internal| environment.id_for_name(&internal))
        .ok_or(StringFault::Guest(ClassId::ClassNotFoundException))
}

pub fn resource_path(
    environment: &ClassEnvironment,
    mut represented: ClassId,
    name: &JavaString,
) -> Option<String> {
    // MIDP 2.0 Application Resource Files. Resolve within the suite namespace.
    let name = String::from_utf16(name.as_units()).ok()?;
    let mut segments = Vec::new();
    let package;
    let path = if let Some(absolute) = name.strip_prefix('/') {
        absolute
    } else {
        while let Some(component) = environment.reference_component(represented) {
            represented = component;
        }
        let class_name = &environment.class(represented)?.name;
        if let Some(separator) = class_name.iter().rposition(|byte| *byte == b'/') {
            let units = JavaString::from_modified_utf8(&class_name[..separator]).ok()?;
            package = String::from_utf16(units.as_units()).ok()?;
            segments.extend(package.split('/'));
        }
        name.as_str()
    };
    if path.is_empty() || path.ends_with('/') {
        return None;
    }
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    let file = segments.last()?;
    // A terminal dot segment does not name a file, even when its parent does.
    if path.ends_with("/.")
        || path.ends_with("/..")
        || path == "."
        || path == ".."
        || file.ends_with(".class")
    {
        return None;
    }
    let len = segments.iter().map(|segment| segment.len()).sum::<usize>() + segments.len() - 1;
    (len <= crate::archive::MAX_NAME_BYTES).then(|| segments.join("/"))
}

pub fn allocation_need(
    machine: &IntMachine,
    stack: &ThreadStack,
    frame: &IntFrame,
    call: ClassCall,
) -> AllocationNeed {
    let environment = &machine.program.class_environment;
    match call {
        ClassCall::ForName => {
            if environment
                .class(ClassId::Throwable)
                .is_some_and(|class| !class.instance_layout.is_empty())
            {
                if let Some(reason) = stack
                    .peek_top(frame)
                    .and_then(|value| machine.string_value(value).ok())
                    .and_then(|name| binary_name_to_internal(name.as_units()).ok().flatten())
                    .and_then(|internal| environment.dropped_class_reasons.get(&internal))
                {
                    return AllocationNeed::ArrayStringBatch {
                        objects: 2,
                        array_bytes: 0,
                        string_bytes: reason.encode_utf16().count().saturating_mul(2),
                    };
                }
            }
            AllocationNeed::Object
        }
        ClassCall::GetName | ClassCall::ToString => {
            let bytes = stack
                .peek_top(frame)
                .and_then(|value| machine.mirror_type(value).ok())
                .and_then(|id| environment.class(id))
                .map_or(0, |info| (info.name.len() + 10) * 2);
            AllocationNeed::String(bytes)
        }
        ClassCall::NewInstance if machine.heap_limits.instance_field_slots.is_some() => {
            let Some(caller) = machine
                .program
                .methods
                .get(frame.method)
                .map(|method| method.owner)
            else {
                return AllocationNeed::Object;
            };
            let Some(receiver) = stack.peek_top(frame) else {
                return AllocationNeed::Object;
            };
            let Ok(class) = machine.mirror_type(receiver) else {
                return AllocationNeed::Object;
            };
            if factory_target(environment, class, caller).is_err() {
                return AllocationNeed::Object;
            }
            if environment.is_bundle_class(class) {
                let fields = environment
                    .class(class)
                    .map_or(0, |info| info.instance_layout.len());
                AllocationNeed::ObjectFields(fields)
            } else {
                AllocationNeed::Object
            }
        }
        ClassCall::NewInstance => AllocationNeed::Object,
        _ => AllocationNeed::Object,
    }
}
