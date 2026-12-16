// SPDX-License-Identifier: GPL-3.0-only
//! HTTP request execution (Setup -> Connected) and Connected-state response inspection.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::native_api::NativeFault;
use crate::profile::vm::MidpClass;
use kilox_host::{HttpPollResult, HttpRequest, HttpTransportError};
use kilox_vm::execution::MAX_VIRTUAL_NANOS;

const HTTP_POLL_INTERVAL_NANOS: u64 = 2_000_000;

use crate::profile::vm::{
    decode_int_field, decode_ref_field, decode_ref_value, encode_int_field, encode_ref_field,
    encode_ref_value, heap_object, heap_object_mut, ClassId, ExecutionError, IntMachine, ObjectId,
    ObjectRecord, SessionServiceHandler, Step, Value,
};
use kilox_vm::execution::cldc::strings::StringFault;

use super::binding::Call;
use super::headers::{
    decode_headers, encode_response_headers, parse_content_length, parse_header_int,
    parse_http_date,
};
use super::step::{
    connection_state, fail_machine, finish_string, header_entry_at, header_field_from_slot,
    read_guest_string, set_connection_state, CallSite,
};
use super::stream::{allocate_http_string, byte_array_length, finish_call};
use super::url::parse_http_url;
use super::{
    method_name, DATA_INPUT_STREAM, FIELD_BODY, FIELD_INPUT_OPENED, FIELD_REQUEST_BODY,
    FIELD_REQUEST_BODY_LEN, FIELD_REQUEST_HEADERS, FIELD_REQUEST_METHOD, FIELD_RESPONSE_CODE,
    FIELD_RESPONSE_HEADERS, FIELD_RESPONSE_MESSAGE, FIELD_STATE, FIELD_URL, MAX_RESPONSE_BYTES,
    MAX_RESPONSE_MESSAGE_BYTES, METHOD_GET, METHOD_HEAD, REQUEST_TIMEOUT, SECURITY, STATE_CLOSED,
    STATE_CONNECTED, STATE_CONNECTING, STATE_FAILED, STATE_SETUP,
};

pub(super) fn ensure_connected_fault(
    machine: &mut IntMachine,
    id: ObjectId,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<bool, NativeFault> {
    let state = connection_state(machine, id)?;
    match state {
        STATE_CONNECTED => return Ok(true),
        STATE_CLOSED | STATE_FAILED => {
            return Err(NativeFault::Guest(ClassId::IoException));
        }
        STATE_SETUP | STATE_CONNECTING => {}
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    }
    let Some(services) = services else {
        let _ = set_connection_state(machine, id, STATE_FAILED);
        return Err(NativeFault::Guest(SECURITY));
    };
    if state == STATE_CONNECTING {
        return poll_connecting_http(machine, id, services);
    }
    let request = build_http_request(machine, id)?;
    set_connection_state(machine, id, STATE_CONNECTING)?;
    if services.http_supports_async() {
        match services.http_start(id, &request) {
            Ok(()) => return poll_connecting_http(machine, id, services),
            Err(HttpTransportError::Denied) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Guest(SECURITY));
            }
            Err(_) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Guest(ClassId::IoException));
            }
        }
    }
    let response = match services.http_request(&request) {
        Ok(response) => response,
        Err(HttpTransportError::Denied) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(NativeFault::Guest(SECURITY));
        }
        Err(_) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(NativeFault::Guest(ClassId::IoException));
        }
    };
    install_http_response(machine, id, response, request.max_response_bytes)?;
    Ok(true)
}

fn poll_connecting_http(
    machine: &mut IntMachine,
    id: ObjectId,
    services: &mut dyn SessionServiceHandler,
) -> Result<bool, NativeFault> {
    match services.http_poll(id) {
        HttpPollResult::Pending => Ok(false),
        HttpPollResult::Ready(Ok(response)) => {
            install_http_response(machine, id, response, MAX_RESPONSE_BYTES)?;
            Ok(true)
        }
        HttpPollResult::Ready(Err(HttpTransportError::Denied)) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            Err(NativeFault::Guest(SECURITY))
        }
        HttpPollResult::Ready(Err(_)) | _ => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            Err(NativeFault::Guest(ClassId::IoException))
        }
    }
}

