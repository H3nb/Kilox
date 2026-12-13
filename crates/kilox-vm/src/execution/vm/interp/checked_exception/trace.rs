// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;
use crate::class_library::integral;

pub(super) fn trace_frame_parts<'a>(
    program: &'a IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    index: usize,
) -> Result<(&'a [u8], &'a [u8], usize), ExecutionError> {
    let object = heap_object(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if !program.class_environment.is_throwable(object.class) {
        return Err(ExecutionError::InvalidHeapState);
    }
    let frame = object
        .throwable_trace
        .as_deref()
        .and_then(|trace| trace.get(index))
        .ok_or(ExecutionError::InvalidHeapState)?;
    let method = program
        .methods
        .get(frame.method_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let class_name = program
        .class_environment
        .class_name(method.owner)
        .ok_or(ExecutionError::InvalidHeapState)?;
    Ok((class_name, &method.name, frame.pc))
}

pub(super) fn trace_frame_length(
    class_name: &[u8],
    method_name: &[u8],
    pc_value: usize,
) -> Result<usize, ExecutionError> {
    let mut decimal = [0u16; 65];
    let pc_value = i64::try_from(pc_value).map_err(|_| ExecutionError::InvalidHeapState)?;
    let pc = integral::decimal_units(&mut decimal, pc_value);
    // Parsed classfile names and bootstrap names are valid modified UTF-8.
    // Every leading byte encodes one UTF-16 unit, including a lone surrogate.
    let name_units = class_name
        .iter()
        .chain(method_name)
        .filter(|&&byte| byte & 0xc0 != 0x80)
        .count();
    let length = 10usize
        .checked_add(name_units)
        .and_then(|length| length.checked_add(pc.len()))
        .filter(|length| {
            length
                .checked_mul(2)
                .is_some_and(|bytes| bytes <= strings::MAX_STRING_BYTES)
        })
        .ok_or(ExecutionError::ArrayLimitExceeded)?;
    Ok(length)
}

pub(super) fn trace_frame_text(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    index: usize,
) -> Result<JavaString, ExecutionError> {
    let (class_name_bytes, method_name_bytes, pc_value) =
        trace_frame_parts(program, objects, id, index)?;
    let length = trace_frame_length(class_name_bytes, method_name_bytes, pc_value)?;
    let class_name = JavaString::from_modified_utf8(class_name_bytes)
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let method_name = JavaString::from_modified_utf8(method_name_bytes)
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let mut decimal = [0u16; 65];
    let pc = integral::decimal_units(
        &mut decimal,
        i64::try_from(pc_value).map_err(|_| ExecutionError::InvalidHeapState)?,
    );
    let mut units = Vec::new();
    units
        .try_reserve_exact(length)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    units.extend([b'\t' as u16, b'a' as u16, b't' as u16, b' ' as u16]);
    units.extend(class_name.as_units().iter().map(|&unit| {
        if unit == b'/' as u16 {
            b'.' as u16
        } else {
            unit
        }
    }));
    units.push(b'.' as u16);
    units.extend_from_slice(method_name.as_units());
    units.extend([b'(' as u16, b'p' as u16, b'c' as u16, b' ' as u16]);
    units.extend_from_slice(pc);
    units.push(b')' as u16);
    JavaString::from_owned_units(units).map_err(|_| ExecutionError::InvalidHeapState)
}

pub fn trace_frame_allocation_need(
    machine: &IntMachine,
    stack: &ThreadStack,
    frame: &IntFrame,
) -> Option<gc::AllocationNeed> {
    let mut args = [Value::Null; 2];
    stack.peek_logical_args_opt(frame, 2, &mut args)?;
    let Value::Object(id) = args[0] else {
        return Some(gc::AllocationNeed::Object);
    };
    let Value::Int(index) = args[1] else {
        return Some(gc::AllocationNeed::Object);
    };
    let (class_name, method_name, pc) = trace_frame_parts(
        &machine.program,
        &machine.objects,
        id,
        usize::try_from(index).ok()?,
    )
    .ok()?;
    let length = trace_frame_length(class_name, method_name, pc).ok()?;
    Some(gc::AllocationNeed::String(length * 2))
}

pub fn step_trace(machine: &mut IntMachine, current: usize, op: Op) -> Step {
    match op {
        Op::ThrowableTraceLength => {
            let mut args = [Value::Null; 1];
            let Ok(start) = machine.frame_stack_args(current, 1, &mut args) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let Value::Object(id) = args[0] else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let trace_length = heap_object(&machine.objects, id)
                .filter(|object| machine.program.class_environment.is_throwable(object.class))
                .and_then(|object| {
                    object
                        .throwable_trace
                        .as_ref()
                        .map(|trace| trace.len())
                        .or_else(|| (machine.out_of_memory == Some(id)).then_some(0))
                })
                .filter(|&length| length <= MAX_FRAMES)
                .and_then(|length| i32::try_from(length).ok());
            let Some(trace_length) = trace_length else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            if let Err(reason) =
                machine.finish_stack_call(current, start, Some(Value::Int(trace_length)))
            {
                return machine.fail_step(reason);
            }
            Step::Advanced {
                next_pc: machine.pc(),
            }
        }
        Op::ThrowableTraceFrame => {
            let mut args = [Value::Null; 2];
            let Ok(start) = machine.frame_stack_args(current, 2, &mut args) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let (Value::Object(id), Value::Int(index)) = (args[0], args[1]) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let text = match usize::try_from(index)
                .ok()
                .ok_or(ExecutionError::InvalidHeapState)
                .and_then(|index| trace_frame_text(&machine.program, &machine.objects, id, index))
            {
                Ok(text) => text,
                Err(reason) => {
                    machine.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let value = match machine.allocate_string(text, false) {
                Ok(id) => Value::Object(id),
                Err(StringFault::Host(reason)) => {
                    machine.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
                Err(StringFault::Guest(class)) => {
                    return machine.throw_implicit_exception(class, machine.pc(), false)
                }
            };
            if let Err(reason) = machine.finish_stack_call(current, start, Some(value)) {
                return machine.fail_step(reason);
            }
            Step::Advanced {
                next_pc: machine.pc(),
            }
        }
        _ => unreachable!("Throwable trace operation"),
    }
}
