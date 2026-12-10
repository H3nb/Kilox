// SPDX-License-Identifier: GPL-3.0-only
//! Guest System.out and System.err bindings for the VM diagnostics sink.

use crate::class_library::byte_array_output;
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    error, field_reference, heap_object, heap_object_mut, method_reference, referenced_class_name,
    ClassEnvironment, ClassId, ClassInfo, ExecutionError, FieldProgram, IntMachine, PrepareError,
    PrepareErrorKind, SchedulerMachine, Value, ValueType,
};

const SYSTEM: ClassId = ClassId::System;
pub(in crate::execution) const STREAM_NAME: &[u8] = b"java/io/PrintStream";
const SYSTEM_NAME: &[u8] = b"java/lang/System";
const STREAM_DESCRIPTOR: &[u8] = b"Ljava/io/PrintStream;";
const STANDARD_NAMES: [&[u8]; 2] = [b"out", b"err"];
pub(in crate::execution) const MAX_STANDARD_SINK_BYTES: usize = 64 * 1024;
const TRACE_METHOD: &[u8] = b"printStackTrace";
const TRACE_DESCRIPTOR: &[u8] = b"()V";

pub(in crate::execution) fn has_standard(environment: &ClassEnvironment) -> bool {
    environment.class(SYSTEM).is_some()
}

fn stack_trace_owner<'a>(class: &ClassFile<'a>, index: usize) -> Option<&'a [u8]> {
    if !matches!(
        class.constant_pool.get(index),
        Some(Constant::Methodref { .. })
    ) {
        return None;
    }
    let (owner, name, descriptor) = method_reference(class, index as u16, 0).ok()?;
    (name == TRACE_METHOD && descriptor == TRACE_DESCRIPTOR).then_some(owner)
}

