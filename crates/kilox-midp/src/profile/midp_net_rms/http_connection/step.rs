// SPDX-License-Identifier: GPL-3.0-only
//! HTTP connection open, Setup-state configuration, and metadata dispatch.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    heap_object, heap_object_mut, trace, ClassId, ExecutionError, IntMachine, MachineOutcome,
    ObjectId, ObjectRecord, SessionServiceHandler, Step, TraceCategory, Value,
};
use kilox_vm::execution::cldc::strings::StringFault;

use super::binding::Call;
use super::connected::{ensure_connected, step_connected_call};
use super::headers::{find_header_last, header_at, update_request_property};
use super::output::open_output_stream;
use super::stream::{allocate_http_string, finish_call, step_input_stream};
use super::url::{parse_http_url, UrlError};
use super::{
    method_name, FIELD_BODY, FIELD_INPUT_OPENED, FIELD_MODE, FIELD_OUTPUT_OPENED,
    FIELD_REQUEST_BODY, FIELD_REQUEST_BODY_LEN, FIELD_REQUEST_HEADERS, FIELD_REQUEST_METHOD,
    FIELD_RESPONSE_CODE, FIELD_RESPONSE_HEADERS, FIELD_RESPONSE_MESSAGE, FIELD_STATE, FIELD_URL,
    MAX_URL_BYTES, METHOD_GET, METHOD_HEAD, METHOD_POST, STATE_CLOSED, STATE_SETUP,
};

#[derive(Clone, Copy)]
pub(super) struct CallSite {
    pub(super) current: usize,
    pub(super) start: usize,
    pub(super) pc: usize,
    pub(super) owns_monitor: bool,
}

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

