// SPDX-License-Identifier: GPL-3.0-only
use super::super::byte_io;
use super::{BUFFER_CLASS, BUFFER_CONSTRUCTOR, MAX_STRING_BYTES, OBJECT_VALUE_DESCRIPTOR};
use crate::class_library::string::{CaseConversion, JavaString};
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    bootstrap_super_constructor, error, BundleMethodQueue, ClassId, Instruction, MethodProgram, Op,
    PrepareError, PrepareErrorKind, ReturnType, ValueType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum StringCall {
    Length,
    CharAt,
    Equals,
    EqualsIgnoreCase,
    Case(CaseConversion),
    CompareTo,
    RegionMatches,
    HashCode,
    GetChars,
    GetBytes,
    GetBytesCharset,
    IndexOfChar,
    IndexOfCharFrom,
    IndexOfString,
    IndexOfStringFrom,
    LastIndexOfChar,
    LastIndexOfCharFrom,
    Substring,
    SubstringRange,
    Concat,
    Replace,
    Trim,
    Intern,
    ToString,
    ToCharArray,
    StartsWith,
    StartsWithOffset,
    EndsWith,
    BooleanValue,
    CharValue,
    CharsValue,
    CharsRangeValue,
    IntValue,
    LongValue,
}

impl StringCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        if owner != b"java/lang/String" {
            return None;
        }
        Some(match (name, descriptor) {
            (b"length", b"()I") => Self::Length,
            (b"charAt", b"(I)C") => Self::CharAt,
            (b"equals", b"(Ljava/lang/Object;)Z") => Self::Equals,
            (b"equalsIgnoreCase", b"(Ljava/lang/String;)Z") => Self::EqualsIgnoreCase,
            (b"toLowerCase", b"()Ljava/lang/String;") => Self::Case(CaseConversion::Lowercase),
            (b"toUpperCase", b"()Ljava/lang/String;") => Self::Case(CaseConversion::Uppercase),
            (b"compareTo", b"(Ljava/lang/String;)I") => Self::CompareTo,
            (b"regionMatches", b"(ZILjava/lang/String;II)Z") => Self::RegionMatches,
            (b"hashCode", b"()I") => Self::HashCode,
            (b"getChars", b"(II[CI)V") => Self::GetChars,
            (b"getBytes", b"()[B") => Self::GetBytes,
            (b"getBytes", b"(Ljava/lang/String;)[B") => Self::GetBytesCharset,
            (b"indexOf", b"(I)I") => Self::IndexOfChar,
            (b"indexOf", b"(II)I") => Self::IndexOfCharFrom,
            (b"indexOf", b"(Ljava/lang/String;)I") => Self::IndexOfString,
            (b"indexOf", b"(Ljava/lang/String;I)I") => Self::IndexOfStringFrom,
            (b"lastIndexOf", b"(I)I") => Self::LastIndexOfChar,
            (b"lastIndexOf", b"(II)I") => Self::LastIndexOfCharFrom,
            (b"substring", b"(I)Ljava/lang/String;") => Self::Substring,
            (b"substring", b"(II)Ljava/lang/String;") => Self::SubstringRange,
            (b"concat", b"(Ljava/lang/String;)Ljava/lang/String;") => Self::Concat,
            (b"replace", b"(CC)Ljava/lang/String;") => Self::Replace,
            (b"trim", b"()Ljava/lang/String;") => Self::Trim,
            (b"intern", b"()Ljava/lang/String;") => Self::Intern,
            (b"toString", b"()Ljava/lang/String;") => Self::ToString,
            (b"toCharArray", b"()[C") => Self::ToCharArray,
            (b"startsWith", b"(Ljava/lang/String;)Z") => Self::StartsWith,
            (b"startsWith", b"(Ljava/lang/String;I)Z") => Self::StartsWithOffset,
            (b"endsWith", b"(Ljava/lang/String;)Z") => Self::EndsWith,
            _ => return None,
        })
    }

    pub(in crate::execution) fn resolve_static(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        if owner != b"java/lang/String" || name != b"valueOf" {
            return None;
        }
        Some(match descriptor {
            b"(Z)Ljava/lang/String;" => Self::BooleanValue,
            b"(C)Ljava/lang/String;" => Self::CharValue,
            b"([C)Ljava/lang/String;" => Self::CharsValue,
            b"([CII)Ljava/lang/String;" => Self::CharsRangeValue,
            b"(I)Ljava/lang/String;" => Self::IntValue,
            b"(J)Ljava/lang/String;" => Self::LongValue,
            _ => return None,
        })
    }

    pub(in crate::execution) fn is_static(self) -> bool {
        matches!(
            self,
            Self::BooleanValue
                | Self::CharValue
                | Self::CharsValue
                | Self::CharsRangeValue
                | Self::IntValue
                | Self::LongValue
        )
    }

    pub(in crate::execution) fn argument_count(self) -> usize {
        self.parameters().len() + usize::from(!self.is_static())
    }

    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::CharAt
            | Self::Substring
            | Self::IndexOfChar
            | Self::LastIndexOfChar
            | Self::BooleanValue
            | Self::CharValue
            | Self::IntValue => &[Int],
            Self::LongValue => &[ValueType::Long],
            Self::SubstringRange
            | Self::IndexOfCharFrom
            | Self::LastIndexOfCharFrom
            | Self::Replace => &[Int, Int],
            Self::RegionMatches => &[Int, Int, Reference(ClassId::String), Int, Int],
            Self::CharsValue => &[Reference(ClassId::CharArray)],
            Self::CharsRangeValue => &[Reference(ClassId::CharArray), Int, Int],
            Self::Equals => &[Reference(ClassId::Object)],
            Self::EqualsIgnoreCase
            | Self::CompareTo
            | Self::Concat
            | Self::StartsWith
            | Self::EndsWith
            | Self::IndexOfString
            | Self::GetBytesCharset => &[Reference(ClassId::String)],
            Self::StartsWithOffset | Self::IndexOfStringFrom => &[Reference(ClassId::String), Int],
            Self::GetChars => &[Int, Int, Reference(ClassId::CharArray), Int],
            _ => &[],
        }
    }
    pub(in crate::execution) fn result(self) -> Option<ValueType> {
        Some(match self {
            Self::GetChars => return None,
            Self::Substring
            | Self::SubstringRange
            | Self::Concat
            | Self::Replace
            | Self::Trim
            | Self::Intern
            | Self::ToString
            | Self::Case(_)
            | Self::BooleanValue
            | Self::CharValue
            | Self::CharsValue
            | Self::CharsRangeValue
            | Self::IntValue
            | Self::LongValue => ValueType::Reference(ClassId::String),
            Self::ToCharArray => ValueType::Reference(ClassId::CharArray),
            Self::GetBytes | Self::GetBytesCharset => ValueType::Reference(ClassId::ByteArray),
            _ => ValueType::Int,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum StringConstructor {
    Empty,
    Copy,
    Chars,
    CharsRange,
    Bytes,
    BytesRange,
    BytesCharset,
    BytesRangeCharset,
    Buffer,
}

impl StringConstructor {
    pub(in crate::execution) fn resolve(descriptor: &[u8]) -> Option<Self> {
        match descriptor {
            b"()V" => Some(Self::Empty),
            b"(Ljava/lang/String;)V" => Some(Self::Copy),
            b"([C)V" => Some(Self::Chars),
            b"([CII)V" => Some(Self::CharsRange),
            b"([B)V" => Some(Self::Bytes),
            b"([BII)V" => Some(Self::BytesRange),
            b"([BLjava/lang/String;)V" => Some(Self::BytesCharset),
            b"([BIILjava/lang/String;)V" => Some(Self::BytesRangeCharset),
            BUFFER_CONSTRUCTOR => Some(Self::Buffer),
            _ => None,
        }
    }
    pub(in crate::execution) fn parameters(self) -> Vec<ValueType> {
        match self {
            Self::Empty => vec![],
            Self::Copy => vec![ValueType::Reference(ClassId::String)],
            Self::Buffer => vec![ValueType::Reference(ClassId::Object)],
            Self::Chars => vec![ValueType::Reference(ClassId::CharArray)],
            Self::Bytes => vec![ValueType::Reference(ClassId::ByteArray)],
            Self::BytesCharset => vec![
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Reference(ClassId::String),
            ],
            Self::CharsRange => vec![
                ValueType::Reference(ClassId::CharArray),
                ValueType::Int,
                ValueType::Int,
            ],
            Self::BytesRange => vec![
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Int,
                ValueType::Int,
            ],
            Self::BytesRangeCharset => vec![
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Int,
                ValueType::Int,
                ValueType::Reference(ClassId::String),
            ],
        }
    }
    pub(super) fn method(self, descriptor: &[u8]) -> MethodProgram {
        let mut method = bootstrap_super_constructor(ClassId::String, 1);
        method.parameters = self.parameters();
        method.max_locals = 1 + method.parameters.len();
        method.descriptor = descriptor.to_vec();
        method.instructions.insert(
            2,
            Instruction {
                pc: 4,
                op: Op::StringInit(self),
            },
        );
        method.instructions[3].pc = 5;
        method.code_len = 6;
        method
    }
}

pub(in crate::execution) fn literal(
    class: &ClassFile<'_>,
    cp: u16,
    values: &mut Vec<JavaString>,
    pc: usize,
) -> Result<Op, PrepareError> {
    let Some(Constant::String { string_index }) = class.constant_pool.get(usize::from(cp)) else {
        return Err(error(pc, PrepareErrorKind::InvalidConstantReference));
    };
    let bytes = class
        .utf8_bytes(*string_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidConstantReference))?;
    let value = JavaString::from_modified_utf8(bytes)
        .map_err(|_| error(pc, PrepareErrorKind::InvalidConstantReference))?;
    register_literal(value, values, pc)
}

pub(super) fn register_literal(
    value: JavaString,
    values: &mut Vec<JavaString>,
    pc: usize,
) -> Result<Op, PrepareError> {
    if let Some(index) = values.iter().position(|v| v == &value) {
        return Ok(Op::StringLiteral(index));
    }
    let total = values.iter().map(|v| v.as_units().len() * 2).sum::<usize>();
    if total + value.as_units().len() * 2 > MAX_STRING_BYTES {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("String literal payload limit"),
        ));
    }
    values
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    values.push(value);
    Ok(Op::StringLiteral(values.len() - 1))
}

