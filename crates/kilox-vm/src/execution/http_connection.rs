// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, explicitly hosted MIDP 2.0 HTTP GET over a limited CLDC GCF surface.

use super::*;
use kilox_host::{HttpRequest, HttpTransportError};
use std::{
    net::Ipv6Addr,
    time::{Duration, Instant},
};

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
const CONNECTOR_NAME: &[u8] = b"javax/microedition/io/Connector";
const INPUT_STREAM_NAME: &[u8] = b"kilox/internal/HttpInputStream";
pub(super) const NOT_FOUND_NAME: &[u8] = b"javax/microedition/io/ConnectionNotFoundException";
const SECURITY_NAME: &[u8] = b"java/lang/SecurityException";

pub(super) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_URL_BYTES: usize = 4096;
const MAX_RESPONSE_MESSAGE_BYTES: usize = 8192;
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    OpenDefault,
    OpenMode,
    OpenModeTimeout,
    ConnectorOpenInputStream,
    ConnectorOpenDataInputStream,
    ConnectorOpenOutputStream,
    ConnectorOpenDataOutputStream,
    Close,
    OpenInputStream,
    OpenDataInputStream,
    GetLength,
    GetUrl,
    GetProtocol,
    GetHost,
    GetFile,
    GetRef,
    GetQuery,
    GetPort,
    GetRequestMethod,
    SetRequestMethod,
    GetRequestProperty,
    SetRequestProperty,
    GetResponseCode,
    GetResponseMessage,
    GetType,
    GetEncoding,
    GetHeaderFieldName,
    GetHeaderFieldIndex,
    GetHeaderFieldInt,
    GetHeaderFieldDate,
    GetHeaderFieldKey,
    GetExpiration,
    GetDate,
    GetLastModified,
    OpenOutputStream,
    OpenDataOutputStream,
    StreamRead,
    StreamReadRange,
    StreamAvailable,
    StreamSkip,
    StreamMark,
    StreamMarkSupported,
    StreamReset,
    StreamClose,
}

impl Call {
    pub(super) fn resolve_static(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner != CONNECTOR_NAME {
            return None;
        }
        match (name, descriptor) {
            (b"open", b"(Ljava/lang/String;)Ljavax/microedition/io/Connection;") => {
                Some(Self::OpenDefault)
            }
            (b"open", b"(Ljava/lang/String;I)Ljavax/microedition/io/Connection;") => {
                Some(Self::OpenMode)
            }
            (b"open", b"(Ljava/lang/String;IZ)Ljavax/microedition/io/Connection;") => {
                Some(Self::OpenModeTimeout)
            }
            (b"openInputStream", b"(Ljava/lang/String;)Ljava/io/InputStream;") => {
                Some(Self::ConnectorOpenInputStream)
            }
            (b"openDataInputStream", b"(Ljava/lang/String;)Ljava/io/DataInputStream;") => {
                Some(Self::ConnectorOpenDataInputStream)
            }
            (b"openOutputStream", b"(Ljava/lang/String;)Ljava/io/OutputStream;") => {
                Some(Self::ConnectorOpenOutputStream)
            }
            (b"openDataOutputStream", b"(Ljava/lang/String;)Ljava/io/DataOutputStream;") => {
                Some(Self::ConnectorOpenDataOutputStream)
            }
            _ => None,
        }
    }

    pub(super) fn native_call(method: &MethodProgram) -> Option<Self> {
        Self::from_signature(method.owner, &method.name, &method.descriptor)
    }

