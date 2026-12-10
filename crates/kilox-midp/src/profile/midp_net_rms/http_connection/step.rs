// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use kilox_host::{HttpRequest, HttpTransportError};

use crate::profile::vm::{
    heap_object, heap_object_mut, trace, ClassId, ExecutionError, IntMachine, MachineOutcome,
    ObjectId, ObjectRecord, SessionServiceHandler, Step, TraceCategory, Value,
};
use kilox_vm::execution::cldc::strings::StringFault;

use super::{
    DATA_INPUT_STREAM, MAX_RESPONSE_BYTES, MAX_RESPONSE_MESSAGE_BYTES, MAX_URL_BYTES,
    REQUEST_TIMEOUT, SECURITY, STATE_CLOSED, STATE_CONNECTED, STATE_CONNECTING, STATE_FAILED,
    STATE_SETUP,
};

use super::binding::Call;
use super::stream::{allocate_http_string, byte_array_length, finish_call, step_input_stream};
use super::url::{parse_http_url, UrlError};

pub(crate) fn step(
    machine: &mut IntMachine,
    call: Call,
    current: usize,
    pc: usize,
    owns_monitor: bool,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Step {
    let parameter_count = call.parameters().len();
    let start = match machine.frames[current]
        .stack
        .len()
        .checked_sub(parameter_count + usize::from(!call.is_static()))
    {
        Some(start) => start,
        None => return fail_machine(machine, ExecutionError::InvalidHeapState),
    };
    if call.is_static() {
        return step_open(machine, call, current, start, pc, owns_monitor, services);
    }
    let receiver = match machine.frames[current].stack[start] {
        Value::Object(id) => id,
        Value::Null => {
            return machine.throw_implicit_exception(
                ClassId::NullPointerException,
                pc,
                owns_monitor,
            )
        }
        _ => return fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    };
    let class = heap_object(&machine.objects, receiver)
        .map(|object| object.class)
        .unwrap_or(machine.midp_id(MidpClass::HttpConnectionImpl));
    if class == machine.midp_id(MidpClass::HttpInputStream) {
        return step_input_stream(machine, call, current, start, receiver, pc, owns_monitor);
    }
    if class != machine.midp_id(MidpClass::HttpConnectionImpl) {
        return fail_machine(machine, ExecutionError::UnsupportedClassOperation);
    }
    step_connection(
        machine,
        call,
        CallSite {
            current,
            start,
            pc,
            owns_monitor,
        },
        receiver,
        services,
    )
}

pub(super) fn fail_machine(machine: &mut IntMachine, reason: ExecutionError) -> Step {
    machine.outcome = MachineOutcome::Failed(reason);
    Step::Failed(reason)
}

pub(super) fn step_open(
    machine: &mut IntMachine,
    call: Call,
    current: usize,
    start: usize,
    pc: usize,
    owns_monitor: bool,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Step {
    let url_value = machine.frames[current].stack[start];
    let Value::Object(url_id) = url_value else {
        return machine.throw_implicit_exception(ClassId::NullPointerException, pc, owns_monitor);
    };
    let url_units = match machine.string_value(url_value) {
        Ok(value) => value.as_units().to_vec(),
        Err(_) => {
            return machine.throw_implicit_exception(
                ClassId::IllegalArgumentException,
                pc,
                owns_monitor,
            )
        }
    };
    if url_units.len().saturating_mul(2) > MAX_URL_BYTES {
        return machine.throw_implicit_exception(
            ClassId::IllegalArgumentException,
            pc,
            owns_monitor,
        );
    }
    let Some(url) = String::from_utf16(&url_units)
        .ok()
        .filter(|u| u.len() <= MAX_URL_BYTES)
    else {
        return machine.throw_implicit_exception(
            ClassId::IllegalArgumentException,
            pc,
            owns_monitor,
        );
    };
    if let Some(step) =
        super::file_router::try_dispatch_file_connector(machine, call, current, start, pc, &url)
    {
        return step;
    }
    let parsed = match parse_http_url(&url) {
        Ok(parsed) => parsed,
        Err(UrlError::UnsupportedScheme) => {
            if machine.trace_enabled(TraceCategory::Network) {
                let preview = trace::truncate_preview(&url);
                machine.record_trace_at_frame(
                    TraceCategory::Network,
                    current,
                    Some(pc),
                    format!("Connector.open(\"{preview}\") -> ConnectionNotFoundException"),
                );
            }
            return machine.throw_implicit_exception(
                machine.midp_id(MidpClass::ConnectionNotFoundException),
                pc,
                owns_monitor,
            );
        }
        Err(UrlError::Invalid) => {
            if machine.trace_enabled(TraceCategory::Network) {
                let preview = trace::truncate_preview(&url);
                machine.record_trace_at_frame(
                    TraceCategory::Network,
                    current,
                    Some(pc),
                    format!("Connector.open(\"{preview}\") -> IllegalArgumentException"),
                );
            }
            return machine.throw_implicit_exception(
                ClassId::IllegalArgumentException,
                pc,
                owns_monitor,
            );
        }
    };
    if matches!(
        call,
        Call::ConnectorOpenOutputStream | Call::ConnectorOpenDataOutputStream
    ) {
        if machine.trace_enabled(TraceCategory::Network) {
            let preview = trace::truncate_preview(&url);
            machine.record_trace_at_frame(
                TraceCategory::Network,
                current,
                Some(pc),
                format!("Connector.openOutputStream(\"{preview}\") -> IOException"),
            );
        }
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let mode = match call {
        Call::OpenDefault => 3,
        Call::ConnectorOpenInputStream | Call::ConnectorOpenDataInputStream => 1,
        Call::OpenMode => match machine.frames[current].stack[start + 1] {
            Value::Int(mode) => mode,
            _ => return fail_machine(machine, ExecutionError::InvalidHeapState),
        },
        Call::OpenModeTimeout => match machine.frames[current].stack[start + 1] {
            Value::Int(mode) => mode,
            _ => return fail_machine(machine, ExecutionError::InvalidHeapState),
        },
        _ => return fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    };
    if !matches!(mode, 1 | 3) {
        return machine.throw_implicit_exception(
            ClassId::IllegalArgumentException,
            pc,
            owns_monitor,
        );
    }
    let id = match machine.allocate_object(machine.midp_id(MidpClass::HttpConnectionImpl)) {
        Ok(id) => id,
        Err(reason) => return fail_machine(machine, reason),
    };
    let Some(object) = heap_object_mut(&mut machine.objects, id) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    let Some(fields) = object.instance_fields_mut() else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    fields[0] = Value::Object(url_id);
    fields[1] = Value::Int(mode);
    fields[2] = Value::Int(STATE_SETUP);
    fields[3] = Value::Int(-1);
    fields[4] = Value::Null;
    fields[5] = Value::Null;
    fields[6] = Value::Int(0);
    object.construction_complete = true;
    let _ = parsed;
    if machine.trace_enabled(TraceCategory::Network) {
        let preview = trace::truncate_preview(&url);
        machine.record_trace_at_frame(
            TraceCategory::Network,
            current,
            Some(pc),
            format!("Connector.open(\"{preview}\", mode={mode}) -> ok"),
        );
    }
    if matches!(
        call,
        Call::ConnectorOpenInputStream | Call::ConnectorOpenDataInputStream
    ) {
        let stream_call = if call == Call::ConnectorOpenDataInputStream {
            Call::OpenDataInputStream
        } else {
            Call::OpenInputStream
        };
        return step_connection(
            machine,
            stream_call,
            CallSite {
                current,
                start,
                pc,
                owns_monitor,
            },
            id,
            services,
        );
    }
    let frame = &mut machine.frames[current];
    frame.stack.truncate(start);
    frame.stack.push(Value::Object(id));
    frame.position += 1;
    Step::Advanced {
        next_pc: machine.pc(),
    }
}

pub(super) fn connection_state(machine: &IntMachine, id: ObjectId) -> Result<i32, ExecutionError> {
    match heap_object(&machine.objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(2))
    {
        Some(Value::Int(state)) => Ok(*state),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub(super) fn set_connection_state(
    machine: &mut IntMachine,
    id: ObjectId,
    state: i32,
) -> Result<(), ExecutionError> {
    let fields = heap_object_mut(&mut machine.objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .ok_or(ExecutionError::InvalidHeapState)?;
    fields[2] = Value::Int(state);
    Ok(())
}

pub(super) fn ensure_connected(
    machine: &mut IntMachine,
    id: ObjectId,
    services: Option<&mut dyn SessionServiceHandler>,
    pc: usize,
    owns_monitor: bool,
) -> Result<(), Step> {
    match connection_state(machine, id) {
        Ok(STATE_CONNECTED) => return Ok(()),
        Ok(STATE_CLOSED | STATE_FAILED | STATE_CONNECTING) => {
            return Err(machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor));
        }
        Ok(STATE_SETUP) => {}
        _ => return Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    }
    let url_value = heap_object(&machine.objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.first())
        .copied()
        .unwrap_or(Value::Null);
    let Value::Object(url_id) = url_value else {
        return Err(fail_machine(machine, ExecutionError::InvalidHeapState));
    };
    let url_units = match machine.string_value(url_value) {
        Ok(value) => value.as_units().to_vec(),
        Err(_) => return Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    };
    let url = match String::from_utf16(&url_units) {
        Ok(url) => url,
        Err(_) => return Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    };
    let parsed = match parse_http_url(&url) {
        Ok(parsed) => parsed,
        Err(_) => return Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    };
    if let Err(reason) = set_connection_state(machine, id, STATE_CONNECTING) {
        return Err(fail_machine(machine, reason));
    }
    let request = HttpRequest {
        method: "GET",
        url: parsed.request_url,
        max_response_bytes: MAX_RESPONSE_BYTES,
        timeout: REQUEST_TIMEOUT,
    };
    let result = services
        .ok_or(HttpTransportError::Denied)
        .and_then(|services| services.http_request(&request));
    let response = match result {
        Ok(response) => response,
        Err(HttpTransportError::Denied) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(machine.throw_implicit_exception(SECURITY, pc, owns_monitor));
        }
        _ => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor));
        }
    };
    if response.body.len() > request.max_response_bytes
        || response
            .status_code
            .is_some_and(|code| !(100..=599).contains(&code))
        || response
            .status_message
            .as_ref()
            .is_some_and(|message| message.len() > MAX_RESPONSE_MESSAGE_BYTES)
    {
        let _ = set_connection_state(machine, id, STATE_FAILED);
        return Err(machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor));
    }
    let response_message = match response.status_message {
        Some(message) => match allocate_http_string(machine, &message) {
            Ok(value) => value,
            Err(StringFault::Guest(class)) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(machine.throw_implicit_exception(class, pc, owns_monitor));
            }
            Err(StringFault::Host(error)) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(fail_machine(machine, error));
            }
        },
        None => Value::Null,
    };
    let mut body = Vec::new();
    if body.try_reserve_exact(response.body.len()).is_err() {
        let _ = set_connection_state(machine, id, STATE_FAILED);
        return Err(fail_machine(machine, ExecutionError::AllocationFailed));
    }
    body.extend(response.body.into_iter().map(|byte| byte as i8));
    let body_id = match machine.install_byte_array(body) {
        Ok(id) => id,
        Err(reason) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(fail_machine(machine, reason));
        }
    };
    let fields = match heap_object_mut(&mut machine.objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
    {
        Some(fields) => fields,
        None => return Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    };
    fields[3] = Value::Int(response.status_code.map_or(-1, i32::from));
    fields[4] = response_message;
    fields[5] = Value::Object(body_id);
    fields[2] = Value::Int(STATE_CONNECTED);
    let _ = url_id;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct CallSite {
    current: usize,
    start: usize,
    pc: usize,
    owns_monitor: bool,
}

pub(super) fn step_connection(
    machine: &mut IntMachine,
    call: Call,
    site: CallSite,
    receiver: ObjectId,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
    } = site;
    let state = match connection_state(machine, receiver) {
        Ok(state) => state,
        Err(reason) => return fail_machine(machine, reason),
    };
    if call == Call::Close {
        if state != STATE_CLOSED {
            if let Err(reason) = set_connection_state(machine, receiver, STATE_CLOSED) {
                return fail_machine(machine, reason);
            }
        }
        return finish_call(machine, current, start, None);
    }
    if matches!(
        call,
        Call::GetUrl
            | Call::GetProtocol
            | Call::GetHost
            | Call::GetFile
            | Call::GetRef
            | Call::GetQuery
            | Call::GetPort
            | Call::GetRequestMethod
    ) {
        let url_value = heap_object(&machine.objects, receiver)
            .and_then(ObjectRecord::instance_fields)
            .and_then(|fields| fields.first())
            .copied()
            .unwrap_or(Value::Null);
        if call == Call::GetUrl {
            return finish_call(machine, current, start, Some(url_value));
        }
        let url = match machine.string_value(url_value) {
            Ok(value) => match String::from_utf16(value.as_units()) {
                Ok(url) => url,
                Err(_) => return fail_machine(machine, ExecutionError::InvalidHeapState),
            },
            Err(_) => return fail_machine(machine, ExecutionError::InvalidHeapState),
        };
        let parsed = match parse_http_url(&url) {
            Ok(parsed) => parsed,
            Err(_) => return fail_machine(machine, ExecutionError::InvalidHeapState),
        };
        let text = match call {
            Call::GetProtocol => Some("http"),
            Call::GetHost => Some(parsed.host.as_str()),
            Call::GetFile => parsed.file.as_deref(),
            Call::GetRef => parsed.reference.as_deref(),
            Call::GetQuery => parsed.query.as_deref(),
            Call::GetRequestMethod => Some("GET"),
            _ => None,
        };
        if call == Call::GetPort {
            return finish_call(machine, current, start, Some(Value::Int(parsed.port)));
        }
        let Some(text) = text else {
            return finish_call(machine, current, start, Some(Value::Null));
        };
        return match allocate_http_string(machine, text) {
            Ok(value) => finish_call(machine, current, start, Some(value)),
            Err(StringFault::Guest(class)) => {
                machine.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => fail_machine(machine, reason),
        };
    }
    if call == Call::SetRequestMethod {
        let requested = machine.frames[current].stack[start + 1];
        if requested == Value::Null {
            return machine.throw_implicit_exception(
                ClassId::NullPointerException,
                pc,
                owns_monitor,
            );
        }
        let is_get = machine.string_value(requested).is_ok_and(|value| {
            value.as_units() == b"GET".iter().map(|b| u16::from(*b)).collect::<Vec<_>>()
        });
        if state != STATE_SETUP || !is_get {
            return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
        }
        return finish_call(machine, current, start, None);
    }
    if call == Call::SetRequestProperty {
        let key = machine.frames[current].stack[start + 1];
        if key == Value::Null {
            return machine.throw_implicit_exception(
                ClassId::NullPointerException,
                pc,
                owns_monitor,
            );
        }
        if state != STATE_SETUP {
            return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
        }
        return finish_call(machine, current, start, None);
    }
    if matches!(
        call,
        Call::GetRequestProperty | Call::GetType | Call::GetEncoding
    ) {
        return finish_call(machine, current, start, Some(Value::Null));
    }
    if matches!(call, Call::OpenOutputStream | Call::OpenDataOutputStream) {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let connection_closed = state == STATE_CLOSED;
    if matches!(
        call,
        Call::GetLength
            | Call::OpenInputStream
            | Call::OpenDataInputStream
            | Call::GetResponseCode
            | Call::GetResponseMessage
            | Call::GetHeaderFieldName
            | Call::GetHeaderFieldIndex
            | Call::GetHeaderFieldInt
            | Call::GetHeaderFieldDate
            | Call::GetHeaderFieldKey
            | Call::GetExpiration
            | Call::GetDate
            | Call::GetLastModified
    ) {
        if connection_closed {
            return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
        }
        if let Err(step) = ensure_connected(machine, receiver, services, pc, owns_monitor) {
            return step;
        }
    }
    match call {
        Call::GetLength => {
            let value = byte_array_length(machine, receiver).map_or(-1, |length| length as i64);
            finish_call(machine, current, start, Some(Value::Long(value)))
        }
        Call::GetResponseCode => {
            let value = heap_object(&machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields)
                .and_then(|fields| fields.get(3))
                .copied()
                .unwrap_or(Value::Int(-1));
            finish_call(machine, current, start, Some(value))
        }
        Call::GetResponseMessage => {
            let value = heap_object(&machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields)
                .and_then(|fields| fields.get(4))
                .copied()
                .unwrap_or(Value::Null);
            finish_call(machine, current, start, Some(value))
        }
        Call::GetHeaderFieldName | Call::GetHeaderFieldIndex | Call::GetHeaderFieldKey => {
            finish_call(machine, current, start, Some(Value::Null))
        }
        Call::GetHeaderFieldInt => {
            let default_value = machine.frames[current].stack[start + 2];
            finish_call(machine, current, start, Some(default_value))
        }
        Call::GetHeaderFieldDate => {
            let default_value = machine.frames[current].stack[start + 2];
            finish_call(machine, current, start, Some(default_value))
        }
        Call::GetExpiration | Call::GetDate | Call::GetLastModified => {
            finish_call(machine, current, start, Some(Value::Long(0)))
        }
        Call::OpenInputStream | Call::OpenDataInputStream => {
            let fields = match heap_object(&machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields)
            {
                Some(fields) => fields,
                None => return fail_machine(machine, ExecutionError::InvalidHeapState),
            };
            if fields.get(6) != Some(&Value::Int(0)) {
                return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
            }
            let Some(Value::Object(body_id)) = fields.get(5).copied() else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            let body_len = match machine.byte_array(body_id) {
                Some(bytes) => bytes.len(),
                None => return fail_machine(machine, ExecutionError::InvalidHeapState),
            };
            let stream_id =
                match machine.allocate_object(machine.midp_id(MidpClass::HttpInputStream)) {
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
                stream_fields[0] = Value::Object(body_id);
                stream_fields[1] = Value::Int(0);
                stream_fields[2] = Value::Int(0);
                stream_fields[3] = Value::Int(0);
                stream.construction_complete = true;
            }
            let result = if call == Call::OpenDataInputStream {
                let Some(class) = machine
                    .program
                    .class_environment
                    .id_for_name(DATA_INPUT_STREAM)
                else {
                    return fail_machine(machine, ExecutionError::InvalidHeapState);
                };
                let data_id = match machine.allocate_object(class) {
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
                data_fields[0] = Value::Object(stream_id);
                data.construction_complete = true;
                Value::Object(data_id)
            } else {
                Value::Object(stream_id)
            };
            let _ = body_len;
            let Some(connection_fields) = heap_object_mut(&mut machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields_mut)
            else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            connection_fields[6] = Value::Int(1);
            finish_call(machine, current, start, Some(result))
        }
        Call::Close | Call::GetUrl | Call::GetRequestMethod | Call::SetRequestMethod => {
            fail_machine(machine, ExecutionError::UnsupportedClassOperation)
        }
        _ => fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    }
}
