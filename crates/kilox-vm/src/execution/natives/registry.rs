// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::profile_native::ProfileNativeId;
use crate::execution::vm::{
    parameter_local_slots, ClassEnvironment, ClassId, Instruction, MethodDeclaration,
    MethodProgram, Op, ReturnType, ValueType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeId {
    RuntimeFreeMemory,
    RuntimeTotalMemory,
    ByteArrayOutputCapacity,
    ByteArrayOutputClosed,
    ResolveInputStreamEncoding,
    ResolveLegacyEncoding,
    DecodeLegacyStep,
    EncodeLegacyChar,
    FloatParse,
    Profile(ProfileNativeId),
}

impl NativeId {
    pub(in crate::execution) fn resolve(
        environment: &ClassEnvironment,
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        match (owner, name, descriptor) {
            (b"java/io/InputStreamReader", b"encodingCode", b"(Ljava/lang/String;)I") => {
                Some(Self::ResolveInputStreamEncoding)
            }
            (b"java/io/InputStreamReader", b"decodeStep", b"(III)J") => {
                Some(Self::DecodeLegacyStep)
            }
            (b"java/io/ByteArrayOutputStream", b"boundedCapacity", b"(IJ)I") => {
                Some(Self::ByteArrayOutputCapacity)
            }
            (b"java/io/ByteArrayOutputStream", b"closedWrite", b"()V") => {
                Some(Self::ByteArrayOutputClosed)
            }
            (b"java/io/OutputStreamWriter", b"legacyEncoding", b"(Ljava/lang/String;)I") => {
                Some(Self::ResolveLegacyEncoding)
            }
            (b"java/io/OutputStreamWriter", b"encodeLegacyChar", b"(IC)I") => {
                Some(Self::EncodeLegacyChar)
            }
            (b"java/lang/Runtime", b"freeMemory", b"()J") => Some(Self::RuntimeFreeMemory),
            (b"java/lang/Runtime", b"totalMemory", b"()J") => Some(Self::RuntimeTotalMemory),
            (b"java/lang/Float", b"nativeParseFloat", b"(Ljava/lang/String;)F") => {
                Some(Self::FloatParse)
            }
            _ => environment
                .profile_factory
                .native_bindings()
                .and_then(|bindings| (bindings.resolve)(owner, name, descriptor))
                .map(Self::Profile),
        }
    }

    pub(in crate::execution) fn result_in(
        self,
        environment: &ClassEnvironment,
    ) -> Option<ValueType> {
        match self {
            Self::ByteArrayOutputClosed => None,
            Self::RuntimeFreeMemory | Self::RuntimeTotalMemory | Self::DecodeLegacyStep => {
                Some(ValueType::Long)
            }
            Self::FloatParse => Some(ValueType::Float),
            Self::ByteArrayOutputCapacity
            | Self::ResolveInputStreamEncoding
            | Self::ResolveLegacyEncoding
            | Self::EncodeLegacyChar => Some(ValueType::Int),
            Self::Profile(index) => environment
                .profile_factory
                .native_bindings()
                .and_then(|bindings| (bindings.result)(index, environment)),
        }
    }
}

pub fn build_method_program(
    id: NativeId,
    owner: ClassId,
    declaration: &MethodDeclaration,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    is_static: bool,
) -> MethodProgram {
    let return_op = match return_type {
        ReturnType::Void => Op::ReturnVoid,
        ReturnType::Int => Op::ReturnInt,
        ReturnType::Long => Op::ReturnLong,
        ReturnType::Float => Op::ReturnFloat,
        ReturnType::Double => Op::ReturnDouble,
        ReturnType::Reference(_) => Op::ReturnReference,
    };
    let max_stack = match return_type {
        ReturnType::Void => 0,
        ReturnType::Long | ReturnType::Double => 2,
        _ => 1,
    };
    let max_locals = parameter_local_slots(&parameters, !is_static);
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::NativeCall(id),
            },
            Instruction {
                pc: 1,
                op: return_op,
            },
        ],
        code_len: 2,
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner,
        access_flags: declaration.access_flags,
        is_static,
        constructor: false,
        name: declaration.name.clone(),
        descriptor: declaration.descriptor.clone(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}