    fn from_signature(owner: ClassId, name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner == IMPLEMENTATION {
            return Some(match (name, descriptor) {
                (b"close", b"()V") => Self::Close,
                (b"openInputStream", b"()Ljava/io/InputStream;") => Self::OpenInputStream,
                (b"openDataInputStream", b"()Ljava/io/DataInputStream;") => {
                    Self::OpenDataInputStream
                }
                (b"getLength", b"()J") => Self::GetLength,
                (b"getURL", b"()Ljava/lang/String;") => Self::GetUrl,
                (b"getProtocol", b"()Ljava/lang/String;") => Self::GetProtocol,
                (b"getHost", b"()Ljava/lang/String;") => Self::GetHost,
                (b"getFile", b"()Ljava/lang/String;") => Self::GetFile,
                (b"getRef", b"()Ljava/lang/String;") => Self::GetRef,
                (b"getQuery", b"()Ljava/lang/String;") => Self::GetQuery,
                (b"getPort", b"()I") => Self::GetPort,
                (b"getRequestMethod", b"()Ljava/lang/String;") => Self::GetRequestMethod,
                (b"setRequestMethod", b"(Ljava/lang/String;)V") => Self::SetRequestMethod,
                (b"getRequestProperty", b"(Ljava/lang/String;)Ljava/lang/String;") => {
                    Self::GetRequestProperty
                }
                (b"setRequestProperty", b"(Ljava/lang/String;Ljava/lang/String;)V") => {
                    Self::SetRequestProperty
                }
                (b"getResponseCode", b"()I") => Self::GetResponseCode,
                (b"getResponseMessage", b"()Ljava/lang/String;") => Self::GetResponseMessage,
                (b"getType", b"()Ljava/lang/String;") => Self::GetType,
                (b"getEncoding", b"()Ljava/lang/String;") => Self::GetEncoding,
                (b"getHeaderField", b"(Ljava/lang/String;)Ljava/lang/String;") => {
                    Self::GetHeaderFieldName
                }
                (b"getHeaderField", b"(I)Ljava/lang/String;") => Self::GetHeaderFieldIndex,
                (b"getHeaderFieldInt", b"(Ljava/lang/String;I)I") => Self::GetHeaderFieldInt,
                (b"getHeaderFieldDate", b"(Ljava/lang/String;J)J") => Self::GetHeaderFieldDate,
                (b"getHeaderFieldKey", b"(I)Ljava/lang/String;") => Self::GetHeaderFieldKey,
                (b"getExpiration", b"()J") => Self::GetExpiration,
                (b"getDate", b"()J") => Self::GetDate,
                (b"getLastModified", b"()J") => Self::GetLastModified,
                (b"openOutputStream", b"()Ljava/io/OutputStream;") => Self::OpenOutputStream,
                (b"openDataOutputStream", b"()Ljava/io/DataOutputStream;") => {
                    Self::OpenDataOutputStream
                }
                _ => return None,
            });
        }
        if owner == INPUT_STREAM {
            return Some(match (name, descriptor) {
                (b"read", b"()I") => Self::StreamRead,
                (b"read", b"([BII)I") => Self::StreamReadRange,
                (b"available", b"()I") => Self::StreamAvailable,
                (b"skip", b"(J)J") => Self::StreamSkip,
                (b"mark", b"(I)V") => Self::StreamMark,
                (b"markSupported", b"()Z") => Self::StreamMarkSupported,
                (b"reset", b"()V") => Self::StreamReset,
                (b"close", b"()V") => Self::StreamClose,
                _ => return None,
            });
        }
        None
    }

    pub(super) fn is_static(self) -> bool {
        matches!(
            self,
            Self::OpenDefault
                | Self::OpenMode
                | Self::OpenModeTimeout
                | Self::ConnectorOpenInputStream
                | Self::ConnectorOpenDataInputStream
                | Self::ConnectorOpenOutputStream
                | Self::ConnectorOpenDataOutputStream
        )
    }

