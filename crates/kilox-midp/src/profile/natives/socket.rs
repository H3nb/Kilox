// SPDX-License-Identifier: GPL-3.0-only
//! Runtime native hooks for optional host-provided MIDP 2.0 `SocketConnection` (`socket://host:port`).

use core::net::Ipv6Addr;
use std::time::Duration;

use crate::profile::native_api::{self, AllocationNeed, ClassId, NativeFault, NativeId};
use kilox_host::{
    SocketHandle, SocketOpenRequest, SocketOption, SocketTransport, SocketTransportError,
};
use kilox_vm::execution::{ExecutionError, IntMachine, SessionServiceHandler, Value};

const SOCKET_CONN_CLASS: &[u8] = b"javax/microedition/io/KiloxSocketConnection";
const MAX_SOCKET_URL_BYTES: usize = 4_096;
const MAX_SOCKET_IO_BYTES: usize = 16_384;
const MAX_SOCKET_ADDRESS_BYTES: usize = 512;
const SOCKET_OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const IO_WOULD_BLOCK: i32 = -2;

pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    if owner != SOCKET_CONN_CLASS {
        return None;
    }
    match (name, descriptor) {
        (b"nativeOpen", b"(Ljava/lang/String;Z)J") => Some(NativeId::SocketOpen),
        (b"nativePollOpen", b"(J)I") => Some(NativeId::SocketPollOpen),
        (b"nativeRead", b"(J[BII)I") => Some(NativeId::SocketRead),
        (b"nativeWrite", b"(J[BII)I") => Some(NativeId::SocketWrite),
        (b"nativeFlush", b"(J)Z") => Some(NativeId::SocketFlush),
        (b"nativeAvailable", b"(J)I") => Some(NativeId::SocketAvailable),
        (b"nativeShutdownInput", b"(J)V") => Some(NativeId::SocketShutdownInput),
        (b"nativeShutdownOutput", b"(J)V") => Some(NativeId::SocketShutdownOutput),
        (b"nativeClose", b"(J)V") => Some(NativeId::SocketClose),
        (b"nativeSetOption", b"(JII)V") => Some(NativeId::SocketSetOption),
        (b"nativeGetOption", b"(JI)I") => Some(NativeId::SocketGetOption),
        (b"nativeGetAddress", b"(J)Ljava/lang/String;") => Some(NativeId::SocketGetAddress),
        (b"nativeGetPort", b"(J)I") => Some(NativeId::SocketGetPort),
        (b"nativeGetLocalAddress", b"(J)Ljava/lang/String;") => {
            Some(NativeId::SocketGetLocalAddress)
        }
        (b"nativeGetLocalPort", b"(J)I") => Some(NativeId::SocketGetLocalPort),
        (b"nativeGetSecurityInfo", b"(J)Ljava/lang/String;") => {
            Some(NativeId::SocketGetSecurityInfo)
        }
        _ => None,
    }
}

