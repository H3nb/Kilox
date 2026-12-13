// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, explicitly hosted MIDP 2.0 HTTP GET/HEAD/POST over CLDC GCF.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::time::Duration;

use crate::profile::vm::{ClassId, Value, ValueType};

pub(crate) mod binding;
pub(crate) mod connected;
pub(crate) mod file_router;
pub(crate) use file_router::{
    enqueue_http_output_stream_methods, lower_connector_call, KILOX_CONNECTOR_NAME,
    KILOX_HTTP_OUTPUT_STREAM_NAME,
};
pub(crate) mod headers;
pub(crate) mod output;
pub(crate) mod schema;
pub(crate) mod step;
pub(crate) mod stream;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod url;

const SECURITY: ClassId = ClassId::SecurityException;

const CONNECTION_NAME: &[u8] = b"javax/microedition/io/Connection";
const INPUT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/InputConnection";
const OUTPUT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/OutputConnection";
const STREAM_CONNECTION_NAME: &[u8] = b"javax/microedition/io/StreamConnection";
const SOCKET_CONNECTION_NAME: &[u8] = b"javax/microedition/io/SocketConnection";
const CONTENT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/ContentConnection";
const HTTP_CONNECTION_NAME: &[u8] = b"javax/microedition/io/HttpConnection";
const IMPLEMENTATION_NAME: &[u8] = b"kilox/internal/HttpConnectionImpl";
pub(crate) const DATA_INPUT_STREAM: &[u8] = b"java/io/DataInputStream";
pub(crate) const DATA_OUTPUT_STREAM: &[u8] = b"java/io/DataOutputStream";
const CONNECTOR_NAME: &[u8] = b"javax/microedition/io/Connector";
const INPUT_STREAM_NAME: &[u8] = b"kilox/internal/HttpInputStream";
pub(crate) const NOT_FOUND_NAME: &[u8] = b"javax/microedition/io/ConnectionNotFoundException";
const SECURITY_NAME: &[u8] = b"java/lang/SecurityException";

pub(crate) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_HEADER_BLOCK_BYTES: usize = 32 * 1024;
pub(crate) const MAX_REQUEST_HEADERS: usize = 64;
pub(crate) const MAX_RESPONSE_HEADERS: usize = 128;
const MAX_URL_BYTES: usize = 4096;
const MAX_RESPONSE_MESSAGE_BYTES: usize = 8192;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) const FIELD_URL: usize = 0;
pub(super) const FIELD_MODE: usize = 1;
pub(super) const FIELD_STATE: usize = 2;
pub(super) const FIELD_RESPONSE_CODE: usize = 3;
pub(super) const FIELD_RESPONSE_MESSAGE: usize = 4;
pub(super) const FIELD_BODY: usize = 5;
pub(super) const FIELD_INPUT_OPENED: usize = 6;
pub(super) const FIELD_REQUEST_METHOD: usize = 7;
pub(super) const FIELD_REQUEST_HEADERS: usize = 8;
pub(super) const FIELD_RESPONSE_HEADERS: usize = 9;
pub(super) const FIELD_REQUEST_BODY: usize = 10;
pub(super) const FIELD_REQUEST_BODY_LEN: usize = 11;
pub(super) const FIELD_OUTPUT_OPENED: usize = 12;

const CONNECTION_FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (
        b"url",
        b"Ljava/lang/String;",
        ValueType::Reference(ClassId::String),
    ),
    (b"mode", b"I", ValueType::Int),
    (b"state", b"I", ValueType::Int),
    (b"responseCode", b"I", ValueType::Int),
    (
        b"responseMessage",
        b"Ljava/lang/String;",
        ValueType::Reference(ClassId::String),
    ),
    (b"body", b"[B", ValueType::Reference(ClassId::ByteArray)),
    (b"inputOpened", b"I", ValueType::Int),
    (b"requestMethod", b"I", ValueType::Int),
    (
        b"requestHeaders",
        b"[B",
        ValueType::Reference(ClassId::ByteArray),
    ),
    (
        b"responseHeaders",
        b"[B",
        ValueType::Reference(ClassId::ByteArray),
    ),
    (
        b"requestBody",
        b"[B",
        ValueType::Reference(ClassId::ByteArray),
    ),
    (b"requestBodyLen", b"I", ValueType::Int),
    (b"outputOpened", b"I", ValueType::Int),
];

const INPUT_FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (b"buffer", b"[B", ValueType::Reference(ClassId::ByteArray)),
    (b"position", b"I", ValueType::Int),
    (b"mark", b"I", ValueType::Int),
    (b"closed", b"I", ValueType::Int),
];

type StaticFieldDeclaration = (&'static [u8], &'static [u8], ValueType, Option<Value>);

const CONNECTOR_FIELDS: &[StaticFieldDeclaration] = &[
    (b"READ", b"I", ValueType::Int, Some(Value::Int(1))),
    (b"WRITE", b"I", ValueType::Int, Some(Value::Int(2))),
    (b"READ_WRITE", b"I", ValueType::Int, Some(Value::Int(3))),
];

const HTTP_CONNECTION_FIELDS: &[StaticFieldDeclaration] = &[
    (
        b"GET",
        b"Ljava/lang/String;",
        ValueType::Reference(ClassId::String),
        None,
    ),
    (
        b"HEAD",
        b"Ljava/lang/String;",
        ValueType::Reference(ClassId::String),
        None,
    ),
    (
        b"POST",
        b"Ljava/lang/String;",
        ValueType::Reference(ClassId::String),
        None,
    ),
    (b"HTTP_OK", b"I", ValueType::Int, Some(Value::Int(200))),
];

pub(super) const METHOD_GET: i32 = 0;
pub(super) const METHOD_HEAD: i32 = 1;
pub(super) const METHOD_POST: i32 = 2;

pub(super) const STATE_SETUP: i32 = 0;
pub(super) const STATE_CONNECTING: i32 = 1;
pub(super) const STATE_CONNECTED: i32 = 2;
pub(super) const STATE_FAILED: i32 = 3;
pub(super) const STATE_CLOSED: i32 = 4;

pub(super) fn method_name(code: i32) -> &'static str {
    match code {
        METHOD_HEAD => "HEAD",
        METHOD_POST => "POST",
        _ => "GET",
    }
}

pub(crate) use binding::{
    enqueue_builtin, is_class, native_call, open_call, unsupported_member, Call,
};
pub(crate) use schema::{ensure_fields, referenced, register_classes, static_string, uses};
pub(crate) use step::step;
pub(crate) use stream::allocation_need;
#[cfg(test)]
use url::{parse_http_url, UrlError};