pub(super) fn ensure_connected(
    machine: &mut IntMachine,
    id: ObjectId,
    services: Option<&mut dyn SessionServiceHandler>,
    pc: usize,
    owns_monitor: bool,
) -> Result<(), Step> {
    let now = services
        .as_deref()
        .map_or(0, SessionServiceHandler::now_nanos);
    match ensure_connected_fault(machine, id, services) {
        Ok(true) => Ok(()),
        Ok(false) => {
            let deadline = now
                .saturating_add(HTTP_POLL_INTERVAL_NANOS)
                .min(MAX_VIRTUAL_NANOS);
            Err(Step::TimerBlocked {
                deadline,
                sequence: id.0,
            })
        }
        Err(NativeFault::Guest(class)) => {
            Err(machine.throw_implicit_exception(class, pc, owns_monitor))
        }
        Err(NativeFault::Host(reason)) => Err(fail_machine(machine, reason)),
        Err(_) => Err(fail_machine(machine, ExecutionError::InvalidHeapState)),
    }
}

fn build_http_request(machine: &IntMachine, id: ObjectId) -> Result<HttpRequest, NativeFault> {
    let fields = heap_object(&machine.objects, id)
        .and_then(ObjectRecord::instance_fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let url_value = decode_ref_value(
        *fields
            .get(FIELD_URL)
            .ok_or(ExecutionError::InvalidHeapState)?,
    );
    let url_units = machine
        .string_value(url_value)
        .map_err(|_| ExecutionError::InvalidHeapState)?
        .as_units();
    let url = String::from_utf16(url_units).map_err(|_| ExecutionError::InvalidHeapState)?;
    let parsed = parse_http_url(&url).map_err(|_| ExecutionError::InvalidHeapState)?;
    let method_code = fields
        .get(FIELD_REQUEST_METHOD)
        .copied()
        .map(decode_int_field)
        .unwrap_or(METHOD_GET);
    let req_headers = match fields
        .get(FIELD_REQUEST_HEADERS)
        .copied()
        .and_then(decode_ref_field)
    {
        Some(arr_id) => {
            let raw = machine
                .byte_array(arr_id)
                .ok_or(ExecutionError::InvalidHeapState)?;
            decode_headers(raw).ok_or(ExecutionError::InvalidHeapState)?
        }
        None => Vec::new(),
    };
    let req_body_len = match fields
        .get(FIELD_REQUEST_BODY_LEN)
        .copied()
        .map(decode_int_field)
    {
        Some(len) if len >= 0 => len as usize,
        _ => 0,
    };
    let mut req_body = Vec::new();
    if req_body_len > 0 {
        let Some(arr_id) = fields
            .get(FIELD_REQUEST_BODY)
            .copied()
            .and_then(decode_ref_field)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let raw = machine
            .byte_array(arr_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if req_body_len > raw.len() {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        req_body
            .try_reserve_exact(req_body_len)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        req_body.extend(raw[..req_body_len].iter().map(|&b| b as u8));
    }
    Ok(HttpRequest {
        method: method_name(method_code),
        url: parsed.request_url,
        headers: req_headers,
        body: req_body,
        max_response_bytes: MAX_RESPONSE_BYTES,
        timeout: REQUEST_TIMEOUT,
    })
}

fn install_http_response(
    machine: &mut IntMachine,
    id: ObjectId,
    response: kilox_host::HttpResponse,
    max_response_bytes: usize,
) -> Result<(), NativeFault> {
    if response.body.len() > max_response_bytes
        || response
            .status_code
            .is_some_and(|code| !(100..=599).contains(&code))
        || response
            .status_message
            .as_ref()
            .is_some_and(|message| message.len() > MAX_RESPONSE_MESSAGE_BYTES)
    {
        let _ = set_connection_state(machine, id, STATE_FAILED);
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let encoded_headers = if response.headers.is_empty() {
        None
    } else {
        match encode_response_headers(&response.headers) {
            Some(bytes) => Some(bytes),
            None => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Guest(ClassId::IoException));
            }
        }
    };
    let response_message = match response.status_message {
        Some(message) => match allocate_http_string(machine, &message) {
            Ok(value) => value,
            Err(StringFault::Guest(class)) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Guest(class));
            }
            Err(StringFault::Host(error)) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Host(error));
            }
        },
        None => Value::Null,
    };
    let headers_value = match encoded_headers {
        Some(bytes) => match machine.install_byte_array(bytes) {
            Ok(arr_id) => Value::Object(arr_id),
            Err(reason) => {
                let _ = set_connection_state(machine, id, STATE_FAILED);
                return Err(NativeFault::Host(reason));
            }
        },
        None => Value::Null,
    };
    let mut body = Vec::new();
    if body.try_reserve_exact(response.body.len()).is_err() {
        let _ = set_connection_state(machine, id, STATE_FAILED);
        return Err(NativeFault::Host(ExecutionError::AllocationFailed));
    }
    body.extend(response.body.into_iter().map(|byte| byte as i8));
    let body_id = match machine.install_byte_array(body) {
        Ok(id) => id,
        Err(reason) => {
            let _ = set_connection_state(machine, id, STATE_FAILED);
            return Err(NativeFault::Host(reason));
        }
    };
    let fields = heap_object_mut(&mut machine.objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .ok_or(ExecutionError::InvalidHeapState)?;
    fields[FIELD_RESPONSE_CODE] = encode_int_field(response.status_code.map_or(-1, i32::from));
    fields[FIELD_RESPONSE_MESSAGE] =
        encode_ref_value(response_message).ok_or(ExecutionError::InvalidHeapState)?;
    fields[FIELD_BODY] = encode_ref_field(Some(body_id));
    fields[FIELD_RESPONSE_HEADERS] =
        encode_ref_value(headers_value).ok_or(ExecutionError::InvalidHeapState)?;
    fields[FIELD_STATE] = encode_int_field(STATE_CONNECTED);
    Ok(())
}

