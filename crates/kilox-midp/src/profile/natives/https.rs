// SPDX-License-Identifier: MPL-2.0
//! Runtime native hooks for optional host-provided MIDP 2.0 `HttpsConnection` (`https://`).

use std::time::Duration;

use crate::profile::native_api::{self, AllocationNeed, ClassId, NativeFault, NativeId};
use kilox_host::{
    HttpPollResult, HttpRequest, HttpRequestHandle, HttpResponse, HttpTransportError,
};
use kilox_vm::execution::{ExecutionError, IntMachine, SessionServiceHandler, Value};

const HTTPS_CONN_CLASS: &[u8] = b"javax/microedition/io/KiloxHttpsConnection";
const MAX_URL_BYTES: usize = 4_096;
const MAX_REQ_HEADERS_BYTES: usize = 32 * 1024;
const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_RESPONSE_HEADERS: usize = 128;
const MAX_ENVELOPE_OVERHEAD: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    if owner != HTTPS_CONN_CLASS {
        return None;
    }
    match (name, descriptor) {
        (b"nativeCheckOpen", b"(Ljava/lang/String;)V") => Some(NativeId::HttpsCheckOpen),
        (b"nativePerform", b"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[BI)[B") => {
            Some(NativeId::HttpsPerform)
        }
        (b"nativeStart", b"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[BI)J") => {
            Some(NativeId::HttpsStart)
        }
        (b"nativePoll", b"(J)[B") => Some(NativeId::HttpsPoll),
        (b"nativeCancel", b"(J)V") => Some(NativeId::HttpsCancel),
        _ => None,
    }
}

pub(super) fn perform_allocation_need() -> AllocationNeed {
    AllocationNeed::Array(MAX_RESPONSE_BYTES + MAX_ENVELOPE_OVERHEAD)
}

