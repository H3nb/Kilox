// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, explicitly hosted MIDP 2.0 HTTP GET over a limited CLDC GCF surface.

use std::time::Duration;

use crate::execution::vm::{ClassId, Value, ValueType};

mod binding;
mod schema;
mod step;
mod stream;
#[cfg(test)]
mod tests;
mod url;

const CONNECTION: ClassId = ClassId::Connection;
const INPUT_CONNECTION: ClassId = ClassId::InputConnection;
const OUTPUT_CONNECTION: ClassId = ClassId::OutputConnection;
const STREAM_CONNECTION: ClassId = ClassId::StreamConnection;
const CONTENT_CONNECTION: ClassId = ClassId::ContentConnection;
const HTTP_CONNECTION: ClassId = ClassId::HttpConnection;
const IMPLEMENTATION: ClassId = ClassId::HttpConnectionImpl;
const CONNECTOR: ClassId = ClassId::Connector;
const INPUT_STREAM: ClassId = ClassId::HttpInputStream;
const NOT_FOUND: ClassId = ClassId::ConnectionNotFoundException;
const SECURITY: ClassId = ClassId::SecurityException;

const CONNECTION_NAME: &[u8] = b"javax/microedition/io/Connection";
const INPUT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/InputConnection";
const OUTPUT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/OutputConnection";
const STREAM_CONNECTION_NAME: &[u8] = b"javax/microedition/io/StreamConnection";
const CONTENT_CONNECTION_NAME: &[u8] = b"javax/microedition/io/ContentConnection";
const HTTP_CONNECTION_NAME: &[u8] = b"javax/microedition/io/HttpConnection";
const IMPLEMENTATION_NAME: &[u8] = b"kilox/internal/HttpConnectionImpl";
pub(in crate::execution) const DATA_INPUT_STREAM: &[u8] = b"java/io/DataInputStream";
pub(in crate::execution) const DATA_OUTPUT_STREAM: &[u8] = b"java/io/DataOutputStream";
const CONNECTOR_NAME: &[u8] = b"javax/microedition/io/Connector";
const INPUT_STREAM_NAME: &[u8] = b"kilox/internal/HttpInputStream";
pub(in crate::execution) const NOT_FOUND_NAME: &[u8] =
    b"javax/microedition/io/ConnectionNotFoundException";
const SECURITY_NAME: &[u8] = b"java/lang/SecurityException";

pub(in crate::execution) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_URL_BYTES: usize = 4096;
const MAX_RESPONSE_MESSAGE_BYTES: usize = 8192;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

const STATE_SETUP: i32 = 0;
const STATE_CONNECTING: i32 = 1;
const STATE_CONNECTED: i32 = 2;
const STATE_FAILED: i32 = 3;
const STATE_CLOSED: i32 = 4;

pub(in crate::execution) use binding::{
    enqueue_builtin, is_class, native_call, open_call, unsupported_member, Call,
};
pub(in crate::execution) use schema::{
    ensure_fields, referenced, register_classes, static_string, uses,
};
pub(in crate::execution) use step::step;
pub(in crate::execution) use stream::{allocate_http_constant, allocation_need};
#[cfg(test)]
use url::{parse_http_url, UrlError};