    pub(super) fn receiver_class(self) -> Option<ClassId> {
        if self.is_static() {
            None
        } else if matches!(
            self,
            Self::StreamRead
                | Self::StreamReadRange
                | Self::StreamAvailable
                | Self::StreamSkip
                | Self::StreamMark
                | Self::StreamMarkSupported
                | Self::StreamReset
                | Self::StreamClose
        ) {
            Some(INPUT_STREAM)
        } else {
            Some(IMPLEMENTATION)
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Long, Reference as Ref};
        match self {
            Self::OpenDefault
            | Self::ConnectorOpenInputStream
            | Self::ConnectorOpenDataInputStream
            | Self::ConnectorOpenOutputStream
            | Self::ConnectorOpenDataOutputStream => &[Ref(ClassId::String)],
            Self::OpenMode => &[Ref(ClassId::String), Int],
            Self::OpenModeTimeout => &[Ref(ClassId::String), Int, Int],
            Self::SetRequestMethod | Self::GetRequestProperty | Self::GetHeaderFieldName => {
                &[Ref(ClassId::String)]
            }
            Self::SetRequestProperty => &[Ref(ClassId::String), Ref(ClassId::String)],
            Self::GetHeaderFieldIndex | Self::GetHeaderFieldKey => &[Int],
            Self::GetHeaderFieldInt => &[Ref(ClassId::String), Int],
            Self::GetHeaderFieldDate => &[Ref(ClassId::String), Long],
            Self::StreamReadRange => &[Ref(ClassId::ByteArray), Int, Int],
            Self::StreamSkip => &[Long],
            Self::StreamMark => &[Int],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        use ValueType::{Int, Long, Reference as Ref};
        Some(match self {
            Self::OpenDefault | Self::OpenMode | Self::OpenModeTimeout => Ref(CONNECTION),
            Self::OpenInputStream | Self::ConnectorOpenInputStream => Ref(ClassId::InputStream),
            Self::OpenDataInputStream | Self::ConnectorOpenDataInputStream => {
                Ref(ClassId::DataInputStream)
            }
            Self::OpenOutputStream | Self::ConnectorOpenOutputStream => Ref(ClassId::OutputStream),
            Self::OpenDataOutputStream | Self::ConnectorOpenDataOutputStream => {
                Ref(ClassId::DataOutputStream)
            }
            Self::GetLength
            | Self::GetHeaderFieldDate
            | Self::GetExpiration
            | Self::GetDate
            | Self::GetLastModified => Long,
            Self::GetUrl
            | Self::GetProtocol
            | Self::GetHost
            | Self::GetFile
            | Self::GetRef
            | Self::GetQuery
            | Self::GetRequestMethod
            | Self::GetRequestProperty
            | Self::GetResponseMessage
            | Self::GetType
            | Self::GetEncoding
            | Self::GetHeaderFieldName
            | Self::GetHeaderFieldIndex
            | Self::GetHeaderFieldKey => Ref(ClassId::String),
            Self::GetPort
            | Self::GetResponseCode
            | Self::GetHeaderFieldInt
            | Self::StreamRead
            | Self::StreamReadRange
            | Self::StreamAvailable
            | Self::StreamMarkSupported => Int,
            Self::StreamSkip => Long,
            Self::Close
            | Self::SetRequestMethod
            | Self::SetRequestProperty
            | Self::StreamMark
            | Self::StreamReset
            | Self::StreamClose => return None,
        })
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        let io = class == ClassId::IoException;
        let connect = matches!(
            self,
            Self::GetLength
                | Self::OpenInputStream
                | Self::OpenDataInputStream
                | Self::GetResponseCode
                | Self::GetResponseMessage
                | Self::GetHeaderFieldName
                | Self::GetHeaderFieldIndex
                | Self::GetHeaderFieldInt
                | Self::GetHeaderFieldDate
                | Self::GetHeaderFieldKey
                | Self::GetExpiration
                | Self::GetDate
                | Self::GetLastModified
        );
        if io
            && (connect
                || matches!(
                    self,
                    Self::SetRequestMethod
                        | Self::SetRequestProperty
                        | Self::OpenOutputStream
                        | Self::OpenDataOutputStream
                        | Self::StreamRead
                        | Self::StreamReadRange
                        | Self::StreamAvailable
                        | Self::StreamSkip
                        | Self::StreamReset
                ))
        {
            return true;
        }
        if connect && class == SECURITY {
            return true;
        }
        match self {
            Self::OpenDefault | Self::OpenMode | Self::OpenModeTimeout => {
                class == ClassId::NullPointerException
                    || class == ClassId::IllegalArgumentException
                    || class == NOT_FOUND
            }
            Self::ConnectorOpenInputStream
            | Self::ConnectorOpenDataInputStream
            | Self::ConnectorOpenOutputStream
            | Self::ConnectorOpenDataOutputStream => {
                class == ClassId::NullPointerException
                    || class == ClassId::IllegalArgumentException
                    || class == NOT_FOUND
                    || class == ClassId::IoException
                    || class == SECURITY
            }
            Self::GetHost
            | Self::GetFile
            | Self::GetRef
            | Self::GetQuery
            | Self::GetProtocol
            | Self::GetPort => class == ClassId::NullPointerException,
            Self::SetRequestMethod | Self::SetRequestProperty => {
                class == ClassId::NullPointerException
            }
            Self::StreamReadRange => {
                class == ClassId::NullPointerException
                    || class == ClassId::IndexOutOfBoundsException
            }
            _ => false,
        }
    }
}

pub(super) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    const NAMES: [&[u8]; 8] = [
        CONNECTION_NAME,
        INPUT_CONNECTION_NAME,
        OUTPUT_CONNECTION_NAME,
        STREAM_CONNECTION_NAME,
        CONTENT_CONNECTION_NAME,
        HTTP_CONNECTION_NAME,
        CONNECTOR_NAME,
        NOT_FOUND_NAME,
    ];
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::Class { name_index } => class
                .utf8_bytes(*name_index)
                .is_some_and(|name| NAMES.contains(&name)),
            Constant::Utf8(bytes) => NAMES.contains(bytes),
            _ => false,
        })
    })
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(IMPLEMENTATION).is_some()
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    let interfaces = [
        (
            CONNECTION,
            CONNECTION_NAME,
            Vec::new(),
            vec![method(b"close", b"()V", 0x0401)],
        ),
        (
            INPUT_CONNECTION,
            INPUT_CONNECTION_NAME,
            vec![CONNECTION],
            vec![
                method(b"openInputStream", b"()Ljava/io/InputStream;", 0x0401),
                method(
                    b"openDataInputStream",
                    b"()Ljava/io/DataInputStream;",
                    0x0401,
                ),
            ],
        ),
        (
            OUTPUT_CONNECTION,
            OUTPUT_CONNECTION_NAME,
            vec![CONNECTION],
            vec![
                method(b"openOutputStream", b"()Ljava/io/OutputStream;", 0x0401),
                method(
                    b"openDataOutputStream",
                    b"()Ljava/io/DataOutputStream;",
                    0x0401,
                ),
            ],
        ),
        (
            STREAM_CONNECTION,
            STREAM_CONNECTION_NAME,
            vec![INPUT_CONNECTION, OUTPUT_CONNECTION],
            Vec::new(),
        ),
        (
            CONTENT_CONNECTION,
            CONTENT_CONNECTION_NAME,
            vec![STREAM_CONNECTION],
            vec![
                method(b"getType", b"()Ljava/lang/String;", 0x0401),
                method(b"getEncoding", b"()Ljava/lang/String;", 0x0401),
                method(b"getLength", b"()J", 0x0401),
            ],
        ),
        (
            HTTP_CONNECTION,
            HTTP_CONNECTION_NAME,
            vec![CONTENT_CONNECTION],
            http_interface_methods(),
        ),
    ];
    for (id, name, interfaces, methods) in interfaces {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: 0x0601,
            superclass: None,
            interfaces,
            is_interface: true,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }

    for (id, name, superclass, interfaces, methods, is_interface, is_abstract) in [
        (
            IMPLEMENTATION,
            IMPLEMENTATION_NAME,
            Some(ClassId::Object),
            vec![HTTP_CONNECTION],
            http_implementation_methods(),
            false,
            false,
        ),
        (
            INPUT_STREAM,
            INPUT_STREAM_NAME,
            Some(ClassId::InputStream),
            Vec::new(),
            input_methods(),
            false,
            false,
        ),
        (
            CONNECTOR,
            CONNECTOR_NAME,
            Some(ClassId::Object),
            Vec::new(),
            vec![
                method(
                    b"open",
                    b"(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"open",
                    b"(Ljava/lang/String;I)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"open",
                    b"(Ljava/lang/String;IZ)Ljavax/microedition/io/Connection;",
                    0x0009,
                ),
                method(
                    b"openInputStream",
                    b"(Ljava/lang/String;)Ljava/io/InputStream;",
                    0x0009,
                ),
                method(
                    b"openDataInputStream",
                    b"(Ljava/lang/String;)Ljava/io/DataInputStream;",
                    0x0009,
                ),
                method(
                    b"openOutputStream",
                    b"(Ljava/lang/String;)Ljava/io/OutputStream;",
                    0x0009,
                ),
                method(
                    b"openDataOutputStream",
                    b"(Ljava/lang/String;)Ljava/io/DataOutputStream;",
                    0x0009,
                ),
            ],
            false,
            false,
        ),
        (
            SECURITY,
            SECURITY_NAME,
            Some(ClassId::RuntimeException),
            Vec::new(),
            Vec::new(),
            false,
            false,
        ),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: if is_interface { 0x0601 } else { 0x0001 },
            superclass,
            interfaces,
            is_interface,
            is_abstract,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
    environment.enable_connection_not_found_exception();
}