pub(super) fn step_connected_call(
    machine: &mut IntMachine,
    call: Call,
    site: CallSite,
    receiver: ObjectId,
) -> Step {
    let CallSite { current, start, .. } = site;
    match call {
        Call::GetLength => step_get_length(machine, current, start, receiver),
        Call::GetType => {
            let found =
                header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, "content-type");
            finish_string(machine, site, found.as_deref())
        }
        Call::GetEncoding => {
            let found = header_field_from_slot(
                machine,
                receiver,
                FIELD_RESPONSE_HEADERS,
                "content-encoding",
            );
            finish_string(machine, site, found.as_deref())
        }
        Call::GetResponseCode => {
            let code = heap_object(&machine.objects, receiver)
                .and_then(|obj| obj.instance_int(FIELD_RESPONSE_CODE))
                .unwrap_or(-1);
            finish_call(machine, current, start, Some(Value::Int(code)))
        }
        Call::GetResponseMessage => {
            let value = heap_object(&machine.objects, receiver)
                .and_then(ObjectRecord::instance_fields)
                .and_then(|fields| fields.get(FIELD_RESPONSE_MESSAGE))
                .copied()
                .map_or(Value::Null, decode_ref_value);
            finish_call(machine, current, start, Some(value))
        }
        Call::GetHeaderFieldName
        | Call::GetHeaderFieldIndex
        | Call::GetHeaderFieldKey
        | Call::GetHeaderFieldInt
        | Call::GetHeaderFieldDate
        | Call::GetExpiration
        | Call::GetDate
        | Call::GetLastModified => step_header_query(machine, call, site, receiver),
        Call::OpenInputStream | Call::OpenDataInputStream => {
            open_input_stream(machine, site, receiver, call == Call::OpenDataInputStream)
        }
        _ => fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    }
}

