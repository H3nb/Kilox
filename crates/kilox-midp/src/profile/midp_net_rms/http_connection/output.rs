// SPDX-License-Identifier: GPL-3.0-only
//! Bounded POST/request-body OutputStream support for `HttpConnection`.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::native_api::{self, AllocationNeed, NativeFault, NativeId};
use crate::profile::vm::{
    decode_int_field, decode_ref_field, encode_int_field, encode_ref_field, heap_object,
    heap_object_mut, ClassId, ExecutionError, IntFrame, IntMachine, MidpClass, ObjectBody,
    ObjectId, ObjectRecord, SessionServiceHandler, Step, ThreadStack, Value,
};

use super::connected::ensure_connected_fault;
use super::step::{connection_state, fail_machine, CallSite};
use super::stream::finish_call;
use super::{
    DATA_OUTPUT_STREAM, FIELD_MODE, FIELD_OUTPUT_OPENED, FIELD_REQUEST_BODY,
    FIELD_REQUEST_BODY_LEN, FIELD_REQUEST_METHOD, KILOX_HTTP_OUTPUT_STREAM_NAME,
    MAX_HEADER_BLOCK_BYTES, MAX_REQUEST_BODY_BYTES, MAX_RESPONSE_BYTES, MAX_RESPONSE_MESSAGE_BYTES,
    METHOD_HEAD, STATE_CONNECTED, STATE_SETUP,
};

const INITIAL_BODY_CAPACITY: usize = 256;

pub(super) fn open_output_stream(
    machine: &mut IntMachine,
    site: CallSite,
    receiver: ObjectId,
    wrap_data: bool,
) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
        ..
    } = site;
    let (mode, state, method, output_opened) =
        match heap_object(&machine.objects, receiver).and_then(ObjectRecord::instance_fields) {
            Some(fields) => match (
                fields.get(FIELD_MODE).copied().map(decode_int_field),
                fields
                    .get(FIELD_REQUEST_METHOD)
                    .copied()
                    .map(decode_int_field),
                fields
                    .get(FIELD_OUTPUT_OPENED)
                    .copied()
                    .map(decode_int_field),
                connection_state(machine, receiver),
            ) {
                (Some(mode), Some(method), Some(output_opened), Ok(state)) => {
                    (mode, state, method, output_opened)
                }
                _ => return fail_machine(machine, ExecutionError::InvalidHeapState),
            },
            None => return fail_machine(machine, ExecutionError::InvalidHeapState),
        };
    if state != STATE_SETUP || mode != 3 || method == METHOD_HEAD || output_opened != 0 {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let Some(stream_class) = machine
        .program
        .class_environment
        .id_for_name(KILOX_HTTP_OUTPUT_STREAM_NAME)
    else {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    };
    let Some((owner_slot, closed_slot)) = output_stream_slots(machine, stream_class) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    let stream_id = match machine.allocate_object(stream_class) {
        Ok(id) => id,
        Err(reason) => return fail_machine(machine, reason),
    };
    {
        let Some(stream) = heap_object_mut(&mut machine.objects, stream_id) else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        let Some(stream_fields) = stream.instance_fields_mut() else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        stream_fields[owner_slot] = encode_ref_field(Some(receiver));
        stream_fields[closed_slot] = 0;
        stream.construction_complete = true;
    }
    let result = if wrap_data {
        let Some(data_class) = machine
            .program
            .class_environment
            .id_for_name(DATA_OUTPUT_STREAM)
        else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        let data_id = match machine.allocate_object(data_class) {
            Ok(id) => id,
            Err(reason) => return fail_machine(machine, reason),
        };
        let Some(data) = heap_object_mut(&mut machine.objects, data_id) else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        let Some(data_fields) = data.instance_fields_mut() else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        if data_fields.len() != 1 {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        }
        data_fields[0] = encode_ref_field(Some(stream_id));
        data.construction_complete = true;
        Value::Object(data_id)
    } else {
        Value::Object(stream_id)
    };
    let Some(connection_fields) =
        heap_object_mut(&mut machine.objects, receiver).and_then(ObjectRecord::instance_fields_mut)
    else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    connection_fields[FIELD_OUTPUT_OPENED] = encode_int_field(1);
    finish_call(machine, current, start, Some(result))
}

fn output_stream_slots(machine: &IntMachine, stream_class: ClassId) -> Option<(usize, usize)> {
    let class = machine.program.class_environment.class(stream_class)?;
    let mut owner_slot = None;
    let mut closed_slot = None;
    for (slot, &field_id) in class.instance_layout.iter().enumerate() {
        let field = machine.program.fields.get(field_id)?;
        if field.name == b"owner" {
            owner_slot = Some(slot);
        } else if field.name == b"closed" {
            closed_slot = Some(slot);
        }
    }
    Some((owner_slot?, closed_slot?))
}

