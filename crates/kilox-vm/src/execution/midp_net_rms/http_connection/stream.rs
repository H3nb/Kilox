// SPDX-License-Identifier: GPL-3.0-only

use crate::class_library::string::JavaString;
use crate::execution::cldc::strings::StringFault;
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    gc, heap_object, heap_object_mut, ClassId, ExecutionError, IntFrame, IntMachine, ObjectBody,
    ObjectId, ObjectRecord, Step, Value,
};

use super::{
    CONNECTION_FIELDS, INPUT_FIELDS, MAX_RESPONSE_BYTES, MAX_RESPONSE_MESSAGE_BYTES, MAX_URL_BYTES,
    STATE_SETUP,
};

use super::binding::Call;
use super::step::{connection_state, fail_machine};

pub(super) fn byte_array_length(machine: &IntMachine, receiver: ObjectId) -> Option<usize> {
    let fields = heap_object(&machine.objects, receiver)?.instance_fields()?;
    let Value::Object(body) = *fields.get(5)? else {
        return None;
    };
    machine.byte_array(body).map(<[i8]>::len)
}

pub(super) fn step_input_stream(
    machine: &mut IntMachine,
    call: Call,
    current: usize,
    start: usize,
    receiver: ObjectId,
    pc: usize,
    owns_monitor: bool,
) -> Step {
    let closed = heap_object(&machine.objects, receiver)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(3))
        .copied()
        .unwrap_or(Value::Int(1))
        == Value::Int(1);
    if matches!(
        call,
        Call::StreamRead
            | Call::StreamReadRange
            | Call::StreamAvailable
            | Call::StreamSkip
            | Call::StreamReset
    ) && closed
    {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let (body_id, position, mark) = match heap_object(&machine.objects, receiver)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| match fields {
            [Value::Object(body), Value::Int(position), Value::Int(mark), Value::Int(_)] => {
                Some((*body, *position, *mark))
            }
            _ => None,
        }) {
        Some(state) => state,
        None => return fail_machine(machine, ExecutionError::InvalidHeapState),
    };
    let Some(bytes) = machine.byte_array(body_id) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    let len = bytes.len();
    if position < 0 || position as usize > len || mark < 0 || mark as usize > len {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    }
    let position = position as usize;
    let mut new_position = position;
    let result = match call {
        Call::StreamRead => {
            if position == len {
                Value::Int(-1)
            } else {
                let value = i32::from(bytes[position] as u8);
                new_position += 1;
                Value::Int(value)
            }
        }
        Call::StreamReadRange => {
            let [array, Value::Int(offset), Value::Int(count)] =
                machine.frames[current].stack[start + 1..]
            else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            if array == Value::Null {
                return machine.throw_implicit_exception(
                    ClassId::NullPointerException,
                    pc,
                    owns_monitor,
                );
            }
            let Value::Object(array_id) = array else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            let Some(destination_len) = machine.byte_array(array_id).map(<[i8]>::len) else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            if offset < 0
                || count < 0
                || (offset as usize)
                    .checked_add(count as usize)
                    .is_none_or(|end| end > destination_len)
            {
                return machine.throw_implicit_exception(
                    ClassId::IndexOutOfBoundsException,
                    pc,
                    owns_monitor,
                );
            }
            if count == 0 {
                Value::Int(0)
            } else if position == len {
                Value::Int(-1)
            } else {
                let copied = (count as usize).min(len - position);
                let mut source = Vec::new();
                if source.try_reserve_exact(copied).is_err() {
                    return fail_machine(machine, ExecutionError::AllocationFailed);
                }
                source.extend_from_slice(&bytes[position..position + copied]);
                let Some(ObjectRecord {
                    body: ObjectBody::ByteArray(destination),
                    ..
                }) = heap_object_mut(&mut machine.objects, array_id)
                else {
                    return fail_machine(machine, ExecutionError::InvalidHeapState);
                };
                destination[offset as usize..offset as usize + copied].copy_from_slice(&source);
                new_position += copied;
                Value::Int(copied as i32)
            }
        }
        Call::StreamAvailable => Value::Int((len - position) as i32),
        Call::StreamSkip => {
            let Value::Long(count) = machine.frames[current].stack[start + 1] else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            let skipped = count.max(0).min((len - position) as i64) as usize;
            new_position += skipped;
            Value::Long(skipped as i64)
        }
        Call::StreamMark => {
            let fields = heap_object_mut(&mut machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields_mut)
                .expect("validated HTTP input stream fields");
            fields[2] = Value::Int(position as i32);
            return finish_call(machine, current, start, None);
        }
        Call::StreamMarkSupported => Value::Int(1),
        Call::StreamReset => {
            new_position = mark as usize;
            Value::Int(0)
        }
        Call::StreamClose => {
            let fields = heap_object_mut(&mut machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields_mut)
                .expect("validated HTTP input stream fields");
            fields[3] = Value::Int(1);
            return finish_call(machine, current, start, None);
        }
        _ => return fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    };
    if new_position != position {
        let fields = heap_object_mut(&mut machine.objects, receiver)
            .and_then(ObjectRecord::instance_fields_mut)
            .expect("validated HTTP input stream fields");
        fields[1] = Value::Int(new_position as i32);
    }
    finish_call(machine, current, start, Some(result))
}