pub(in crate::profile) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    match id {
        NativeId::SocketOpen => socket_open(machine, frame_index, services),
        NativeId::SocketPollOpen => {
            let handle = local_handle(machine, frame_index, 0)?;
            match require_socket_mut(services)?.poll_open(handle) {
                Ok(()) => Ok(Some(Value::Int(1))),
                Err(SocketTransportError::WouldBlock) => Ok(Some(Value::Int(0))),
                Err(err) => Err(map_socket_error(err)),
            }
        }
        NativeId::SocketRead => socket_read(machine, frame_index, services),
        NativeId::SocketWrite => socket_write(machine, frame_index, services),
        NativeId::SocketFlush => {
            let handle = local_handle(machine, frame_index, 0)?;
            match require_socket_mut(services)?.flush(handle) {
                Ok(()) => Ok(Some(Value::Int(1))),
                Err(SocketTransportError::WouldBlock) => Ok(Some(Value::Int(0))),
                Err(err) => Err(map_socket_error(err)),
            }
        }
        NativeId::SocketAvailable => {
            let handle = local_handle(machine, frame_index, 0)?;
            let avail = require_socket_mut(services)?
                .available(handle)
                .map_err(map_socket_error)?;
            Ok(Some(Value::Int(i32::try_from(avail).unwrap_or(i32::MAX))))
        }
        NativeId::SocketShutdownInput => {
            let handle = local_handle(machine, frame_index, 0)?;
            require_socket_mut(services)?
                .shutdown_input(handle)
                .map_err(map_socket_error)?;
            Ok(None)
        }
        NativeId::SocketShutdownOutput => {
            let handle = local_handle(machine, frame_index, 0)?;
            require_socket_mut(services)?
                .shutdown_output(handle)
                .map_err(map_socket_error)?;
            Ok(None)
        }
        NativeId::SocketClose => {
            let handle = local_handle(machine, frame_index, 0)?;
            require_socket_mut(services)?
                .close(handle)
                .map_err(map_socket_error)?;
            Ok(None)
        }
        NativeId::SocketSetOption => socket_set_option(machine, frame_index, services),
        NativeId::SocketGetOption => socket_get_option(machine, frame_index, services),
        NativeId::SocketGetAddress => {
            let handle = local_handle(machine, frame_index, 0)?;
            let addr = require_socket(services.as_deref())?
                .remote_address(handle)
                .map_err(map_socket_error)?;
            allocate_address_string(machine, &addr)
        }
        NativeId::SocketGetPort => {
            let handle = local_handle(machine, frame_index, 0)?;
            let port = require_socket(services.as_deref())?
                .remote_port(handle)
                .map_err(map_socket_error)?;
            Ok(Some(Value::Int(i32::from(port))))
        }
        NativeId::SocketGetLocalAddress => {
            let handle = local_handle(machine, frame_index, 0)?;
            let addr = require_socket(services.as_deref())?
                .local_address(handle)
                .map_err(map_socket_error)?;
            allocate_address_string(machine, &addr)
        }
        NativeId::SocketGetLocalPort => {
            let handle = local_handle(machine, frame_index, 0)?;
            let port = require_socket(services.as_deref())?
                .local_port(handle)
                .map_err(map_socket_error)?;
            Ok(Some(Value::Int(i32::from(port))))
        }
        NativeId::SocketGetSecurityInfo => {
            let handle = local_handle(machine, frame_index, 0)?;
            let info = require_socket(services.as_deref())?
                .security_info(handle)
                .map_err(map_socket_error)?
                .ok_or(NativeFault::Guest(ClassId::IoException))?;
            let encoded = format!(
                "{}\n{}\n{}",
                info.protocol_name, info.protocol_version, info.cipher_suite
            );
            allocate_address_string(machine, &encoded)
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn address_allocation_need() -> AllocationNeed {
    AllocationNeed::String(MAX_SOCKET_ADDRESS_BYTES * 2)
}

fn socket_open(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let url_val = native_api::local(machine, frame_index, 0).unwrap_or(Value::Null);
    if url_val == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let units = native_api::string_units(machine, url_val)?;
    if units.len().saturating_mul(2) > MAX_SOCKET_URL_BYTES {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let url = String::from_utf16(units)
        .ok()
        .filter(|s| s.len() <= MAX_SOCKET_URL_BYTES)
        .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))?;
    let (host, port, tls) = match parse_socket_url(&url) {
        Ok(parsed) => parsed,
        Err(SocketUrlError::Invalid) => {
            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
        }
        Err(SocketUrlError::ServerSocketUnsupported) => {
            return Err(NativeFault::Guest(connection_not_found(machine)));
        }
    };
    let transport = require_socket_mut(services)?;
    if tls && !transport.supports_tls() {
        return Err(NativeFault::Guest(connection_not_found(machine)));
    }
    let request = SocketOpenRequest {
        host,
        port,
        timeout: SOCKET_OPEN_TIMEOUT,
        tls,
    };
    let handle = transport.open(&request).map_err(map_socket_error)?;
    Ok(Some(Value::Long(handle.0 as i64)))
}

fn socket_read(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = local_handle(machine, frame_index, 0)?;
    let arr_val = native_api::local(machine, frame_index, 2).unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 3)?;
    let len = local_int(machine, frame_index, 4)?;
    let arr_len = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .len();
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    if start.checked_add(count).is_none_or(|end| end > arr_len) {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    }
    if count == 0 {
        return Ok(Some(Value::Int(0)));
    }
    let clamped = count.min(MAX_SOCKET_IO_BYTES);
    let mut temp = Vec::new();
    temp.try_reserve_exact(clamped)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    temp.resize(clamped, 0);
    let n = match require_socket_mut(services)?.read(handle, &mut temp) {
        Ok(n) => n,
        Err(SocketTransportError::WouldBlock) => return Ok(Some(Value::Int(IO_WOULD_BLOCK))),
        Err(err) => return Err(map_socket_error(err)),
    };
    if n > clamped {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let dst =
        native_api::byte_array_mut(machine, arr_id).ok_or(ExecutionError::InvalidHeapState)?;
    for (slot, &byte) in dst[start..start + n].iter_mut().zip(&temp[..n]) {
        *slot = byte as i8;
    }
    Ok(Some(Value::Int(n as i32)))
}

fn socket_write(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = local_handle(machine, frame_index, 0)?;
    let arr_val = native_api::local(machine, frame_index, 2).unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 3)?;
    let len = local_int(machine, frame_index, 4)?;
    let src = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    if start.checked_add(count).is_none_or(|end| end > src.len()) {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    }
    if count == 0 {
        return Ok(Some(Value::Int(0)));
    }
    let clamped = count.min(MAX_SOCKET_IO_BYTES);
    let mut temp = Vec::new();
    temp.try_reserve_exact(clamped)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    temp.extend(src[start..start + clamped].iter().map(|&b| b as u8));
    let written = match require_socket_mut(services)?.write(handle, &temp) {
        Ok(n) => n,
        Err(SocketTransportError::WouldBlock) => return Ok(Some(Value::Int(IO_WOULD_BLOCK))),
        Err(err) => return Err(map_socket_error(err)),
    };
    if written > clamped {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    Ok(Some(Value::Int(written as i32)))
}

fn socket_set_option(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = local_handle(machine, frame_index, 0)?;
    let option = decode_socket_option(local_int(machine, frame_index, 2)?)?;
    let value = local_int(machine, frame_index, 3)?;
    let valid = match option {
        SocketOption::Delay | SocketOption::Linger | SocketOption::KeepAlive => value >= 0,
        SocketOption::RcvBuf | SocketOption::SndBuf => value > 0,
        _ => false,
    };
    if !valid {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    match require_socket_mut(services)?.set_option(handle, option, value) {
        Ok(()) | Err(SocketTransportError::UnsupportedOption) => Ok(None),
        Err(err) => Err(map_socket_error(err)),
    }
}

fn socket_get_option(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let handle = local_handle(machine, frame_index, 0)?;
    let option = decode_socket_option(local_int(machine, frame_index, 2)?)?;
    match require_socket_mut(services)?.get_option(handle, option) {
        Ok(Some(value)) => Ok(Some(Value::Int(value))),
        Ok(None) | Err(SocketTransportError::UnsupportedOption) => Ok(Some(Value::Int(-1))),
        Err(err) => Err(map_socket_error(err)),
    }
}

fn decode_socket_option(code: i32) -> Result<SocketOption, NativeFault> {
    match code {
        0 => Ok(SocketOption::Delay),
        1 => Ok(SocketOption::Linger),
        2 => Ok(SocketOption::KeepAlive),
        3 => Ok(SocketOption::RcvBuf),
        4 => Ok(SocketOption::SndBuf),
        _ => Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
    }
}

fn require_socket(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<&dyn SocketTransport, NativeFault> {
    services
        .and_then(SessionServiceHandler::socket_transport)
        .ok_or(NativeFault::Guest(ClassId::SecurityException))
}

fn require_socket_mut(
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<&mut dyn SocketTransport, NativeFault> {
    services
        .and_then(SessionServiceHandler::socket_transport_mut)
        .ok_or(NativeFault::Guest(ClassId::SecurityException))
}

fn map_socket_error(err: SocketTransportError) -> NativeFault {
    match err {
        SocketTransportError::Denied => NativeFault::Guest(ClassId::SecurityException),
        SocketTransportError::InvalidOption => {
            NativeFault::Guest(ClassId::IllegalArgumentException)
        }
        _ => NativeFault::Guest(ClassId::IoException),
    }
}

fn local_handle(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<SocketHandle, NativeFault> {
    match native_api::local(machine, frame_index, slot) {
        Some(Value::Long(raw)) => Ok(SocketHandle(raw as u64)),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn local_int(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i32, NativeFault> {
    match native_api::local(machine, frame_index, slot) {
        Some(Value::Int(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn allocate_address_string(
    machine: &mut IntMachine,
    addr: &str,
) -> Result<Option<Value>, NativeFault> {
    if addr.len() > MAX_SOCKET_ADDRESS_BYTES {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let mut units = Vec::new();
    units
        .try_reserve(addr.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    units.extend(addr.encode_utf16());
    let value = kilox_vm::class_library::string::JavaString::from_owned_units(units)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    let id = machine
        .allocate_string(value, false)
        .map_err(|err| match err {
            kilox_vm::execution::cldc::strings::StringFault::Guest(class) => {
                NativeFault::Guest(class)
            }
            kilox_vm::execution::cldc::strings::StringFault::Host(err) => NativeFault::Host(err),
        })?;
    Ok(Some(Value::Object(id)))
}

fn connection_not_found(machine: &IntMachine) -> ClassId {
    native_api::named_class(
        machine,
        b"javax/microedition/io/ConnectionNotFoundException",
    )
    .unwrap_or(ClassId::User(u16::MAX))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SocketUrlError {
    Invalid,
    ServerSocketUnsupported,
}

fn parse_socket_url(url: &str) -> Result<(String, u16, bool), SocketUrlError> {
    let (authority, tls) = if url
        .get(..9)
        .is_some_and(|p| p.eq_ignore_ascii_case("socket://"))
    {
        (&url[9..], false)
    } else if url
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("ssl://"))
    {
        (&url[6..], true)
    } else {
        return Err(SocketUrlError::Invalid);
    };
    if authority.is_empty()
        || authority
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'/' | b'?' | b'#' | b'@' | b'%'))
    {
        return Err(SocketUrlError::Invalid);
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']').ok_or(SocketUrlError::Invalid)?;
        let host = &bracketed[..end];
        host.parse::<Ipv6Addr>()
            .map_err(|_| SocketUrlError::Invalid)?;
        let port_str = bracketed[end + 1..]
            .strip_prefix(':')
            .ok_or(SocketUrlError::Invalid)?;
        let port = parse_socket_port(port_str)?;
        return Ok((host.to_owned(), port, tls));
    }
    let (host, port_str) = authority.rsplit_once(':').ok_or(SocketUrlError::Invalid)?;
    if host.is_empty() {
        let _ = parse_socket_port(port_str)?;
        return Err(SocketUrlError::ServerSocketUnsupported);
    }
    if host.contains(':') || !valid_socket_host(host) {
        return Err(SocketUrlError::Invalid);
    }
    let port = parse_socket_port(port_str)?;
    Ok((host.to_owned(), port, tls))
}

fn valid_socket_host(host: &str) -> bool {
    if host.len() > 253 {
        return false;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn parse_socket_port(port: &str) -> Result<u16, SocketUrlError> {
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(SocketUrlError::Invalid);
    }
    let value = port.parse::<u32>().map_err(|_| SocketUrlError::Invalid)?;
    if !(1..=65_535).contains(&value) {
        return Err(SocketUrlError::Invalid);
    }
    Ok(value as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_socket_url_supports_socket_and_ssl_schemes() {
        assert_eq!(
            parse_socket_url("socket://example.test:8080"),
            Ok(("example.test".to_owned(), 8080, false))
        );
        assert_eq!(
            parse_socket_url("ssl://secure.example.test:443"),
            Ok(("secure.example.test".to_owned(), 443, true))
        );
        assert_eq!(
            parse_socket_url("SSL://[::1]:8443"),
            Ok(("::1".to_owned(), 8443, true))
        );
        assert_eq!(
            parse_socket_url("ssl://:443"),
            Err(SocketUrlError::ServerSocketUnsupported)
        );
        assert_eq!(
            parse_socket_url("https://example.test:443"),
            Err(SocketUrlError::Invalid)
        );
    }
}