fn method(name: &[u8], descriptor: &[u8], access_flags: u16) -> MethodDeclaration {
    MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags,
        program_method: None,
    }
}

fn http_interface_methods() -> Vec<MethodDeclaration> {
    [
        (b"getURL".as_slice(), b"()Ljava/lang/String;".as_slice()),
        (b"getProtocol", b"()Ljava/lang/String;"),
        (b"getHost", b"()Ljava/lang/String;"),
        (b"getFile", b"()Ljava/lang/String;"),
        (b"getRef", b"()Ljava/lang/String;"),
        (b"getQuery", b"()Ljava/lang/String;"),
        (b"getPort", b"()I"),
        (b"getRequestMethod", b"()Ljava/lang/String;"),
        (b"setRequestMethod", b"(Ljava/lang/String;)V"),
        (
            b"getRequestProperty",
            b"(Ljava/lang/String;)Ljava/lang/String;",
        ),
        (
            b"setRequestProperty",
            b"(Ljava/lang/String;Ljava/lang/String;)V",
        ),
        (b"getResponseCode", b"()I"),
        (b"getResponseMessage", b"()Ljava/lang/String;"),
        (b"getHeaderField", b"(Ljava/lang/String;)Ljava/lang/String;"),
        (b"getHeaderField", b"(I)Ljava/lang/String;"),
        (b"getHeaderFieldInt", b"(Ljava/lang/String;I)I"),
        (b"getHeaderFieldDate", b"(Ljava/lang/String;J)J"),
        (b"getHeaderFieldKey", b"(I)Ljava/lang/String;"),
        (b"getExpiration", b"()J"),
        (b"getDate", b"()J"),
        (b"getLastModified", b"()J"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0401))
    .collect()
}

fn http_implementation_methods() -> Vec<MethodDeclaration> {
    [
        (b"close".as_slice(), b"()V".as_slice()),
        (b"openInputStream", b"()Ljava/io/InputStream;"),
        (b"openDataInputStream", b"()Ljava/io/DataInputStream;"),
        (b"getLength", b"()J"),
        (b"getURL", b"()Ljava/lang/String;"),
        (b"getProtocol", b"()Ljava/lang/String;"),
        (b"getHost", b"()Ljava/lang/String;"),
        (b"getFile", b"()Ljava/lang/String;"),
        (b"getRef", b"()Ljava/lang/String;"),
        (b"getQuery", b"()Ljava/lang/String;"),
        (b"getPort", b"()I"),
        (b"getRequestMethod", b"()Ljava/lang/String;"),
        (b"setRequestMethod", b"(Ljava/lang/String;)V"),
        (
            b"getRequestProperty",
            b"(Ljava/lang/String;)Ljava/lang/String;",
        ),
        (
            b"setRequestProperty",
            b"(Ljava/lang/String;Ljava/lang/String;)V",
        ),
        (b"getResponseCode", b"()I"),
        (b"getResponseMessage", b"()Ljava/lang/String;"),
        (b"getType", b"()Ljava/lang/String;"),
        (b"getEncoding", b"()Ljava/lang/String;"),
        (b"getHeaderField", b"(Ljava/lang/String;)Ljava/lang/String;"),
        (b"getHeaderField", b"(I)Ljava/lang/String;"),
        (b"getHeaderFieldInt", b"(Ljava/lang/String;I)I"),
        (b"getHeaderFieldDate", b"(Ljava/lang/String;J)J"),
        (b"getHeaderFieldKey", b"(I)Ljava/lang/String;"),
        (b"getExpiration", b"()J"),
        (b"getDate", b"()J"),
        (b"getLastModified", b"()J"),
        (b"openOutputStream", b"()Ljava/io/OutputStream;"),
        (b"openDataOutputStream", b"()Ljava/io/DataOutputStream;"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0001))
    .collect()
}