fn bundle_type_index(types: &[(&[u8], usize)], name: &[u8]) -> Option<usize> {
    let entry = types
        .binary_search_by(|(candidate, _)| candidate.cmp(&name))
        .ok()?;
    types.get(entry).map(|(_, index)| *index)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThrowableAncestry {
    Unseen,
    InProgress,
    Throwable,
    Other,
}

fn bundle_type_is_throwable(
    environment: &ClassEnvironment,
    classes: &[ClassFile<'_>],
    types: &[(&[u8], usize)],
    states: &mut [ThrowableAncestry],
    path: &mut Vec<usize>,
    name: &[u8],
) -> bool {
    if let Some(class) = environment.id_for_name(name) {
        return environment.is_throwable(class);
    }
    let Some(mut current) = bundle_type_index(types, name) else {
        return false;
    };
    if states[current] != ThrowableAncestry::Unseen {
        return states[current] == ThrowableAncestry::Throwable;
    }

    path.clear();
    let mut result = false;
    for _ in 0..classes.len() {
        match states[current] {
            ThrowableAncestry::Other | ThrowableAncestry::InProgress => break,
            ThrowableAncestry::Throwable => {
                result = true;
                break;
            }
            ThrowableAncestry::Unseen => {}
        }
        path.push(current);
        states[current] = ThrowableAncestry::InProgress;
        let class = &classes[current];
        if class.super_class == 0 {
            break;
        }
        let Ok(parent_name) = referenced_class_name(class, class.super_class, 0) else {
            break;
        };
        if let Some(parent) = environment.id_for_name(parent_name) {
            result = environment.is_throwable(parent);
            break;
        }
        let Some(parent) = bundle_type_index(types, parent_name) else {
            break;
        };
        current = parent;
    }
    for index in path.drain(..) {
        states[index] = if result {
            ThrowableAncestry::Throwable
        } else {
            ThrowableAncestry::Other
        };
    }
    result
}

fn stack_trace_referenced(
    environment: &ClassEnvironment,
    classes: &[ClassFile<'_>],
) -> Result<bool, PrepareError> {
    if !trace_may_need_stream(classes) {
        return Ok(false);
    }

    let mut types = Vec::new();
    types
        .try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (index, class) in classes.iter().enumerate() {
        if let Some(name) = class.class_name_bytes() {
            types.push((name, index));
        }
    }
    types.sort_unstable_by_key(|(name, _)| *name);

    let mut states = Vec::new();
    states
        .try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    states.resize(classes.len(), ThrowableAncestry::Unseen);
    let mut path = Vec::new();
    path.try_reserve_exact(classes.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;

    Ok(classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .filter_map(|(index, _)| stack_trace_owner(class, index))
            .any(|owner| {
                bundle_type_is_throwable(
                    environment,
                    classes,
                    &types,
                    &mut states,
                    &mut path,
                    owner,
                )
            })
    }))
}

pub(in crate::execution) fn register(
    environment: &mut ClassEnvironment,
    classes: &[ClassFile<'_>],
) -> Result<(), PrepareError> {
    let stack_trace = stack_trace_referenced(environment, classes)?;
    let standard = stack_trace
        || classes.iter().any(|class| {
            class
                .constant_pool
                .iter()
                .enumerate()
                .any(|(index, entry)| {
                    matches!(entry, Constant::Fieldref { .. })
                        && field_reference(class, index as u16, 0).is_ok_and(
                            |(owner, name, descriptor)| {
                                owner == SYSTEM_NAME
                                    && STANDARD_NAMES.contains(&name)
                                    && descriptor == STREAM_DESCRIPTOR
                            },
                        )
                })
        });
    if standard {
        environment.by_name.insert(SYSTEM_NAME.to_vec(), SYSTEM);
        environment.bootstrap.push(ClassInfo {
            id: SYSTEM,
            name: SYSTEM_NAME.to_vec(),
            access_flags: 0x0011,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    Ok(())
}

pub(in crate::execution) fn trace_may_need_stream(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, _)| stack_trace_owner(class, index).is_some())
    })
}

pub(in crate::execution) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if !has_standard(environment) {
        return Ok(());
    }
    let stream = environment
        .id_for_name(STREAM_NAME)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    if environment
        .bundle_limits()
        .fields
        .saturating_sub(fields.len())
        < STANDARD_NAMES.len()
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(STANDARD_NAMES.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let first_slot = fields.iter().filter(|field| field.is_static).count();
    let system = environment
        .class_mut(SYSTEM)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    for (slot, name) in (first_slot..).zip(STANDARD_NAMES) {
        system.declared_fields.push(fields.len());
        fields.push(FieldProgram {
            owner: SYSTEM,
            name: name.to_vec(),
            descriptor: STREAM_DESCRIPTOR.to_vec(),
            value_type: ValueType::Reference(stream),
            constant_value: None,
            access_flags: 0x0019,
            is_static: true,
            slot,
        });
    }
    Ok(())
}

pub(in crate::execution) fn install_standard(vm: &mut IntMachine) -> Result<(), ExecutionError> {
    let Some(class) = vm.program.class_environment.class(SYSTEM) else {
        return Ok(());
    };
    let get_slot = |field: usize| {
        vm.program
            .fields
            .get(field)
            .map(|field| field.slot)
            .ok_or(ExecutionError::InvalidHeapState)
    };
    let &[out, err] = class.declared_fields.as_slice() else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let slots = [get_slot(out)?, get_slot(err)?];
    let stream_class = vm
        .program
        .class_environment
        .id_for_name(STREAM_NAME)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let destination = vm
        .program
        .class_environment
        .resolve_field(
            &vm.program.fields,
            stream_class,
            b"destination",
            b"Ljava/io/OutputStream;",
        )
        .ok_or(ExecutionError::InvalidHeapState)?;
    let destination = get_slot(destination)?;
    for slot in slots {
        let sink = vm.allocate_object(ClassId::StandardOutputSink)?;
        let storage = vm.allocate_array(
            ClassId::ByteArray,
            byte_array_output::DEFAULT_BUFFER_CAPACITY as usize,
        )?;
        vm.commit_stream(sink, Some(storage), 0)?;
        heap_object_mut(&mut vm.objects, sink)
            .ok_or(ExecutionError::InvalidHeapState)?
            .construction_complete = true;
        let stream = vm.allocate_object(stream_class)?;
        let stream_object =
            heap_object_mut(&mut vm.objects, stream).ok_or(ExecutionError::InvalidHeapState)?;
        let field = stream_object
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(destination))
            .ok_or(ExecutionError::InvalidHeapState)?;
        *field = Value::Object(sink);
        stream_object.construction_complete = true;
        vm.static_fields[slot] = Value::Object(stream);
    }
    Ok(())
}

pub(in crate::execution) fn standard_error_field(
    environment: &ClassEnvironment,
    fields: &[FieldProgram],
) -> Option<usize> {
    environment
        .resolve_field(fields, SYSTEM, b"err", STREAM_DESCRIPTOR)
        .filter(|&field| fields[field].is_static)
}

fn standard_bytes<'a>(vm: &'a IntMachine, name: &[u8]) -> Option<&'a [i8]> {
    let Value::Object(id) = vm.static_field_for_class(SYSTEM_NAME, name, STREAM_DESCRIPTOR)? else {
        return None;
    };
    let Value::Object(sink) = *heap_object(&vm.objects, id)?.instance_fields()?.first()? else {
        return None;
    };
    let (Value::Object(storage), count) = vm.stream_fields(sink).ok()? else {
        return None;
    };
    vm.byte_array(storage)?.get(..usize::try_from(count).ok()?)
}