pub(super) fn finish_call(
    machine: &mut IntMachine,
    current: usize,
    start: usize,
    result: Option<Value>,
) -> Step {
    let frame = &mut machine.frames[current];
    frame.stack.truncate(start);
    if let Some(result) = result {
        frame.stack.push(result);
    }
    frame.position += 1;
    Step::Advanced {
        next_pc: machine.pc(),
    }
}

pub(in crate::execution) fn allocate_http_constant(
    machine: &mut IntMachine,
    text: &[u8],
) -> Result<Value, StringFault> {
    let mut units = Vec::new();
    units
        .try_reserve(text.len())
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    units.extend(text.iter().copied().map(u16::from));
    let value = JavaString::from_owned_units(units)
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    machine.allocate_string(value, true).map(Value::Object)
}

pub(super) fn allocate_http_string(
    machine: &mut IntMachine,
    text: &str,
) -> Result<Value, StringFault> {
    let mut units = Vec::new();
    units
        .try_reserve(text.len())
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    units.extend(text.encode_utf16());
    let value = JavaString::from_owned_units(units)
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    machine.allocate_string(value, false).map(Value::Object)
}

pub(in crate::execution) fn allocation_need(
    machine: &IntMachine,
    frame: &IntFrame,
    call: Call,
) -> Option<gc::AllocationNeed> {
    if matches!(
        call,
        Call::ConnectorOpenInputStream | Call::ConnectorOpenDataInputStream
    ) {
        return Some(gc::AllocationNeed::ArrayStringBatch {
            objects: if call == Call::ConnectorOpenDataInputStream {
                5
            } else {
                4
            },
            array_bytes: MAX_RESPONSE_BYTES,
            string_bytes: MAX_RESPONSE_MESSAGE_BYTES,
        });
    }
    if call.is_static() {
        return Some(gc::AllocationNeed::ObjectFields(CONNECTION_FIELDS.len()));
    }
    let start = frame.stack.len().checked_sub(call.parameters().len() + 1)?;
    let Value::Object(id) = frame.stack[start] else {
        return Some(gc::AllocationNeed::Object);
    };
    let object = heap_object(&machine.objects, id)?;
    let state = connection_state(machine, id).ok()?;
    if object.class == machine.midp_id(MidpClass::HttpConnectionImpl) {
        match call {
            Call::GetProtocol => Some(gc::AllocationNeed::String("http".len() * 2)),
            Call::GetHost | Call::GetFile | Call::GetRef | Call::GetQuery => {
                Some(gc::AllocationNeed::String(MAX_URL_BYTES))
            }
            Call::GetRequestMethod => Some(gc::AllocationNeed::String("GET".len() * 2)),
            Call::GetResponseCode
            | Call::GetResponseMessage
            | Call::GetLength
            | Call::OpenInputStream
            | Call::OpenDataInputStream
                if state == STATE_SETUP =>
            {
                Some(gc::AllocationNeed::ArrayStringBatch {
                    objects: if call == Call::OpenDataInputStream {
                        4
                    } else if call == Call::OpenInputStream {
                        3
                    } else {
                        2
                    },
                    array_bytes: MAX_RESPONSE_BYTES,
                    string_bytes: MAX_RESPONSE_MESSAGE_BYTES,
                })
            }
            Call::OpenInputStream => Some(gc::AllocationNeed::ObjectFields(INPUT_FIELDS.len())),
            Call::OpenDataInputStream => Some(gc::AllocationNeed::ArrayBatch {
                objects: 2,
                bytes: 0,
            }),
            _ => None,
        }
    } else if object.class == machine.midp_id(MidpClass::HttpInputStream)
        && matches!(call, Call::StreamReadRange)
    {
        Some(gc::AllocationNeed::Object)
    } else {
        None
    }
}