pub(in crate::profile) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    match id {
        NativeId::HttpsCheckOpen => check_open(machine, frame_index, services),
        NativeId::HttpsPerform => perform(machine, frame_index, services),
        NativeId::HttpsStart => start_async(machine, frame_index, services),
        NativeId::HttpsPoll => poll_async(machine, frame_index, services),
        NativeId::HttpsCancel => cancel_async(machine, frame_index, services),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn check_open(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let url = read_guest_string(machine, frame_index, 0, MAX_URL_BYTES)?;
    if !is_https_url(&url) {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    match services.and_then(|s| s.http_supports_https()) {
        Some(true) => Ok(None),
        Some(false) | None => Err(NativeFault::Guest(connection_not_found(machine))),
    }
}

fn build_https_request(
    machine: &IntMachine,
    frame_index: usize,
) -> Result<HttpRequest, NativeFault> {
    let method_str = read_guest_string(machine, frame_index, 0, 16)?;
    let method: &'static str = match method_str.as_str() {
        "GET" => "GET",
        "HEAD" => "HEAD",
        "POST" => "POST",
        _ => return Err(NativeFault::Guest(ClassId::IoException)),
    };
    let url = read_guest_string(machine, frame_index, 1, MAX_URL_BYTES)?;
    if !is_https_url(&url) {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let headers_raw = read_optional_guest_string(machine, frame_index, 2, MAX_REQ_HEADERS_BYTES)?;
    let headers = parse_request_headers(&headers_raw)?;
    let body = read_request_body(machine, frame_index, 3, 4)?;
    Ok(HttpRequest {
        method,
        url,
        headers,
        body,
        max_response_bytes: MAX_RESPONSE_BYTES,
        timeout: REQUEST_TIMEOUT,
    })
}

fn install_response_envelope(
    machine: &mut IntMachine,
    response: &HttpResponse,
) -> Result<Option<Value>, NativeFault> {
    if response.body.len() > MAX_RESPONSE_BYTES {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let envelope = encode_response_envelope(response)?;
    let id = machine
        .allocate_array(ClassId::ByteArray, envelope.len())
        .map_err(NativeFault::Host)?;
    let dst = native_api::byte_array_mut(machine, id).ok_or(ExecutionError::InvalidHeapState)?;
    for (slot, &b) in dst.iter_mut().zip(&envelope) {
        *slot = b as i8;
    }
    Ok(Some(Value::Object(id)))
}

fn perform(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let request = build_https_request(machine, frame_index)?;
    let Some(services) = services else {
        return Err(NativeFault::Guest(connection_not_found(machine)));
    };
    match services.http_supports_https() {
        Some(true) => {}
        Some(false) | None => return Err(NativeFault::Guest(connection_not_found(machine))),
    }
    let response = services.http_request(&request).map_err(map_http_error)?;
    install_response_envelope(machine, &response)
}

fn start_async(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let request = build_https_request(machine, frame_index)?;
    let Some(services) = services else {
        return Err(NativeFault::Guest(connection_not_found(machine)));
    };
    match services.http_supports_https() {
        Some(true) => {}
        Some(false) | None => return Err(NativeFault::Guest(connection_not_found(machine))),
    }
    if !services.http_supports_async() {
        return Ok(Some(Value::Long(0)));
    }
    let transport = services
        .http_transport_mut()
        .ok_or(NativeFault::Guest(ClassId::SecurityException))?;
    let handle = transport.start(&request).map_err(map_http_error)?;
    Ok(Some(Value::Long(handle.0 as i64)))
}

fn poll_async(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = match native_api::local(machine, frame_index, 0) {
        Some(Value::Long(raw)) => HttpRequestHandle(raw as u64),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    let transport = services
        .and_then(SessionServiceHandler::http_transport_mut)
        .ok_or(NativeFault::Guest(ClassId::SecurityException))?;
    match transport.poll(handle) {
        HttpPollResult::Pending => Ok(Some(Value::Null)),
        HttpPollResult::Ready(Ok(response)) => install_response_envelope(machine, &response),
        HttpPollResult::Ready(Err(err)) => Err(map_http_error(err)),
        _ => Err(NativeFault::Guest(ClassId::IoException)),
    }
}

fn cancel_async(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = match native_api::local(machine, frame_index, 0) {
        Some(Value::Long(raw)) => HttpRequestHandle(raw as u64),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    if let Some(transport) = services.and_then(SessionServiceHandler::http_transport_mut) {
        transport.cancel(handle);
    }
    Ok(None)
}

fn encode_response_envelope(response: &HttpResponse) -> Result<Vec<u8>, NativeFault> {
    let max_total = MAX_RESPONSE_BYTES + MAX_ENVELOPE_OVERHEAD;
    let mut out = Vec::new();
    let status_code = response.status_code.map_or(-1i32, i32::from);
    push_bytes(&mut out, &status_code.to_be_bytes(), max_total)?;
    push_str(
        &mut out,
        response.status_message.as_deref().unwrap_or(""),
        max_total,
    )?;

    let header_count = response.headers.len().min(MAX_RESPONSE_HEADERS);
    push_bytes(&mut out, &(header_count as u32).to_be_bytes(), max_total)?;
    for (name, value) in response.headers.iter().take(header_count) {
        push_str(&mut out, name, max_total)?;
        push_str(&mut out, value, max_total)?;
    }

    if let Some(sec) = &response.security {
        push_bytes(&mut out, &[1], max_total)?;
        push_str(&mut out, &sec.protocol_name, max_total)?;
        push_str(&mut out, &sec.protocol_version, max_total)?;
        push_str(&mut out, &sec.cipher_suite, max_total)?;
    } else {
        push_bytes(&mut out, &[0], max_total)?;
    }

    let body_len =
        u32::try_from(response.body.len()).map_err(|_| NativeFault::Guest(ClassId::IoException))?;
    push_bytes(&mut out, &body_len.to_be_bytes(), max_total)?;
    push_bytes(&mut out, &response.body, max_total)?;
    Ok(out)
}

fn push_bytes(out: &mut Vec<u8>, bytes: &[u8], max_total: usize) -> Result<(), NativeFault> {
    if out.len().saturating_add(bytes.len()) > max_total {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    out.try_reserve(bytes.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    out.extend_from_slice(bytes);
    Ok(())
}

fn push_str(out: &mut Vec<u8>, s: &str, max_total: usize) -> Result<(), NativeFault> {
    let bytes = s.as_bytes();
    let len = u32::try_from(bytes.len()).map_err(|_| NativeFault::Guest(ClassId::IoException))?;
    push_bytes(out, &len.to_be_bytes(), max_total)?;
    push_bytes(out, bytes, max_total)
}

fn parse_request_headers(raw: &str) -> Result<Vec<(String, String)>, NativeFault> {
    let mut headers = Vec::new();
    for line in raw.split('\n') {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once('\t') {
            let bad_key = name.is_empty()
                || name
                    .bytes()
                    .any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'\r' | b'\n' | b'\0' | b':'));
            let bad_val = value.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0'));
            if bad_key || bad_val {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            }
            headers.push((name.to_owned(), value.to_owned()));
        }
    }
    Ok(headers)
}

fn read_guest_string(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    max_bytes: usize,
) -> Result<String, NativeFault> {
    let val = native_api::local(machine, frame_index, slot).unwrap_or(Value::Null);
    if val == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let units = native_api::string_units(machine, val)?;
    if units.len().saturating_mul(2) > max_bytes {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    String::from_utf16(units)
        .ok()
        .filter(|s| s.len() <= max_bytes)
        .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))
}

fn read_optional_guest_string(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    max_bytes: usize,
) -> Result<String, NativeFault> {
    let val = native_api::local(machine, frame_index, slot).unwrap_or(Value::Null);
    if val == Value::Null {
        return Ok(String::new());
    }
    read_guest_string(machine, frame_index, slot, max_bytes)
}

fn read_request_body(
    machine: &IntMachine,
    frame_index: usize,
    arr_slot: usize,
    len_slot: usize,
) -> Result<Vec<u8>, NativeFault> {
    let arr_val = native_api::local(machine, frame_index, arr_slot).unwrap_or(Value::Null);
    let len_val = match native_api::local(machine, frame_index, len_slot) {
        Some(Value::Int(v)) => v,
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    if arr_val == Value::Null || len_val <= 0 {
        return Ok(Vec::new());
    }
    let Value::Object(arr_id) = arr_val else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let len = len_val as usize;
    if len > MAX_REQUEST_BODY_BYTES {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let src = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    if len > src.len() {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    out.extend(src[..len].iter().map(|&b| b as u8));
    Ok(out)
}

fn is_https_url(url: &str) -> bool {
    let Some(rest) = url
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
    else {
        return false;
    };
    if url
        .bytes()
        .any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'\r' | b'\n' | b'\0'))
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return false;
        };
        let port = match tail {
            "" => None,
            t => {
                let Some(p) = t.strip_prefix(':') else {
                    return false;
                };
                Some(p)
            }
        };
        (ipv6, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };
    if host.is_empty() {
        return false;
    }
    if let Some(p) = port {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        if p.parse::<u16>().is_err() {
            return false;
        }
    }
    true
}

fn map_http_error(err: HttpTransportError) -> NativeFault {
    match err {
        HttpTransportError::Denied => NativeFault::Guest(ClassId::SecurityException),
        _ => NativeFault::Guest(ClassId::IoException),
    }
}

fn connection_not_found(machine: &IntMachine) -> ClassId {
    native_api::named_class(
        machine,
        b"javax/microedition/io/ConnectionNotFoundException",
    )
    .unwrap_or(ClassId::IoException)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox_host::TlsSecurityInfo;

    #[test]
    fn https_url_prefix_and_request_headers_parse_cleanly() {
        assert!(is_https_url("https://example.test/"));
        assert!(is_https_url("HTTPS://example.test:8443/a"));
        assert!(!is_https_url("http://example.test/"));
        assert!(!is_https_url("ssl://example.test:443"));

        assert!(!is_https_url("https://"));
        assert!(!is_https_url("https://example.test/a\r\nX-Injected: 1"));
        assert!(!is_https_url("https://example.test:99999/"));

        let parsed = parse_request_headers("Accept\ttext/html\nX-Test\t1\n").unwrap();
        assert!(parse_request_headers("X-Bad\tval\r\nInjected: 1\n").is_err());
        assert!(parse_request_headers("Bad:Key\tval\n").is_err());
        assert_eq!(
            parsed,
            vec![
                ("Accept".to_owned(), "text/html".to_owned()),
                ("X-Test".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn response_envelope_encodes_status_headers_security_and_body() {
        let resp = HttpResponse {
            status_code: Some(200),
            status_message: Some("OK".to_owned()),
            headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
            body: b"hi".to_vec(),
            security: Some(TlsSecurityInfo {
                protocol_name: "TLS".to_owned(),
                protocol_version: "1.3".to_owned(),
                cipher_suite: "TLS_AES_128_GCM_SHA256".to_owned(),
            }),
        };
        let env = encode_response_envelope(&resp).expect("encode envelope");
        assert_eq!(&env[..4], &200i32.to_be_bytes());
        assert!(env.ends_with(b"hi"));
        assert!(env.windows(3).any(|w| w == b"TLS"));
        assert!(env.windows(22).any(|w| w == b"TLS_AES_128_GCM_SHA256"));
    }
}