impl IntMachine {
    /// Bytes written to the VM's CLDC standard output, when the suite links it.
    pub fn standard_output(&self) -> Option<&[i8]> {
        standard_bytes(self, b"out")
    }

    /// Bytes written to the VM's CLDC standard error, when the suite links it.
    pub fn standard_error(&self) -> Option<&[i8]> {
        standard_bytes(self, b"err")
    }
}

impl SchedulerMachine {
    /// Bytes written to the VM's CLDC standard output, when the suite links it.
    pub fn standard_output(&self) -> Option<&[i8]> {
        self.engine.standard_output()
    }

    /// Bytes written to the VM's CLDC standard error, when the suite links it.
    pub fn standard_error(&self) -> Option<&[i8]> {
        self.engine.standard_error()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::vm::checked_exception;

    fn guest_class(
        name: &'static [u8],
        parent: &'static [u8],
        calls_trace: bool,
    ) -> ClassFile<'static> {
        ClassFile {
            minor_version: 0,
            major_version: 45,
            constant_pool: vec![
                Constant::Unusable,
                Constant::Utf8(name),
                Constant::Class { name_index: 1 },
                Constant::Utf8(parent),
                Constant::Class { name_index: 3 },
                Constant::Utf8(TRACE_METHOD),
                Constant::Utf8(TRACE_DESCRIPTOR),
                Constant::NameAndType {
                    name_index: 5,
                    descriptor_index: 6,
                },
                if calls_trace {
                    Constant::Methodref {
                        class_index: 9,
                        name_and_type_index: 7,
                    }
                } else {
                    Constant::Unusable
                },
                Constant::Class { name_index: 10 },
                Constant::Utf8(name),
            ],
            access_flags: 0x0001,
            this_class: 2,
            super_class: 4,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            attributes: Vec::new(),
        }
    }

    fn environment() -> ClassEnvironment {
        let mut environment = ClassEnvironment::bootstrap();
        checked_exception::register(&mut environment, &[]);
        environment
    }

    #[test]
    fn trace_reference_follows_exact_bundle_hierarchy_without_name_suffixes() {
        let classes = [
            guest_class(b"OddTrouble", b"MiddleTrouble", true),
            guest_class(b"MiddleTrouble", b"java/lang/Exception", false),
        ];
        let mut environment = environment();
        assert!(stack_trace_referenced(&environment, &classes).unwrap());
        register(&mut environment, &classes).unwrap();
        assert!(has_standard(&environment));
    }

    #[test]
    fn non_throwable_exception_named_method_does_not_register_standard_streams() {
        let classes = [guest_class(b"PretendException", b"java/lang/Object", true)];
        let mut environment = environment();
        assert!(!stack_trace_referenced(&environment, &classes).unwrap());
        register(&mut environment, &classes).unwrap();
        assert!(!has_standard(&environment));
    }
}
