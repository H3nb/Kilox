// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 `java.lang.Thread` metadata and typed guest bindings.

use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    heap_object, heap_object_mut, select_class_implementation, ClassEnvironment, ClassId,
    ExecutionError, FieldProgram, IntProgram, ObjectId, ObjectRecord, Value,
};

mod binding;
use build::{thread_state_field, thread_target_field};
mod build;

pub const NEW: i32 = 0;
pub const ALIVE: i32 = 1;
pub const TERMINATED: i32 = 2;

const THREAD_NAME: &[u8] = b"java/lang/Thread";
const TARGET_NAME: &[u8] = b"target";
const TARGET_DESCRIPTOR: &[u8] = b"Ljava/lang/Runnable;";
const STATE_NAME: &[u8] = b"state";
const STATE_DESCRIPTOR: &[u8] = b"I";
const PRIORITY_NAME: &[u8] = b"priority";
const NAME_NAME: &[u8] = b"name";
const NAME_DESCRIPTOR: &[u8] = b"Ljava/lang/String;";
const MIN_PRIORITY: i32 = 1;
pub const NORM_PRIORITY: i32 = 5;
pub const MAX_PRIORITY: i32 = 10;

fn named_field_slot(
    environment: &ClassEnvironment,
    fields: &[FieldProgram],
    field_name: &[u8],
) -> Option<usize> {
    environment
        .class(ClassId::Thread)?
        .declared_fields
        .iter()
        .find_map(|&id| {
            let field = &fields[id];
            (field.name == field_name).then_some(field.slot)
        })
}

fn priority_slot(environment: &ClassEnvironment, fields: &[FieldProgram]) -> Option<usize> {
    named_field_slot(environment, fields, PRIORITY_NAME)
}

fn name_slot(environment: &ClassEnvironment, fields: &[FieldProgram]) -> Option<usize> {
    named_field_slot(environment, fields, NAME_NAME)
}

pub fn thread_name(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Result<Option<ObjectId>, ExecutionError> {
    let slot = name_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let value = *heap_object(objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    match value {
        Value::Null => Ok(None),
        Value::Object(string_id) => Ok(Some(string_id)),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub fn set_thread_name(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    name_id: ObjectId,
) -> Result<(), ExecutionError> {
    let slot = name_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let current = heap_object_mut(objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .and_then(|fields| fields.get_mut(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    *current = Value::Object(name_id);
    Ok(())
}

pub fn has_priorities(program: &IntProgram) -> bool {
    priority_slot(&program.class_environment, &program.fields).is_some()
}

pub fn valid_priority(value: i32) -> bool {
    (MIN_PRIORITY..=MAX_PRIORITY).contains(&value)
}

pub fn priority(program: &IntProgram, objects: &[ObjectRecord], id: ObjectId) -> Option<i32> {
    let object = heap_object(objects, id)?;
    let slot = priority_slot(&program.class_environment, &program.fields)?;
    let Value::Int(value) = *object.instance_fields()?.get(slot)? else {
        return None;
    };
    valid_priority(value).then_some(value)
}

pub fn set_priority(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    value: i32,
) -> Result<(), ExecutionError> {
    let slot = priority_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let current = heap_object_mut(objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .and_then(|fields| fields.get_mut(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    *current = Value::Int(value);
    Ok(())
}

pub fn thread_class_referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
    class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::Class { name_index } => class.utf8_bytes(*name_index) == Some(THREAD_NAME),
            Constant::NameAndType {
                descriptor_index, ..
            } => class
                .utf8_bytes(*descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME)),
            _ => false,
        }) || class.fields.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME))
        }) || class.methods.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME))
        })
    })
}

fn descriptor_references_name(descriptor: &[u8], name: &[u8]) -> bool {
    descriptor.windows(name.len() + 2).any(|part| {
        part.first() == Some(&b'L')
            && part.last() == Some(&b';')
            && &part[1..part.len() - 1] == name
    })
}

pub fn run_method(program: &IntProgram, actual_class: ClassId) -> Option<usize> {
    if !program
        .class_environment
        .is_class_assignable(actual_class, ClassId::Thread)
    {
        return None;
    }
    let (owner, index) =
        select_class_implementation(&program.class_environment, actual_class, b"run", b"()V")?;
    program
        .class_environment
        .class(owner)?
        .methods
        .get(index)?
        .program_method
}

pub fn state(program: &IntProgram, objects: &[ObjectRecord], id: ObjectId) -> Option<i32> {
    let object = heap_object(objects, id)?;
    if (!object.construction_complete && !matches!(object.class, ClassId::User(_)))
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return None;
    }
    let field = thread_state_field(program)?;
    let Value::Int(state) = *object.instance_fields()?.get(field.slot)? else {
        return None;
    };
    matches!(state, NEW | ALIVE | TERMINATED).then_some(state)
}