fn step_get_length(
    machine: &mut IntMachine,
    current: usize,
    start: usize,
    receiver: ObjectId,
) -> Step {
    let from_header =
        header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, "content-length")
            .and_then(|raw| parse_content_length(&raw));
    let value = match from_header {
        Some(len) => len,
        None => {
            let is_head = heap_object(&machine.objects, receiver)
                .and_then(|obj| obj.instance_int(FIELD_REQUEST_METHOD))
                == Some(METHOD_HEAD);
            if is_head {
                -1
            } else {
                byte_array_length(machine, receiver).map_or(-1, |length| length as i64)
            }
        }
    };
    finish_call(machine, current, start, Some(Value::Long(value)))
}

fn step_header_query(
    machine: &mut IntMachine,
    call: Call,
    site: CallSite,
    receiver: ObjectId,
) -> Step {
    let CallSite {
        current,
        start,
        args,
        ..
    } = site;
    match call {
        Call::GetHeaderFieldName => {
            let key_val = args[1];
            let found = (key_val != Value::Null)
                .then(|| read_guest_string(machine, key_val))
                .flatten()
                .and_then(|name| {
                    header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, &name)
                });
            finish_string(machine, site, found.as_deref())
        }
        Call::GetHeaderFieldIndex | Call::GetHeaderFieldKey => {
            let Value::Int(index) = args[1] else {
                return fail_machine(machine, ExecutionError::InvalidHeapState);
            };
            let pair = usize::try_from(index)
                .ok()
                .and_then(|i| header_entry_at(machine, receiver, i));
            let text = pair.as_ref().map(|(k, v)| {
                if call == Call::GetHeaderFieldKey {
                    k.as_str()
                } else {
                    v.as_str()
                }
            });
            finish_string(machine, site, text)
        }
        Call::GetHeaderFieldInt => {
            let key_val = args[1];
            let default_value = args[2];
            let parsed = (key_val != Value::Null)
                .then(|| read_guest_string(machine, key_val))
                .flatten()
                .and_then(|name| {
                    header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, &name)
                })
                .and_then(|raw| parse_header_int(&raw))
                .map(Value::Int);
            finish_call(
                machine,
                current,
                start,
                Some(parsed.unwrap_or(default_value)),
            )
        }
        Call::GetHeaderFieldDate => {
            let key_val = args[1];
            let default_value = args[2];
            let parsed = (key_val != Value::Null)
                .then(|| read_guest_string(machine, key_val))
                .flatten()
                .and_then(|name| {
                    header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, &name)
                })
                .and_then(|raw| parse_http_date(&raw))
                .map(Value::Long);
            finish_call(
                machine,
                current,
                start,
                Some(parsed.unwrap_or(default_value)),
            )
        }
        Call::GetExpiration | Call::GetDate | Call::GetLastModified => {
            let header = match call {
                Call::GetExpiration => "expires",
                Call::GetDate => "date",
                _ => "last-modified",
            };
            let parsed = header_field_from_slot(machine, receiver, FIELD_RESPONSE_HEADERS, header)
                .and_then(|raw| parse_http_date(&raw))
                .unwrap_or(0);
            finish_call(machine, current, start, Some(Value::Long(parsed)))
        }
        _ => fail_machine(machine, ExecutionError::UnsupportedClassOperation),
    }
}

fn open_input_stream(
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
    let Some(fields) =
        heap_object(&machine.objects, receiver).and_then(ObjectRecord::instance_fields)
    else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    if fields
        .get(FIELD_INPUT_OPENED)
        .copied()
        .map(decode_int_field)
        != Some(0)
    {
        return machine.throw_implicit_exception(ClassId::IoException, pc, owns_monitor);
    }
    let Some(body_id) = fields.get(FIELD_BODY).copied().and_then(decode_ref_field) else {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    };
    if machine.byte_array(body_id).is_none() {
        return fail_machine(machine, ExecutionError::InvalidHeapState);
    }
    let stream_id = match machine.allocate_object(machine.midp_id(MidpClass::HttpInputStream)) {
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
        stream_fields[0] = encode_ref_field(Some(body_id));
        stream_fields[1] = 0;
        stream_fields[2] = 0;
        stream_fields[3] = 0;
        stream.construction_complete = true;
    }
    let result = if wrap_data {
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
    connection_fields[FIELD_INPUT_OPENED] = encode_int_field(1);
    finish_call(machine, current, start, Some(result))
}