fn input_methods() -> Vec<MethodDeclaration> {
    [
        (b"read".as_slice(), b"()I".as_slice()),
        (b"read", b"([BII)I"),
        (b"skip", b"(J)J"),
        (b"available", b"()I"),
        (b"mark", b"(I)V"),
        (b"markSupported", b"()Z"),
        (b"reset", b"()V"),
        (b"close", b"()V"),
    ]
    .into_iter()
    .map(|(name, descriptor)| method(name, descriptor, 0x0001))
    .collect()
}

pub(super) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    ensure_class_fields(environment, fields, IMPLEMENTATION, CONNECTION_FIELDS, pc)?;
    ensure_class_fields(environment, fields, INPUT_STREAM, INPUT_FIELDS, pc)?;
    byte_input::ensure_fields(environment, fields, pc)?;
    data_input::ensure_field(environment, fields, pc)?;
    let mut static_slot = 0;
    ensure_static_fields(
        environment,
        fields,
        CONNECTOR,
        CONNECTOR_FIELDS,
        &mut static_slot,
        pc,
    )?;
    ensure_static_fields(
        environment,
        fields,
        HTTP_CONNECTION,
        HTTP_CONNECTION_FIELDS,
        &mut static_slot,
        pc,
    )?;
    Ok(static_slot)
}

fn ensure_static_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    owner: ClassId,
    declarations: &[StaticFieldDeclaration],
    next_slot: &mut usize,
    pc: usize,
) -> Result<(), PrepareError> {
    let existing = environment
        .class(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .declared_fields
        .iter()
        .filter(|id| fields[**id].is_static)
        .count();
    if existing == declarations.len() {
        *next_slot += existing;
        return Ok(());
    }
    if existing != 0
        || fields.len().saturating_add(declarations.len()) > environment.bundle_limits().fields
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let info = environment.class_mut(owner).expect("registered HTTP class");
    info.declared_fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    for &(name, descriptor, value_type, constant_value) in declarations {
        let id = fields.len();
        fields.push(FieldProgram {
            owner,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: constant_value.map(FieldConstantValue::Primitive),
            access_flags: 0x0019,
            is_static: true,
            slot: *next_slot,
        });
        info.declared_fields.push(id);
        *next_slot += 1;
    }
    Ok(())
}

pub(super) fn static_string(field: &FieldProgram) -> Option<&'static [u8]> {
    if field.owner != HTTP_CONNECTION || field.descriptor != b"Ljava/lang/String;" {
        return None;
    }
    match field.name.as_slice() {
        b"GET" => Some(b"GET"),
        b"HEAD" => Some(b"HEAD"),
        b"POST" => Some(b"POST"),
        _ => None,
    }
}