pub(in crate::execution) fn resolves_object_value(
    owner: &[u8],
    name: &[u8],
    descriptor: &[u8],
) -> bool {
    (owner, name, descriptor) == (b"java/lang/String", b"valueOf", OBJECT_VALUE_DESCRIPTOR)
}

pub(in crate::execution) fn is_object_value_method(method: &MethodProgram) -> bool {
    method.owner == ClassId::String
        && method.is_static
        && method.name == b"valueOf"
        && method.descriptor == OBJECT_VALUE_DESCRIPTOR
}

pub(in crate::execution) fn enqueue_object_value(
    queue: &mut BundleMethodQueue<'_, '_>,
    literals: &mut Vec<JavaString>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue
        .methods
        .iter()
        .position(|method| method.as_ref().is_some_and(is_object_value_method))
    {
        return Ok(id);
    }
    let to_string = byte_io::virtual_site(
        queue,
        ClassId::Object,
        b"toString",
        b"()Ljava/lang/String;",
        pc,
    )?;
    let null = JavaString::from_modified_utf8(b"null")
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let ops = [
        Op::LoadReference(0),
        Op::NullBranch(true, 5),
        Op::LoadReference(0),
        Op::CallInstance(to_string),
        Op::ReturnReference,
        register_literal(null, literals, pc)?,
        Op::ReturnReference,
    ];
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(MethodProgram {
        owner: ClassId::String,
        name: b"valueOf".to_vec(),
        descriptor: OBJECT_VALUE_DESCRIPTOR.to_vec(),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        parameters: vec![ValueType::Reference(ClassId::Object)],
        return_type: ReturnType::Reference(ClassId::String),
        code_len: ops.len(),
        max_stack: 1,
        max_locals: 1,
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }));
    Ok(id)
}