pub fn set_state(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    state: i32,
) -> Result<(), ExecutionError> {
    if !matches!(state, NEW | ALIVE | TERMINATED) {
        return Err(ExecutionError::InvalidHeapState);
    }
    let field = thread_state_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    let object = heap_object_mut(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if (!object.construction_complete && !matches!(object.class, ClassId::User(_)))
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return Err(ExecutionError::InvalidHeapState);
    }
    let fields = object
        .instance_fields_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let value = fields
        .get_mut(field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *value = Value::Int(state);
    Ok(())
}

pub fn is_alive(
    program: &IntProgram,
    objects: &[ObjectRecord],
    receiver: Value,
) -> Result<i32, ExecutionError> {
    let Value::Object(id) = receiver else {
        return Err(ExecutionError::InvalidHeapState);
    };
    state(program, objects, id)
        .map(|state| i32::from(state == ALIVE))
        .ok_or(ExecutionError::InvalidHeapState)
}

pub fn initialize(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    receiver: ObjectId,
    constructor: ThreadConstructor,
    target: Value,
    name: Value,
    creator_priority: i32,
) -> Result<(), ExecutionError> {
    let target_field = thread_target_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    let state_field = thread_state_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    if !matches!(target, Value::Null)
        && !matches!(
            target,
            Value::Object(id)
                if heap_object(objects, id).is_some_and(|object| program
                    .class_environment
                    .is_assignable(object.class, ClassId::Runnable))
        )
    {
        return Err(ExecutionError::InvalidConstructorState);
    }
    let object = heap_object_mut(objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
    if object.construction_complete
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return Err(ExecutionError::InvalidConstructorState);
    }
    let fields = object
        .instance_fields_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let target_value = fields
        .get_mut(target_field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *target_value = if matches!(
        constructor,
        ThreadConstructor::Default | ThreadConstructor::Named
    ) {
        Value::Null
    } else {
        target
    };
    let state = fields
        .get_mut(state_field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *state = Value::Int(NEW);
    if let Some(slot) = priority_slot(&program.class_environment, &program.fields) {
        fields[slot] = Value::Int(creator_priority);
    }
    if let Some(slot) = name_slot(&program.class_environment, &program.fields) {
        fields[slot] = if matches!(
            constructor,
            ThreadConstructor::Named | ThreadConstructor::RunnableNamed
        ) {
            name
        } else {
            Value::Null
        };
    }
    Ok(())
}

pub fn format_description_units(
    objects: &[ObjectRecord],
    name_id: Option<ObjectId>,
    priority: i32,
) -> Result<Vec<u16>, ExecutionError> {
    const PREFIX: &[u8] = b"Thread[";
    const DEFAULT_NAME: &[u8] = b"Thread";
    let name_units: Option<&[u16]> = match name_id {
        None => None,
        Some(id) => match &heap_object(objects, id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .body
        {
            crate::execution::vm::ObjectBody::String { value, .. } => Some(value.as_units()),
            _ => return Err(ExecutionError::InvalidHeapState),
        },
    };
    let prio_str = priority.to_string();
    let name_len = name_units.map_or(DEFAULT_NAME.len(), <[u16]>::len);
    let total = PREFIX.len() + name_len + 1 + prio_str.len() + 1;
    let mut out = Vec::new();
    out.try_reserve_exact(total)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    out.extend(PREFIX.iter().map(|&b| u16::from(b)));
    if let Some(units) = name_units {
        out.extend_from_slice(units);
    } else {
        out.extend(DEFAULT_NAME.iter().map(|&b| u16::from(b)));
    }
    out.push(u16::from(b','));
    out.extend(prio_str.bytes().map(u16::from));
    out.push(u16::from(b']'));
    Ok(out)
}

pub fn description_byte_budget(
    program: &IntProgram,
    objects: &[ObjectRecord],
    receiver: Value,
) -> usize {
    let name_units = match receiver {
        Value::Object(id) => thread_name(program, objects, id)
            .ok()
            .flatten()
            .and_then(|sid| heap_object(objects, sid))
            .and_then(|obj| match &obj.body {
                crate::execution::vm::ObjectBody::String { value, .. } => {
                    Some(value.as_units().len())
                }
                _ => None,
            })
            .unwrap_or(6),
        _ => 6,
    };
    // "Thread[" (7) + name + "," (1) + priority (up to 11) + "]" (1)
    name_units.saturating_add(20).saturating_mul(2)
}

pub use binding::{
    ensure_fields, register_classes, resolve_priority_constant, ThreadCall, ThreadConstructor,
};
pub use build::{enqueue_builtin, prepare_run_methods};