fn ensure_class_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    class: ClassId,
    declarations: &[(&[u8], &[u8], ValueType)],
    pc: usize,
) -> Result<(), PrepareError> {
    if environment
        .class(class)
        .is_some_and(|info| info.instance_layout.len() == declarations.len())
    {
        return Ok(());
    }
    if fields.len().saturating_add(declarations.len()) > environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(declarations.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, &(name, descriptor, value_type)) in declarations.iter().enumerate() {
        fields.push(FieldProgram {
            owner: class,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
    }
    let info = environment.class_mut(class).expect("registered HTTP class");
    info.instance_layout = (start..fields.len()).collect();
    info.declared_fields.clone_from(&info.instance_layout);
    info.instance_field_count = declarations.len();
    rebuild_instance_layouts(environment, fields)
}

pub(super) fn is_class(class: ClassId) -> bool {
    class == IMPLEMENTATION || class == INPUT_STREAM
}

pub(super) fn native_call(method: &MethodProgram) -> Option<Call> {
    Call::native_call(method)
}

pub(super) fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    let call = Call::from_signature(owner, &declaration.name, &declaration.descriptor)
        .filter(|call| !call.is_static())
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue.environment.class_mut(owner).unwrap().methods[index].program_method = Some(id);
    let mut instructions = Vec::new();
    let instruction_count = parameters.len().saturating_add(3);
    instructions
        .try_reserve(instruction_count)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    instructions.push(Instruction {
        pc: 0,
        op: Op::LoadReference(0),
    });
    let mut local = 1;
    let mut stack_words = 1;
    for parameter in &parameters {
        let op = match parameter {
            ValueType::Int => Op::LoadInt(local),
            ValueType::Long => Op::LoadLong(local),
            ValueType::Float => Op::LoadFloat(local),
            ValueType::Double => Op::LoadDouble(local),
            ValueType::Reference(_) => Op::LoadReference(local),
        };
        instructions.push(Instruction {
            pc: instructions.len(),
            op,
        });
        local += parameter.local_slots();
        stack_words += parameter.local_slots();
    }
    stack_words = stack_words.max(call.result().map_or(0, ValueType::local_slots));
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::HttpCall(call),
    });
    let op = match return_type {
        ReturnType::Void => Op::ReturnVoid,
        ReturnType::Int => Op::ReturnInt,
        ReturnType::Long => Op::ReturnLong,
        ReturnType::Float => Op::ReturnFloat,
        ReturnType::Double => Op::ReturnDouble,
        ReturnType::Reference(_) => Op::ReturnReference,
    };
    instructions.push(Instruction {
        pc: instructions.len(),
        op,
    });
    queue.methods[id] = Some(MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: stack_words,
        max_locals: parameter_local_slots(&parameters, true),
        parameters,
        return_type,
        owner,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor: false,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    });
    Ok(id)
}

pub(super) fn open_call(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Call> {
    Call::resolve_static(owner, name, descriptor)
}

pub(super) fn unsupported_member(
    _owner: &[u8],
    _name: &[u8],
    _descriptor: &[u8],
) -> Option<&'static str> {
    None
}