pub(crate) fn resolve_native(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    if owner != KILOX_HTTP_OUTPUT_STREAM_NAME {
        return None;
    }
    match (name, descriptor) {
        (b"nativeWriteByte", b"(Ljavax/microedition/io/HttpConnection;I)V") => {
            Some(NativeId::HttpOutputWriteByte)
        }
        (b"nativeWriteBytes", b"(Ljavax/microedition/io/HttpConnection;[BII)V") => {
            Some(NativeId::HttpOutputWriteBytes)
        }
        (b"nativeFlush", b"(Ljavax/microedition/io/HttpConnection;)V") => {
            Some(NativeId::HttpOutputFlush)
        }
        (b"nativeClose", b"(Ljavax/microedition/io/HttpConnection;)Z") => {
            Some(NativeId::HttpOutputClose)
        }
        _ => None,
    }
}

pub(crate) fn invoke_native(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let conn_id = match native_api::local(machine, frame_index, 0) {
        Some(Value::Object(id)) => id,
        Some(Value::Null) => return Err(NativeFault::Guest(ClassId::NullPointerException)),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    let is_http = heap_object(&machine.objects, conn_id)
        .is_some_and(|obj| obj.class == machine.midp_id(MidpClass::HttpConnectionImpl));
    if !is_http {
        return Err(ExecutionError::InvalidHeapState.into());
    }
    match id {
        NativeId::HttpOutputWriteByte => {
            let byte = match native_api::local(machine, frame_index, 1) {
                Some(Value::Int(b)) => b as i8,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            append_body_bytes(machine, conn_id, &[byte])?;
            Ok(None)
        }
        NativeId::HttpOutputWriteBytes => {
            let array_id = match native_api::local(machine, frame_index, 1) {
                Some(Value::Object(id)) => id,
                Some(Value::Null) => return Err(NativeFault::Guest(ClassId::NullPointerException)),
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let offset = match native_api::local(machine, frame_index, 2) {
                Some(Value::Int(v)) => v,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let len = match native_api::local(machine, frame_index, 3) {
                Some(Value::Int(v)) => v,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let src = machine
                .byte_array(array_id)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let start = usize::try_from(offset)
                .map_err(|_| NativeFault::Guest(ClassId::IndexOutOfBoundsException))?;
            let count = usize::try_from(len)
                .map_err(|_| NativeFault::Guest(ClassId::IndexOutOfBoundsException))?;
            let end = start
                .checked_add(count)
                .filter(|&end| end <= src.len())
                .ok_or(NativeFault::Guest(ClassId::IndexOutOfBoundsException))?;
            let mut copy = Vec::new();
            copy.try_reserve_exact(count)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            copy.extend_from_slice(&src[start..end]);
            append_body_bytes(machine, conn_id, &copy)?;
            Ok(None)
        }
        NativeId::HttpOutputFlush => {
            let state = connection_state(machine, conn_id)?;
            if state != STATE_SETUP && state != STATE_CONNECTED {
                return Err(NativeFault::Guest(ClassId::IoException));
            }
            Ok(None)
        }
        NativeId::HttpOutputClose => {
            let state = connection_state(machine, conn_id)?;
            if let Some(record) = heap_object_mut(&mut machine.objects, conn_id) {
                record.set_instance_int(FIELD_OUTPUT_OPENED, 2);
            }
            if state == STATE_SETUP || state == super::STATE_CONNECTING {
                let ready = ensure_connected_fault(machine, conn_id, services)?;
                return Ok(Some(Value::Int(i32::from(ready))));
            }
            Ok(Some(Value::Int(1)))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(crate) fn native_allocation_need(
    id: NativeId,
    machine: &IntMachine,
    stack: &ThreadStack,
    frame: &IntFrame,
) -> Option<AllocationNeed> {
    let conn_id = match native_api::frame_local(stack, frame, 0)? {
        Value::Object(id) => id,
        _ => return Some(AllocationNeed::Object),
    };
    match id {
        NativeId::HttpOutputWriteByte => {
            let need = body_growth_need(machine, conn_id, 1);
            Some(need.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        NativeId::HttpOutputWriteBytes => {
            let len = match native_api::frame_local(stack, frame, 3) {
                Some(Value::Int(n)) if n > 0 => (n as usize).min(MAX_REQUEST_BODY_BYTES),
                _ => 0,
            };
            let need = body_growth_need(machine, conn_id, len);
            Some(need.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        NativeId::HttpOutputFlush => Some(AllocationNeed::Object),
        NativeId::HttpOutputClose => {
            if connection_state(machine, conn_id).ok() == Some(STATE_SETUP) {
                Some(AllocationNeed::ArrayStringBatch {
                    objects: 4,
                    array_bytes: MAX_RESPONSE_BYTES + MAX_HEADER_BLOCK_BYTES,
                    string_bytes: MAX_RESPONSE_MESSAGE_BYTES,
                })
            } else {
                Some(AllocationNeed::Object)
            }
        }
        _ => None,
    }
}

fn body_growth_need(machine: &IntMachine, conn_id: ObjectId, add: usize) -> Option<usize> {
    let fields = heap_object(&machine.objects, conn_id)?.instance_fields()?;
    let current_len = match fields
        .get(FIELD_REQUEST_BODY_LEN)
        .copied()
        .map(decode_int_field)
    {
        Some(n) if n >= 0 => n as usize,
        _ => 0,
    };
    let current_cap = match fields
        .get(FIELD_REQUEST_BODY)
        .copied()
        .and_then(decode_ref_field)
    {
        Some(id) => machine.byte_array(id).map_or(0, <[i8]>::len),
        None => 0,
    };
    let needed = current_len.checked_add(add)?;
    if needed <= current_cap || needed > MAX_REQUEST_BODY_BYTES {
        return None;
    }
    Some(next_body_capacity(current_cap, needed))
}

fn next_body_capacity(current: usize, needed: usize) -> usize {
    let mut cap = current.max(INITIAL_BODY_CAPACITY);
    while cap < needed {
        cap = cap.saturating_mul(2);
    }
    cap.min(MAX_REQUEST_BODY_BYTES)
}

fn append_body_bytes(
    machine: &mut IntMachine,
    conn_id: ObjectId,
    chunk: &[i8],
) -> Result<(), NativeFault> {
    let state = connection_state(machine, conn_id)?;
    if state != STATE_SETUP {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let (body_id, current_len) =
        match heap_object(&machine.objects, conn_id).and_then(ObjectRecord::instance_fields) {
            Some(fields) => match (
                fields
                    .get(FIELD_REQUEST_BODY)
                    .copied()
                    .map(decode_ref_field),
                fields
                    .get(FIELD_REQUEST_BODY_LEN)
                    .copied()
                    .map(decode_int_field),
            ) {
                (Some(body_id), Some(len)) if len >= 0 => (body_id, len as usize),
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            },
            None => return Err(ExecutionError::InvalidHeapState.into()),
        };
    let new_len = current_len
        .checked_add(chunk.len())
        .filter(|&len| len <= MAX_REQUEST_BODY_BYTES)
        .ok_or(NativeFault::Guest(ClassId::IoException))?;

    if let Some(buf_id) = body_id {
        let current_cap = machine
            .byte_array(buf_id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .len();
        if new_len <= current_cap {
            let Some(ObjectRecord {
                body: ObjectBody::ByteArray(dst),
                ..
            }) = heap_object_mut(&mut machine.objects, buf_id)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            dst[current_len..new_len].copy_from_slice(chunk);
            let fields = heap_object_mut(&mut machine.objects, conn_id)
                .and_then(ObjectRecord::instance_fields_mut)
                .ok_or(ExecutionError::InvalidHeapState)?;
            fields[FIELD_REQUEST_BODY_LEN] = encode_int_field(new_len as i32);
            return Ok(());
        }
    }

    let current_cap = match body_id {
        Some(buf_id) => machine
            .byte_array(buf_id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .len(),
        None => 0,
    };
    let next_cap = next_body_capacity(current_cap, new_len);
    let mut grown = Vec::new();
    grown
        .try_reserve_exact(next_cap)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    if let Some(buf_id) = body_id {
        let existing = machine
            .byte_array(buf_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        grown.extend_from_slice(&existing[..current_len]);
    }
    grown.extend_from_slice(chunk);
    grown.resize(next_cap, 0);
    let new_buf_id = machine.install_byte_array(grown)?;
    let fields = heap_object_mut(&mut machine.objects, conn_id)
        .and_then(ObjectRecord::instance_fields_mut)
        .ok_or(ExecutionError::InvalidHeapState)?;
    fields[FIELD_REQUEST_BODY] = encode_ref_field(Some(new_buf_id));
    fields[FIELD_REQUEST_BODY_LEN] = encode_int_field(new_len as i32);
    Ok(())
}