fn step_open(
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
    let Some(url) = read_guest_url(machine, url_value) else {
        return machine.throw_implicit_exception(
            ClassId::IllegalArgumentException,
            pc,
            owns_monitor,
        );
    };
    if let Some(step) =
        super::file_router::try_dispatch_classlib_connector(machine, call, current, start, pc, &url)
    {
        return step;
    }
    if let Err(err) = parse_http_url(&url) {
        return reject_open_url(machine, current, pc, owns_monitor, &url, err);
    }
    let is_output_shorthand = matches!(
        call,
        Call::ConnectorOpenOutputStream | Call::ConnectorOpenDataOutputStream
    );
    let mode = match call {
        Call::OpenDefault
        | Call::ConnectorOpenOutputStream
        | Call::ConnectorOpenDataOutputStream => 3,
        Call::ConnectorOpenInputStream | Call::ConnectorOpenDataInputStream => 1,
        Call::OpenMode | Call::OpenModeTimeout => match machine.frames[current].stack[start + 1] {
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
    let initial_method = if is_output_shorthand {
        METHOD_POST
    } else {
        METHOD_GET
    };
    let id = match allocate_http_connection(machine, url_id, mode, initial_method) {
        Ok(id) => id,
        Err(reason) => return fail_machine(machine, reason),
    };
    if machine.trace_enabled(TraceCategory::Network) {
        let preview = trace::truncate_preview(&url);
        machine.record_trace_at_frame(
            TraceCategory::Network,
            current,
            Some(pc),
            format!("Connector.open(\"{preview}\", mode={mode}) -> ok"),
        );
    }
    let site = CallSite {
        current,
        start,
        pc,
        owns_monitor,
    };
    if matches!(
        call,
        Call::ConnectorOpenInputStream | Call::ConnectorOpenDataInputStream
    ) {
        let stream_call = if call == Call::ConnectorOpenDataInputStream {
            Call::OpenDataInputStream
        } else {
            Call::OpenInputStream
        };
        return step_connection(machine, stream_call, site, id, services);
    }
    if is_output_shorthand {
        return open_output_stream(
            machine,
            site,
            id,
            call == Call::ConnectorOpenDataOutputStream,
        );
    }
    finish_call(machine, current, start, Some(Value::Object(id)))
}

fn read_guest_url(machine: &IntMachine, value: Value) -> Option<String> {
    let units = machine.string_value(value).ok()?.as_units();
    if units.len().saturating_mul(2) > MAX_URL_BYTES {
        return None;
    }
    String::from_utf16(units)
        .ok()
        .filter(|u| u.len() <= MAX_URL_BYTES)
}

fn reject_open_url(
    machine: &mut IntMachine,
    current: usize,
    pc: usize,
    owns_monitor: bool,
    url: &str,
    err: UrlError,
) -> Step {
    let (label, class) = match err {
        UrlError::UnsupportedScheme => (
            "ConnectionNotFoundException",
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ),
        UrlError::Invalid => (
            "IllegalArgumentException",
            ClassId::IllegalArgumentException,
        ),
    };
    if machine.trace_enabled(TraceCategory::Network) {
        let preview = trace::truncate_preview(url);
        machine.record_trace_at_frame(
            TraceCategory::Network,
            current,
            Some(pc),
            format!("Connector.open(\"{preview}\") -> {label}"),
        );
    }
    machine.throw_implicit_exception(class, pc, owns_monitor)
}

fn allocate_http_connection(
    machine: &mut IntMachine,
    url_id: ObjectId,
    mode: i32,
    method: i32,
) -> Result<ObjectId, ExecutionError> {
    let id = machine.allocate_object(machine.midp_id(MidpClass::HttpConnectionImpl))?;
    let object =
        heap_object_mut(&mut machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    let fields = object
        .instance_fields_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    fields[FIELD_URL] = Value::Object(url_id);
    fields[FIELD_MODE] = Value::Int(mode);
    fields[FIELD_STATE] = Value::Int(STATE_SETUP);
    fields[FIELD_RESPONSE_CODE] = Value::Int(-1);
    fields[FIELD_RESPONSE_MESSAGE] = Value::Null;
    fields[FIELD_BODY] = Value::Null;
    fields[FIELD_INPUT_OPENED] = Value::Int(0);
    fields[FIELD_REQUEST_METHOD] = Value::Int(method);
    fields[FIELD_REQUEST_HEADERS] = Value::Null;
    fields[FIELD_RESPONSE_HEADERS] = Value::Null;
    fields[FIELD_REQUEST_BODY] = Value::Null;
    fields[FIELD_REQUEST_BODY_LEN] = Value::Int(0);
    fields[FIELD_OUTPUT_OPENED] = Value::Int(0);
    object.construction_complete = true;
    Ok(id)
}

pub(super) fn connection_state(machine: &IntMachine, id: ObjectId) -> Result<i32, ExecutionError> {
    match heap_object(&machine.objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(FIELD_STATE))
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
    fields[FIELD_STATE] = Value::Int(state);
    Ok(())
}

fn step_connection(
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
            | Call::GetRequestProperty
    ) {
        return step_metadata_getter(machine, call, site, receiver);
    }
    if call == Call::SetRequestMethod {
        return step_set_request_method(machine, site, receiver, state);
    }
    if call == Call::SetRequestProperty {
        return step_set_request_property(machine, site, receiver, state);
    }
    if matches!(call, Call::OpenOutputStream | Call::OpenDataOutputStream) {
        return open_output_stream(machine, site, receiver, call == Call::OpenDataOutputStream);
    }
    if state == STATE_CLOSED {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    if let Err(step) = ensure_connected(machine, receiver, services, pc, owns_monitor) {
        return step;
    }
    step_connected_call(machine, call, site, receiver)
}

fn step_metadata_getter(
    machine: &mut IntMachine,
    call: Call,
    site: CallSite,
    receiver: ObjectId,
) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
    } = site;
    let Some(fields) =
        heap_object(&machine.objects, receiver).and_then(ObjectRecord::instance_fields)
    else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    if call == Call::GetRequestMethod {
        let method_code = match fields.get(FIELD_REQUEST_METHOD) {
            Some(Value::Int(code)) => *code,
            _ => METHOD_GET,
        };
        return finish_string(machine, site, Some(method_name(method_code)));
    }
    if call == Call::GetRequestProperty {
        let key_val = machine.frames[current].stack[start + 1];
        if key_val == Value::Null {
            return finish_call(machine, current, start, Some(Value::Null));
        }
        let Some(key) = read_guest_string(machine, key_val) else {
            return fail_machine(machine, ExecutionError::InvalidHeapState);
        };
        let found = header_field_from_slot(machine, receiver, FIELD_REQUEST_HEADERS, &key);
        return finish_string(machine, site, found.as_deref());
    }
    let url_value = fields.get(FIELD_URL).copied().unwrap_or(Value::Null);
    if call == Call::GetUrl {
        return finish_call(machine, current, start, Some(url_value));
    }
    let Some(url) = read_guest_string(machine, url_value) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    let Ok(parsed) = parse_http_url(&url) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    if call == Call::GetPort {
        return finish_call(machine, current, start, Some(Value::Int(parsed.port)));
    }
    let text = match call {
        Call::GetProtocol => Some("http"),
        Call::GetHost => Some(parsed.host.as_str()),
        Call::GetFile => parsed.file.as_deref(),
        Call::GetRef => parsed.reference.as_deref(),
        Call::GetQuery => parsed.query.as_deref(),
        _ => return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor),
    };
    finish_string(machine, site, text)
}