pub(super) fn step(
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
        .unwrap_or(IMPLEMENTATION);
    if class == INPUT_STREAM {
        return step_input_stream(machine, call, current, start, receiver, pc, owns_monitor);
    }
    if class != IMPLEMENTATION {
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

fn fail_machine(machine: &mut IntMachine, reason: ExecutionError) -> Step {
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
    let url = match String::from_utf16(&url_units) {
        Ok(url) => url,
        Err(_) => {
            return machine.throw_implicit_exception(
                ClassId::IllegalArgumentException,
                pc,
                owns_monitor,
            )
        }
    };
    if url.len() > MAX_URL_BYTES {
        return machine.throw_implicit_exception(
            ClassId::IllegalArgumentException,
            pc,
            owns_monitor,
        );
    }
    let parsed = match parse_http_url(&url) {
        Ok(parsed) => parsed,
        Err(UrlError::UnsupportedScheme) => {
            return machine.throw_implicit_exception(NOT_FOUND, pc, owns_monitor)
        }
        Err(UrlError::Invalid) => {
            return machine.throw_implicit_exception(
                ClassId::IllegalArgumentException,
                pc,
                owns_monitor,
            )
        }
    };
    if matches!(
        call,
        Call::ConnectorOpenOutputStream | Call::ConnectorOpenDataOutputStream
    ) {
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
    let id = match machine.allocate_object(IMPLEMENTATION) {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UrlError {
    UnsupportedScheme,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    request_url: String,
    host: String,
    port: i32,
    file: Option<String>,
    query: Option<String>,
    reference: Option<String>,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, UrlError> {
    if !valid_uri_characters(url) {
        return Err(UrlError::Invalid);
    }
    let (without_fragment, reference) = match url.split_once('#') {
        Some((request, fragment)) if !fragment.contains('#') => {
            (request, Some(fragment.to_owned()))
        }
        Some(_) => return Err(UrlError::Invalid),
        None => (url, None),
    };
    let colon = without_fragment.find(':').ok_or(UrlError::Invalid)?;
    let scheme = &without_fragment[..colon];
    if !scheme.eq_ignore_ascii_case("http") {
        return Err(UrlError::UnsupportedScheme);
    }
    let tail = &without_fragment[colon + 1..];
    let tail = tail.strip_prefix("//").ok_or(UrlError::Invalid)?;
    let request_url = without_fragment.to_owned();
    let rest = tail;
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty()
        || authority.contains('@')
        || authority.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
    {
        return Err(UrlError::Invalid);
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']').ok_or(UrlError::Invalid)?;
        let host = bracketed[..end].to_owned();
        host.parse::<Ipv6Addr>().map_err(|_| UrlError::Invalid)?;
        let suffix = &bracketed[end + 1..];
        let port = if suffix.is_empty() {
            80
        } else {
            parse_port(suffix.strip_prefix(':').ok_or(UrlError::Invalid)?)?
        };
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err(UrlError::Invalid);
        }
        (host.to_owned(), parse_port(port)?)
    } else {
        (authority.to_owned(), 80)
    };
    if host.is_empty() {
        return Err(UrlError::Invalid);
    }
    if !authority.starts_with('[') && !valid_dns_host(&host) {
        return Err(UrlError::Invalid);
    }
    let path_query = &rest[authority_end..];
    let path = if path_query.starts_with('/') {
        path_query.split('?').next().unwrap_or(path_query)
    } else {
        ""
    };
    let query = path_query
        .find('?')
        .map(|at| path_query[at + 1..].to_owned());
    Ok(ParsedUrl {
        request_url,
        host,
        port,
        file: (!path.is_empty()).then(|| path.to_owned()),
        query,
        reference,
    })
}

fn valid_uri_characters(url: &str) -> bool {
    let bytes = url.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
            continue;
        }
        if !byte.is_ascii_alphanumeric() && !b"-_.!~*'();/?:@&=+$,#[]".contains(&byte) {
            return false;
        }
        index += 1;
    }
    true
}

fn valid_dns_host(host: &str) -> bool {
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

fn parse_port(port: &str) -> Result<i32, UrlError> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(UrlError::Invalid);
    }
    let port = port.parse::<u32>().map_err(|_| UrlError::Invalid)?;
    if !(1..=65_535).contains(&port) {
        return Err(UrlError::Invalid);
    }
    Ok(port as i32)
}

#[cfg(test)]
mod tests {
    use super::{
        parse_http_url, unsupported_member, UrlError, CONTENT_CONNECTION_NAME, HTTP_CONNECTION_NAME,
    };

    #[test]
    fn http_metadata_methods_are_admitted_during_preparation() {
        let archive = crate::archive::PackageArchive::open(include_bytes!(
            "../../../../tests/fixtures/midp-http-get-45_3.jar"
        ))
        .unwrap();
        let mut class = archive
            .read("HttpGetProof.class")
            .unwrap()
            .unwrap()
            .into_owned();
        let occurrences = class
            .windows(b"getFile".len())
            .enumerate()
            .filter_map(|(index, bytes)| (bytes == b"getFile").then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(occurrences.len(), 1);
        let name = occurrences[0];
        class[name..name + b"getFile".len()].copy_from_slice(b"getType");

        let roots = [
            (
                b"HttpGetProof".as_slice(),
                b"readBody".as_slice(),
                b"()I".as_slice(),
            ),
            (b"HttpGetProof", b"observer", b"()I"),
        ];
        assert!(super::IntProgram::prepare_class_bundle_inner(
            [(class.as_slice(), None)].into_iter(),
            &roots,
            &[],
            super::BundleMode::Session,
        )
        .is_ok());
    }

    #[test]
    fn http_metadata_and_property_members_are_accepted() {
        for (owner, name, descriptor) in [
            (
                CONTENT_CONNECTION_NAME,
                b"getType".as_slice(),
                b"()Ljava/lang/String;".as_slice(),
            ),
            (
                HTTP_CONNECTION_NAME,
                b"getHeaderField".as_slice(),
                b"(Ljava/lang/String;)Ljava/lang/String;".as_slice(),
            ),
            (
                HTTP_CONNECTION_NAME,
                b"getRequestProperty".as_slice(),
                b"(Ljava/lang/String;)Ljava/lang/String;".as_slice(),
            ),
            (
                HTTP_CONNECTION_NAME,
                b"getResponseCode".as_slice(),
                b"()I".as_slice(),
            ),
        ] {
            assert_eq!(unsupported_member(owner, name, descriptor), None);
        }
    }

    #[test]
    fn parses_http_url_components_and_removes_fragment_from_request() {
        let parsed = parse_http_url("HTTP://example.test:8080/data?q=1#view").unwrap();
        assert_eq!(parsed.request_url, "HTTP://example.test:8080/data?q=1");
        assert_eq!(parsed.host, "example.test");
        assert_eq!(parsed.port, 8080);
        assert_eq!(parsed.file.as_deref(), Some("/data"));
        assert_eq!(parsed.query.as_deref(), Some("q=1"));
        assert_eq!(parsed.reference.as_deref(), Some("view"));

        let ipv6 = parse_http_url("http://[2001:db8::1]/").unwrap();
        assert_eq!(ipv6.host, "2001:db8::1");
        assert_eq!(ipv6.port, 80);
    }

    #[test]
    fn rejects_ambiguous_or_unsafe_http_url_forms() {
        for url in [
            "http://user@example.test/",
            "http://bad_host.example/",
            "http://[not-ipv6]/",
            "http://example.test/a b",
            "http://example.test/%xz",
            "http://example.test/a\r\nHost:other.test",
        ] {
            assert_eq!(parse_http_url(url), Err(UrlError::Invalid), "{url:?}");
        }
        assert_eq!(
            parse_http_url("file:/private/resource"),
            Err(UrlError::UnsupportedScheme)
        );
        assert_eq!(
            parse_http_url("https://example.test/"),
            Err(UrlError::UnsupportedScheme)
        );
    }
}

fn connection_state(machine: &IntMachine, id: ObjectId) -> Result<i32, ExecutionError> {
    match heap_object(&machine.objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(2))
    {
        Some(Value::Int(state)) => Ok(*state),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn set_connection_state(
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

fn ensure_connected(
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
    let now = Instant::now();
    let request = HttpRequest {
        method: "GET",
        url: parsed.request_url,
        max_response_bytes: MAX_RESPONSE_BYTES,
        deadline: now + REQUEST_DEADLINE,
    };
    let result = services
        .ok_or(HttpTransportError::Denied)
        .and_then(|services| services.http_request(&request));
    let response = match result {
        Ok(response) if Instant::now() <= request.deadline => response,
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
struct CallSite {
    current: usize,
    start: usize,
    pc: usize,
    owns_monitor: bool,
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
            let stream_id = match machine.allocate_object(INPUT_STREAM) {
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
                let data_id = match machine.allocate_object(ClassId::DataInputStream) {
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

fn byte_array_length(machine: &IntMachine, receiver: ObjectId) -> Option<usize> {
    let fields = heap_object(&machine.objects, receiver)?.instance_fields()?;
    let Value::Object(body) = *fields.get(5)? else {
        return None;
    };
    machine.byte_array(body).map(<[i8]>::len)
}

fn step_input_stream(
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

fn finish_call(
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

pub(super) fn allocate_http_constant(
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

fn allocate_http_string(machine: &mut IntMachine, text: &str) -> Result<Value, StringFault> {
    let mut units = Vec::new();
    units
        .try_reserve(text.len())
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    units.extend(text.encode_utf16());
    let value = JavaString::from_owned_units(units)
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    machine.allocate_string(value, false).map(Value::Object)
}

pub(super) fn valid_object(object: &ObjectRecord, objects: &[ObjectRecord]) -> bool {
    let Some(fields) = object.instance_fields() else {
        return false;
    };
    match object.class {
        IMPLEMENTATION => {
            if fields.len() != CONNECTION_FIELDS.len() {
                return false;
            }
            let (
                Some(Value::Object(url)),
                Some(Value::Int(mode)),
                Some(Value::Int(state)),
                Some(Value::Int(code)),
                Some(message),
                Some(body),
                Some(Value::Int(input_opened)),
            ) = (
                fields.first(),
                fields.get(1),
                fields.get(2),
                fields.get(3),
                fields.get(4),
                fields.get(5),
                fields.get(6),
            )
            else {
                return false;
            };
            let valid_url = heap_object(objects, *url).is_some_and(|object| {
                let ObjectBody::String { value, .. } = &object.body else {
                    return false;
                };
                object.class == ClassId::String
                    && value.as_units().len() <= MAX_URL_BYTES / 2
                    && String::from_utf16(value.as_units())
                        .is_ok_and(|url| url.len() <= MAX_URL_BYTES && parse_http_url(&url).is_ok())
            });
            if !valid_url || !matches!(*mode, 1 | 3) || !matches!(*input_opened, 0 | 1) {
                return false;
            }
            let empty_response = *code == -1
                && *message == Value::Null
                && *body == Value::Null
                && *input_opened == 0;
            let valid_response = match body {
                Value::Object(id) => {
                    let valid_body = heap_object(objects, *id).is_some_and(|object| {
                        object.class == ClassId::ByteArray
                            && object
                                .array_len()
                                .is_some_and(|len| len <= MAX_RESPONSE_BYTES)
                    });
                    let valid_code = matches!(*code, -1 | 100..=599);
                    let valid_message = match message {
                        Value::Null => true,
                        Value::Object(id) => heap_object(objects, *id).is_some_and(|object| {
                            matches!(
                                &object.body,
                                ObjectBody::String { value, .. }
                                    if value.as_units().len() <= MAX_RESPONSE_MESSAGE_BYTES
                            )
                        }),
                        _ => false,
                    };
                    valid_body && valid_code && valid_message
                }
                Value::Null => false,
                _ => false,
            };
            match *state {
                STATE_SETUP | STATE_FAILED => {
                    if !empty_response {
                        return false;
                    }
                }
                STATE_CONNECTED => {
                    if !valid_response {
                        return false;
                    }
                }
                STATE_CLOSED => {
                    if !empty_response && !valid_response {
                        return false;
                    }
                }
                _ => return false,
            }
            true
        }
        INPUT_STREAM => {
            let [Value::Object(body), Value::Int(position), Value::Int(mark), Value::Int(closed)] =
                fields
            else {
                return false;
            };
            let Some(ObjectRecord {
                body: ObjectBody::ByteArray(bytes),
                class: ClassId::ByteArray,
                ..
            }) = heap_object(objects, *body)
            else {
                return false;
            };
            *position >= 0
                && (*position as usize) <= bytes.len()
                && *mark >= 0
                && (*mark as usize) <= bytes.len()
                && bytes.len() <= MAX_RESPONSE_BYTES
                && matches!(*closed, 0 | 1)
        }
        _ => true,
    }
}

pub(super) fn allocation_need(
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
    if object.class == IMPLEMENTATION {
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
    } else if object.class == INPUT_STREAM && matches!(call, Call::StreamReadRange) {
        Some(gc::AllocationNeed::Object)
    } else {
        None
    }
}