pub(in crate::execution) fn constructor_target(
    descriptor: &[u8],
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let constructor = StringConstructor::resolve(descriptor).ok_or_else(|| {
        error(
            pc,
            PrepareErrorKind::UnsupportedMethod("String constructor outside subset"),
        )
    })?;
    if let Some(id) = methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::String && method.descriptor == descriptor
        })
    }) {
        return Ok(id);
    }
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = methods.len();
    methods.push(Some(constructor.method(descriptor)));
    Ok(id)
}

pub(in crate::execution) fn enqueue_buffer_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue.methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::String && method.descriptor == BUFFER_CONSTRUCTOR
        })
    }) {
        return Ok(id);
    }
    let buffer = queue
        .environment
        .id_for_name(BUFFER_CLASS)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    let snapshot = byte_io::virtual_site(queue, buffer, b"toString", b"()Ljava/lang/String;", pc)?;
    let mut method = StringConstructor::Buffer.method(BUFFER_CONSTRUCTOR);
    method.parameters[0] = ValueType::Reference(buffer);
    method.instructions.splice(
        2..2,
        [
            Instruction {
                pc: 4,
                op: Op::LoadReference(1),
            },
            Instruction {
                pc: 5,
                op: Op::CallInstance(snapshot),
            },
            Instruction {
                pc: 6,
                op: Op::StoreReference(1),
            },
        ],
    );
    method.instructions[5].pc = 7;
    method.instructions[6].pc = 8;
    method.code_len = 9;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    Ok(id)
}
