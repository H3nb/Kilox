// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    error, parameter_local_slots, parse_reference_descriptor_in, BundleMethodQueue,
    ClassEnvironment, ClassId, Instruction, MethodProgram, MidpCall, Op, PrepareError,
    PrepareErrorKind, ReturnType, ValueType,
};

use super::{CONNECTOR_NAME, DATA_INPUT_STREAM, DATA_OUTPUT_STREAM};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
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
    fn resolve_static(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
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

    fn native_call(method: &MethodProgram, environment: &ClassEnvironment) -> Option<Self> {
        Self::from_signature(method.owner, &method.name, &method.descriptor, environment)
    }

    fn from_signature(
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
        environment: &ClassEnvironment,
    ) -> Option<Self> {
        if owner == environment.midp_id(MidpClass::HttpConnectionImpl) {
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
        if owner == environment.midp_id(MidpClass::HttpInputStream) {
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

    pub(crate) fn is_static(self) -> bool {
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

    pub(crate) fn receiver_class(self, environment: &ClassEnvironment) -> Option<ClassId> {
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
            Some(environment.midp_id(MidpClass::HttpInputStream))
        } else {
            Some(environment.midp_id(MidpClass::HttpConnectionImpl))
        }
    }

    pub(crate) fn parameters(self) -> &'static [ValueType] {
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

    pub(crate) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        use ValueType::{Int, Long, Reference as Ref};
        Some(match self {
            Self::OpenDefault | Self::OpenMode | Self::OpenModeTimeout => {
                Ref(environment.midp_id(MidpClass::Connection))
            }
            Self::OpenInputStream | Self::ConnectorOpenInputStream => Ref(ClassId::InputStream),
            Self::OpenDataInputStream | Self::ConnectorOpenDataInputStream => {
                Ref(environment.id_for_name(DATA_INPUT_STREAM)?)
            }
            Self::OpenOutputStream | Self::ConnectorOpenOutputStream => Ref(ClassId::OutputStream),
            Self::OpenDataOutputStream | Self::ConnectorOpenDataOutputStream => {
                Ref(environment.id_for_name(DATA_OUTPUT_STREAM)?)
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
}

pub(crate) fn is_class(
    class: ClassId,
    classes: &crate::profile::midp_profile::MidpClassIds,
) -> bool {
    class == classes.id(MidpClass::HttpConnectionImpl)
        || class == classes.id(MidpClass::HttpInputStream)
}

pub(crate) fn native_call(method: &MethodProgram, environment: &ClassEnvironment) -> Option<Call> {
    Call::native_call(method, environment)
}

pub(crate) fn enqueue_builtin(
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
    let call = Call::from_signature(
        owner,
        &declaration.name,
        &declaration.descriptor,
        queue.environment,
    )
    .filter(|call| !call.is_static())
    .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    if matches!(call, Call::OpenOutputStream | Call::OpenDataOutputStream) {
        super::enqueue_http_output_stream_methods(queue, pc)?;
    }
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let declaration_slot = queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    declaration_slot.program_method = Some(id);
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
    stack_words = stack_words.max(
        call.result(queue.environment)
            .map_or(0, ValueType::local_slots),
    );
    instructions.push(Instruction {
        pc: instructions.len(),
        op: MidpCall::HttpCall(call).op(queue.environment, pc)?,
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

pub(crate) fn open_call(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Call> {
    Call::resolve_static(owner, name, descriptor)
}

pub(crate) fn unsupported_member(
    _owner: &[u8],
    _name: &[u8],
    _descriptor: &[u8],
) -> Option<&'static str> {
    None
}