fn step_set_request_method(
    machine: &mut IntMachine,
    site: CallSite,
    receiver: ObjectId,
    state: i32,
) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
    } = site;
    let requested = machine.frames[current].stack[start + 1];
    if requested == Value::Null {
        return machine.throw_implicit_exception(ClassId::NullPointerException, pc, owns_monitor);
    }
    let output_opened = heap_object(&machine.objects, receiver)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(FIELD_OUTPUT_OPENED))
        .copied()
        .unwrap_or(Value::Int(0))
        != Value::Int(0);
    if state != STATE_SETUP || output_opened {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let Some(method_str) = read_guest_string(machine, requested) else {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    };
    let code = match method_str.as_str() {
        "GET" => METHOD_GET,
        "HEAD" => METHOD_HEAD,
        "POST" => METHOD_POST,
        _ => return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor),
    };
    let Some(fields) =
        heap_object_mut(&mut machine.objects, receiver).and_then(ObjectRecord::instance_fields_mut)
    else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    fields[FIELD_REQUEST_METHOD] = Value::Int(code);
    finish_call(machine, current, start, None)
}

fn step_set_request_property(
    machine: &mut IntMachine,
    site: CallSite,
    receiver: ObjectId,
    state: i32,
) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
    } = site;
    let key_val = machine.frames[current].stack[start + 1];
    let val_val = machine.frames[current].stack[start + 2];
    if key_val == Value::Null {
        return machine.throw_implicit_exception(ClassId::NullPointerException, pc, owns_monitor);
    }
    let (output_opened, existing_headers_val) =
        match heap_object(&machine.objects, receiver).and_then(ObjectRecord::instance_fields) {
            Some(fields) => (
                fields.get(FIELD_OUTPUT_OPENED).copied() != Some(Value::Int(0)),
                fields
                    .get(FIELD_REQUEST_HEADERS)
                    .copied()
                    .unwrap_or(Value::Null),
            ),
            None => return fail_machine(machine, ExecutionError::InvalidHeapState),
        };
    if state != STATE_SETUP || output_opened {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let Some(key) = read_guest_string(machine, key_val) else {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    };
    let value = if val_val == Value::Null {
        None
    } else {
        let Some(v) = read_guest_string(machine, val_val) else {
            return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
        };
        Some(v)
    };
    let raw = match existing_headers_val {
        Value::Object(arr_id) => machine.byte_array(arr_id),
        _ => None,
    };
    let Some(updated) = update_request_property(raw, &key, value.as_deref()) else {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    };
    let stored = if updated.is_empty() {
        Value::Null
    } else {
        match machine.install_byte_array(updated) {
            Ok(id) => Value::Object(id),
            Err(reason) => return fail_machine(machine, reason),
        }
    };
    let Some(fields) =
        heap_object_mut(&mut machine.objects, receiver).and_then(ObjectRecord::instance_fields_mut)
    else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    fields[FIELD_REQUEST_HEADERS] = stored;
    finish_call(machine, current, start, None)
}

pub(super) fn read_guest_string(machine: &IntMachine, value: Value) -> Option<String> {
    let units = machine.string_value(value).ok()?.as_units();
    String::from_utf16(units).ok()
}

pub(super) fn header_field_from_slot(
    machine: &IntMachine,
    receiver: ObjectId,
    slot: usize,
    name: &str,
) -> Option<String> {
    let fields = heap_object(&machine.objects, receiver)?.instance_fields()?;
    let Value::Object(arr_id) = *fields.get(slot)? else {
        return None;
    };
    let raw = machine.byte_array(arr_id)?;
    find_header_last(raw, name)
}

pub(super) fn header_entry_at(
    machine: &IntMachine,
    receiver: ObjectId,
    index: usize,
) -> Option<(String, String)> {
    let fields = heap_object(&machine.objects, receiver)?.instance_fields()?;
    let Value::Object(arr_id) = *fields.get(FIELD_RESPONSE_HEADERS)? else {
        return None;
    };
    let raw = machine.byte_array(arr_id)?;
    header_at(raw, index)
}

pub(super) fn finish_string(machine: &mut IntMachine, site: CallSite, text: Option<&str>) -> Step {
    let CallSite {
        current,
        start,
        pc,
        owns_monitor,
    } = site;
    let Some(text) = text else {
        return finish_call(machine, current, start, Some(Value::Null));
    };
    match allocate_http_string(machine, text) {
        Ok(value) => finish_call(machine, current, start, Some(value)),
        Err(StringFault::Guest(class)) => machine.throw_implicit_exception(class, pc, owns_monitor),
        Err(StringFault::Host(reason)) => fail_machine(machine, reason),
    }
}
