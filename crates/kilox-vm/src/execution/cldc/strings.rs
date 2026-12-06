// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 String bindings. UTF-16 values and canonical identities are VM state.

use super::{byte_io, legacy_charset};
use crate::class_library::string::{CaseConversion, JavaString, StringChange, StringError};
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    bootstrap_super_constructor, distinct_objects_mut, error, gc, heap_object, heap_object_mut,
    object_index, BundleMethodQueue, ClassId, ExecutionError, Instruction, IntFrame, IntMachine,
    IntProgram, MethodProgram, ObjectBody, ObjectId, ObjectRecord, Op, PrepareError,
    PrepareErrorKind, ReturnType, Value, ValueType,
};

// Independent host payload budget, charged in UTF-16 bytes, including intern roots.
pub(in crate::execution) const MAX_STRING_BYTES: usize = 1024 * 1024;
pub(in crate::execution) const BUFFER_CLASS: &[u8] = b"java/lang/StringBuffer";
pub(in crate::execution) const BUFFER_CONSTRUCTOR: &[u8] = b"(Ljava/lang/StringBuffer;)V";
// Each supported constructor descriptor can add one deduplicated wrapper.
const OBJECT_VALUE_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;)Ljava/lang/String;";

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

fn register_literal(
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

#[derive(Debug)]
pub(in crate::execution) enum StringFault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<ExecutionError> for StringFault {
    fn from(e: ExecutionError) -> Self {
        Self::Host(e)
    }
}
impl From<StringError> for StringFault {
    fn from(e: StringError) -> Self {
        match e {
            StringError::IndexOutOfBounds => Self::Guest(ClassId::IndexOutOfBoundsException),
            StringError::AllocationFailed => Self::Host(ExecutionError::AllocationFailed),
            _ => Self::Host(ExecutionError::StringLimitExceeded),
        }
    }
}

fn integer(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified String integer")
    };
    value
}

pub(in crate::execution) fn allocation_need(
    program: &IntProgram,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let units = |value| match value {
        Value::Object(id) => heap_object(objects, id).and_then(|o| match &o.body {
            ObjectBody::String { value, .. } => Some(value.as_units().len()),
            ObjectBody::CharArray(value) => Some(value.len()),
            ObjectBody::ByteArray(value) => Some(value.len()),
            _ => None,
        }),
        _ => None,
    };
    let requested = match program.methods[frame.method].instructions[frame.position].op {
        Op::StringInit(ctor) => match ctor {
            StringConstructor::Empty => 0,
            StringConstructor::Copy
            | StringConstructor::Chars
            | StringConstructor::Bytes
            | StringConstructor::BytesCharset => frame.locals[1].and_then(units).unwrap_or(0),
            // The synchronized snapshot has already allocated its payload.
            StringConstructor::Buffer => return gc::AllocationNeed::String(0),
            StringConstructor::CharsRange
            | StringConstructor::BytesRange
            | StringConstructor::BytesRangeCharset => match frame.locals[3] {
                Some(Value::Int(n)) => usize::try_from(n).unwrap_or(0),
                _ => 0,
            },
        },
        Op::StringCall(call) => {
            let start = frame.stack.len() - call.argument_count();
            let args = &frame.stack[start..];
            let length = units(args[0]).unwrap_or(0);
            match call {
                StringCall::ToCharArray => return gc::AllocationNeed::Array(length * 2),
                // UTF-16 pairs may reduce the actual byte count by one.
                StringCall::GetBytes => return gc::AllocationNeed::Array(length),
                StringCall::GetBytesCharset => return gc::AllocationNeed::Array(length * 3),
                StringCall::Substring => length.saturating_sub(integer(args[1]).max(0) as usize),
                StringCall::SubstringRange => {
                    integer(args[2]).saturating_sub(integer(args[1])).max(0) as usize
                }
                StringCall::Concat => length.saturating_add(units(args[1]).unwrap_or(0)),
                StringCall::Case(_) | StringCall::Trim | StringCall::Replace => length,
                StringCall::BooleanValue => 5,
                StringCall::CharValue => 1,
                StringCall::CharsValue => length,
                StringCall::CharsRangeValue => integer(args[2]).max(0) as usize,
                StringCall::IntValue => 11,
                StringCall::LongValue => 20,
                _ => return gc::AllocationNeed::Object,
            }
        }
        _ => 0,
    };
    gc::AllocationNeed::String(requested.saturating_mul(2))
}

impl IntMachine {
    pub(in crate::execution) fn string_value(
        &self,
        value: Value,
    ) -> Result<&JavaString, StringFault> {
        if value == Value::Null {
            return Err(StringFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = value else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        match heap_object(&self.objects, id) {
            Some(ObjectRecord {
                class: ClassId::String,
                construction_complete: true,
                body: ObjectBody::String { value, .. },
                ..
            }) => Ok(value),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }
    pub(in crate::execution) fn string_budget(&self, bytes: usize) -> Result<(), StringFault> {
        if self
            .string_bytes
            .checked_add(bytes)
            .is_none_or(|n| n > MAX_STRING_BYTES)
        {
            return Err(ExecutionError::StringLimitExceeded.into());
        }
        Ok(())
    }
    pub(in crate::execution) fn canonical_string(&self, units: &[u16]) -> Option<ObjectId> {
        self.objects.iter().find_map(|o| match &o.body {
            ObjectBody::String {
                value,
                interned: true,
            } if value.as_units() == units => Some(o.id),
            _ => None,
        })
    }
    pub(in crate::execution) fn allocate_string(
        &mut self,
        value: JavaString,
        interned: bool,
    ) -> Result<ObjectId, StringFault> {
        let bytes = value.as_units().len() * 2;
        self.string_budget(bytes)?;
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class: ClassId::String,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::String { value, interned },
        });
        Ok(id)
    }
    pub(in crate::execution) fn initialize_string(
        &mut self,
        current: usize,
        constructor: StringConstructor,
    ) -> Result<(), StringFault> {
        let frame = &self.frames[current];
        let receiver = frame
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let value = match constructor {
            StringConstructor::Empty => JavaString::empty(),
            StringConstructor::Copy => {
                let source = frame.locals[1].ok_or(ExecutionError::InvalidConstructorState)?;
                let units = self.string_value(source)?.as_units();
                self.string_budget(units.len() * 2)?;
                JavaString::from_units(units)?
            }
            StringConstructor::Buffer => {
                let Some(Value::Object(id)) = frame.locals[1] else {
                    return Err(ExecutionError::InvalidConstructorState.into());
                };
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::String {
                    value,
                    interned: false,
                } = &mut object.body
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                // StringBuffer is final and toString returns a fresh String. Its
                // payload can move into the constructor receiver without a second copy.
                self.string_bytes -= value.as_units().len() * 2;
                std::mem::replace(value, JavaString::empty())
            }
            StringConstructor::Chars | StringConstructor::CharsRange => {
                let arg = frame.locals[1].expect("char[] argument");
                let range = if constructor == StringConstructor::CharsRange {
                    let Some(Value::Int(offset)) = frame.locals.get(2).copied().flatten() else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let Some(Value::Int(count)) = frame.locals.get(3).copied().flatten() else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    Some((offset, count))
                } else {
                    None
                };
                self.copy_string_chars(arg, range)?
            }
            StringConstructor::Bytes
            | StringConstructor::BytesRange
            | StringConstructor::BytesCharset
            | StringConstructor::BytesRangeCharset => {
                let arg = frame.locals[1].expect("byte[] argument");
                if arg == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let Value::Object(id) = arg else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let charset_arg = match constructor {
                    StringConstructor::BytesCharset => Some(frame.locals[2].expect("encoding arg")),
                    StringConstructor::BytesRangeCharset => {
                        Some(frame.locals[4].expect("encoding arg"))
                    }
                    _ => None,
                };
                let charset = if let Some(enc_val) = charset_arg {
                    let enc_str = self.string_value(enc_val)?;
                    Some(parse_charset(enc_str.as_units()).ok_or_else(|| {
                        let ex = self
                            .program
                            .class_environment
                            .id_for_name(b"java/io/UnsupportedEncodingException")
                            .unwrap_or(ClassId::IoException);
                        StringFault::Guest(ex)
                    })?)
                } else {
                    None
                };
                let bytes = self
                    .byte_array(id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let bytes = if matches!(
                    constructor,
                    StringConstructor::BytesRange | StringConstructor::BytesRangeCharset
                ) {
                    let Some(Value::Int(offset)) = frame.locals.get(2).copied().flatten() else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let Some(Value::Int(count)) = frame.locals.get(3).copied().flatten() else {
                        return Err(ExecutionError::InvalidConstructorState.into());
                    };
                    let offset =
                        usize::try_from(offset).map_err(|_| StringError::IndexOutOfBounds)?;
                    let count =
                        usize::try_from(count).map_err(|_| StringError::IndexOutOfBounds)?;
                    bytes
                        .get(offset..)
                        .and_then(|tail| tail.get(..count))
                        .ok_or(StringError::IndexOutOfBounds)?
                } else {
                    bytes
                };
                match charset {
                    None | Some(Charset::Iso88591) => {
                        // CLDC 1.1 default encoding. Kilox uses ISO-8859-1.
                        self.string_budget(bytes.len() * 2)?;
                        JavaString::from_latin1(bytes)?
                    }
                    Some(enc) => {
                        let units = decode_bytes_with_charset(bytes, enc);
                        self.string_budget(units.len() * 2)?;
                        JavaString::from_owned_units(units)?
                    }
                }
            }
        };
        let bytes = value.as_units().len() * 2;
        self.string_budget(bytes)?;
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if object.class != ClassId::String || object.construction_complete {
            return Err(ExecutionError::InvalidConstructorState.into());
        }
        self.string_bytes = self.string_bytes - object.string_bytes() + bytes;
        object.body = ObjectBody::String {
            value,
            interned: false,
        };
        Ok(())
    }

    fn copy_string_chars(
        &self,
        array: Value,
        range: Option<(i32, i32)>,
    ) -> Result<JavaString, StringFault> {
        if array == Value::Null {
            return Err(StringFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = array else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let units = self
            .char_array(id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let (offset, count) = range.unwrap_or((0, units.len() as i32));
        if offset < 0
            || count < 0
            || offset as usize > units.len()
            || count as usize > units.len() - offset as usize
        {
            return Err(StringError::IndexOutOfBounds.into());
        }
        self.string_budget(count as usize * 2)?;
        Ok(JavaString::from_units_range(units, offset, count)?)
    }
    pub(in crate::execution) fn call_string(
        &mut self,
        call: StringCall,
        args: &[Value],
    ) -> Result<Option<Value>, StringFault> {
        if call.is_static() {
            let value = match call {
                StringCall::BooleanValue => {
                    let text: &[u8] = if integer(args[0]) & 1 != 0 {
                        b"true"
                    } else {
                        b"false"
                    };
                    self.string_budget(text.len() * 2)?;
                    JavaString::from_modified_utf8(text)?
                }
                StringCall::CharValue => {
                    self.string_budget(2)?;
                    JavaString::from_units(&[integer(args[0]) as u16])?
                }
                StringCall::CharsValue => self.copy_string_chars(args[0], None)?,
                StringCall::CharsRangeValue => {
                    self.copy_string_chars(args[0], Some((integer(args[1]), integer(args[2]))))?
                }
                StringCall::IntValue => {
                    return self
                        .format_integral(i64::from(integer(args[0])), 10)
                        .map(Some)
                }
                StringCall::LongValue => {
                    let Value::Long(value) = args[0] else {
                        unreachable!("verified long argument");
                    };
                    return self.format_integral(value, 10).map(Some);
                }
                _ => unreachable!(),
            };
            let id = self.allocate_string(value, false)?;
            return Ok(Some(Value::Object(id)));
        }
        let receiver = args[0];
        let source = self.string_value(receiver)?;
        let new_value = match call {
            StringCall::Length => return Ok(Some(Value::Int(source.length()))),
            StringCall::CharAt => {
                return Ok(Some(Value::Int(i32::from(
                    source.char_at(integer(args[1]))?,
                ))))
            }
            StringCall::HashCode => return Ok(Some(Value::Int(source.hash_code()))),
            StringCall::Equals => {
                return Ok(Some(Value::Int(i32::from(
                    self.string_value(args[1]).is_ok_and(|v| v == source),
                ))))
            }
            StringCall::EqualsIgnoreCase => {
                let equal = args[1] != Value::Null
                    && source.equals_ignore_case(self.string_value(args[1])?);
                return Ok(Some(Value::Int(i32::from(equal))));
            }
            StringCall::Case(conversion) => {
                if source
                    .as_units()
                    .iter()
                    .all(|&unit| conversion.map(unit) == unit)
                {
                    return Ok(Some(receiver));
                }
                self.string_budget(source.as_units().len() * 2)?;
                StringChange::New(source.convert_case(conversion)?)
            }
            StringCall::CompareTo => {
                return Ok(Some(Value::Int(
                    source.compare_to(self.string_value(args[1])?),
                )))
            }
            StringCall::RegionMatches => {
                let other = self.string_value(args[3])?;
                return Ok(Some(Value::Int(i32::from(source.region_matches(
                    integer(args[1]) & 1 != 0,
                    integer(args[2]),
                    other,
                    integer(args[4]),
                    integer(args[5]),
                )))));
            }
            StringCall::StartsWith | StringCall::StartsWithOffset => {
                return Ok(Some(Value::Int(i32::from(source.starts_with(
                    self.string_value(args[1])?,
                    if call == StringCall::StartsWith {
                        0
                    } else {
                        integer(args[2])
                    },
                )))))
            }
            StringCall::EndsWith => {
                return Ok(Some(Value::Int(i32::from(
                    source.ends_with(self.string_value(args[1])?),
                ))))
            }
            StringCall::ToString => return Ok(Some(receiver)),
            StringCall::Intern => {
                let Value::Object(id) = receiver else {
                    unreachable!()
                };
                if let Some(canonical) = self.canonical_string(source.as_units()) {
                    return Ok(Some(Value::Object(canonical)));
                }
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::String { interned, .. } = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                *interned = true;
                return Ok(Some(receiver));
            }
            StringCall::Substring | StringCall::SubstringRange => {
                let begin = integer(args[1]);
                let end = if call == StringCall::Substring {
                    source.length()
                } else {
                    integer(args[2])
                };
                if begin < 0 || end < begin || end > source.length() {
                    return Err(StringError::IndexOutOfBounds.into());
                }
                self.string_budget((end - begin) as usize * 2)?;
                StringChange::New(source.substring(begin, end)?)
            }
            StringCall::Concat => {
                let argument = self.string_value(args[1])?;
                if argument.length() != 0 {
                    self.string_budget((source.as_units().len() + argument.as_units().len()) * 2)?;
                }
                source.concat(argument)?
            }
            StringCall::Replace => {
                let old = integer(args[1]) as u16;
                let new = integer(args[2]) as u16;
                if !source.as_units().contains(&old) {
                    return Ok(Some(receiver));
                }
                self.string_budget(source.as_units().len() * 2)?;
                source.replace(old, new)?
            }
            StringCall::Trim => {
                let units = source.as_units();
                let start = units.iter().position(|u| *u > 0x20).unwrap_or(units.len());
                let end = units
                    .iter()
                    .rposition(|u| *u > 0x20)
                    .map_or(start, |i| i + 1);
                if start != 0 || end != units.len() {
                    self.string_budget((end - start) * 2)?;
                }
                source.trim()?
            }
            StringCall::ToCharArray => {
                let length = source.length();
                let id = self.allocate_array(ClassId::CharArray, length as usize)?;
                let Value::Object(source_id) = receiver else {
                    unreachable!()
                };
                let a = object_index(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::CharArray(units)) =
                    (&source.body, &mut destination.body)
                else {
                    unreachable!()
                };
                units.copy_from_slice(value.as_units());
                return Ok(Some(Value::Object(id)));
            }
            StringCall::GetBytesCharset => {
                let enc_str = self.string_value(args[1])?;
                let charset = parse_charset(enc_str.as_units()).ok_or_else(|| {
                    let ex = self
                        .program
                        .class_environment
                        .id_for_name(b"java/io/UnsupportedEncodingException")
                        .unwrap_or(ClassId::IoException);
                    StringFault::Guest(ex)
                })?;
                let encoded =
                    encode_units_with_charset(self.string_value(receiver)?.as_units(), charset);
                let id = self.allocate_array(ClassId::ByteArray, encoded.len())?;
                let object = heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::ByteArray(bytes) = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                for (dst, src) in bytes.iter_mut().zip(encoded) {
                    *dst = src as i8;
                }
                return Ok(Some(Value::Object(id)));
            }
            StringCall::GetBytes => {
                let length = source.latin1_bytes().count();
                let id = self.allocate_array(ClassId::ByteArray, length)?;
                let Value::Object(source_id) = receiver else {
                    unreachable!()
                };
                let a = object_index(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::ByteArray(bytes)) =
                    (&source.body, &mut destination.body)
                else {
                    unreachable!()
                };
                for (destination, byte) in bytes.iter_mut().zip(value.latin1_bytes()) {
                    *destination = byte;
                }
                return Ok(Some(Value::Object(id)));
            }
            StringCall::IndexOfChar | StringCall::IndexOfCharFrom => {
                let from = if call == StringCall::IndexOfCharFrom {
                    integer(args[2])
                } else {
                    0
                };
                return Ok(Some(Value::Int(
                    source.index_of_char(integer(args[1]), from),
                )));
            }
            StringCall::IndexOfString | StringCall::IndexOfStringFrom => {
                let needle = self.string_value(args[1])?;
                let from = if call == StringCall::IndexOfStringFrom {
                    integer(args[2])
                } else {
                    0
                };
                // The backend keeps its clamped helper behavior; the guest
                // predicate has no candidate position when from exceeds length.
                if call == StringCall::IndexOfStringFrom && from > source.length() {
                    return Ok(Some(Value::Int(-1)));
                }
                return Ok(Some(Value::Int(source.index_of(needle, from)?)));
            }
            StringCall::LastIndexOfChar | StringCall::LastIndexOfCharFrom => {
                let from = if call == StringCall::LastIndexOfCharFrom {
                    integer(args[2])
                } else {
                    source.length() - 1
                };
                return Ok(Some(Value::Int(
                    source.last_index_of_char(integer(args[1]), from),
                )));
            }
            StringCall::GetChars => {
                if args[3] == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let (Value::Object(a), Value::Object(b)) = (receiver, args[3]) else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let a = object_index(&self.objects, a).ok_or(ExecutionError::InvalidHeapState)?;
                let b = object_index(&self.objects, b).ok_or(ExecutionError::InvalidHeapState)?;
                if a == b {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                let (source, destination) = distinct_objects_mut(&mut self.objects, a, b);
                let (ObjectBody::String { value, .. }, ObjectBody::CharArray(units)) =
                    (&source.body, &mut destination.body)
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                value.get_chars(integer(args[1]), integer(args[2]), units, integer(args[4]))?;
                return Ok(None);
            }
            _ => unreachable!("static String call handled before reading the receiver"),
        };
        Ok(Some(match new_value {
            StringChange::Unchanged => receiver,
            StringChange::New(value) => Value::Object(self.allocate_string(value, false)?),
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Charset {
    Utf8,
    Iso88591,
    Ascii,
    Utf16,
    Utf16Be,
    Utf16Le,
    Legacy(&'static encoding_rs::Encoding),
}

fn parse_charset(units: &[u16]) -> Option<Charset> {
    if let Some(codec) = legacy_charset::code(units).and_then(legacy_charset::encoding) {
        return Some(Charset::Legacy(codec));
    }
    let mut normalized = Vec::with_capacity(units.len());
    for &unit in units {
        if unit > 0x7f {
            return None;
        }
        let b = (unit as u8).to_ascii_uppercase();
        if !b.is_ascii_whitespace() {
            normalized.push(b);
        }
    }
    match normalized.as_slice() {
        b"UTF-8" | b"UTF8" => Some(Charset::Utf8),
        b"ISO-8859-1" | b"ISO8859_1" | b"ISO8859-1" | b"ISO_8859-1" | b"8859_1" | b"LATIN1" => {
            Some(Charset::Iso88591)
        }
        b"US-ASCII" | b"ASCII" => Some(Charset::Ascii),
        b"UTF-16" | b"UTF16" | b"UNICODE" => Some(Charset::Utf16),
        b"UTF-16BE" | b"UTF16BE" | b"UNICODEBIGUNMARKED" | b"UNICODEBIG" => Some(Charset::Utf16Be),
        b"UTF-16LE" | b"UTF16LE" | b"UNICODELITTLEUNMARKED" | b"UNICODELITTLE" => {
            Some(Charset::Utf16Le)
        }
        _ => None,
    }
}

fn decode_bytes_with_charset(bytes: &[i8], charset: Charset) -> Vec<u16> {
    let raw: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
    match charset {
        Charset::Legacy(codec) => codec
            .decode_without_bom_handling(&raw)
            .0
            .encode_utf16()
            .collect(),
        Charset::Utf8 => String::from_utf8_lossy(&raw).encode_utf16().collect(),
        Charset::Iso88591 => raw.into_iter().map(u16::from).collect(),
        Charset::Ascii => raw
            .into_iter()
            .map(|b| if b <= 0x7f { u16::from(b) } else { 0xfffd })
            .collect(),
        Charset::Utf16Be => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_be_bytes(pair))
            .collect(),
        Charset::Utf16Le => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect(),
        Charset::Utf16 => {
            let (le, slice) = if raw.starts_with(&[0xff, 0xfe]) {
                (true, &raw[2..])
            } else if raw.starts_with(&[0xfe, 0xff]) {
                (false, &raw[2..])
            } else {
                (false, raw.as_slice())
            };
            slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| {
                    if le {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                })
                .collect()
        }
    }
}

fn encode_units_with_charset(units: &[u16], charset: Charset) -> Vec<u8> {
    match charset {
        Charset::Legacy(codec) => legacy_charset::encode(units, codec),
        Charset::Utf8 => String::from_utf16_lossy(units).into_bytes(),
        Charset::Iso88591 => units
            .iter()
            .map(|&u| if u <= 0xff { u as u8 } else { b'?' })
            .collect(),
        Charset::Ascii => units
            .iter()
            .map(|&u| if u <= 0x7f { u as u8 } else { b'?' })
            .collect(),
        Charset::Utf16Be => {
            let mut out = Vec::with_capacity(units.len() * 2);
            for &u in units {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
        Charset::Utf16Le => {
            let mut out = Vec::with_capacity(units.len() * 2);
            for &u in units {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out
        }
        Charset::Utf16 => {
            let mut out = Vec::with_capacity(2 + units.len() * 2);
            out.extend_from_slice(&[0xfe, 0xff]);
            for &u in units {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::vm::{ExceptionHandlerProgram, IntProgram, Step};

    fn machine(strings: bool) -> IntMachine {
        let mut program = IntProgram::prepare_class_bundle_from_jar(
            include_bytes!("../../../../../tests/fixtures/cldc-char-array-45_3.jar"),
            b"CharArrayProof",
            b"overlappingCopy",
            b"()I",
        )
        .unwrap();
        if strings {
            // These tests exercise private heap/codec state, without executing this frame.
            program.string_literals.push(JavaString::empty());
            program.methods[program.entry].instructions[0].op = Op::StringLiteral(0);
        }
        IntMachine::new(program)
    }

    #[test]
    fn canonical_roots_survive_collection_without_reusing_identity() {
        let mut vm = machine(true);
        let dead = vm
            .allocate_string(JavaString::from_units(&[65]).unwrap(), false)
            .unwrap();
        let canonical = vm
            .allocate_string(
                JavaString::from_units(&[0, 0xd800, 65, 0xdc00]).unwrap(),
                true,
            )
            .unwrap();
        let next = vm.next_object_id;
        let plan = vm.plan_collection(&[], &[]).unwrap();
        assert_eq!(plan.reclaimed, 1);
        vm.apply_collection(plan, &mut [], None);
        assert!(heap_object(&vm.objects, dead).is_none());
        assert_eq!(
            vm.canonical_string(&[0, 0xd800, 65, 0xdc00]),
            Some(canonical)
        );
        assert_eq!(vm.next_object_id, next);
        let new = vm.allocate_string(JavaString::empty(), false).unwrap();
        assert_eq!(new.0, next);
    }

    #[test]
    fn aggregate_string_budget_fails_without_installing_another_record() {
        let mut vm = machine(true);
        let units = vec![0xd800; MAX_STRING_BYTES / 2];
        vm.allocate_string(JavaString::from_units(&units).unwrap(), false)
            .unwrap();
        let next = vm.next_object_id;
        assert!(matches!(
            vm.allocate_string(JavaString::from_units(&[65]).unwrap(), false),
            Err(StringFault::Host(ExecutionError::StringLimitExceeded))
        ));
        assert_eq!(vm.objects.len(), 1);
        assert_eq!(vm.next_object_id, next);
    }

    #[test]
    fn protected_string_construction_still_rejects_uninitialized_local_aliases() {
        let vm = machine(true);
        let mut methods = vm.program.methods.clone();
        let target = methods.len();
        methods.push(StringConstructor::Copy.method(b"(Ljava/lang/String;)V"));
        let mut method = methods[vm.program.entry].clone();
        method.instructions = [
            Op::AllocateObject(ClassId::String),
            Op::Duplicate,
            Op::StoreReference(0),
            Op::PushNull,
            Op::Call(target),
            Op::Push(42),
            Op::ReturnInt,
            Op::Pop,
            Op::LoadReference(0),
            Op::Pop,
            Op::Push(42),
            Op::ReturnInt,
        ]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect();
        method.max_locals = 1;
        method.max_stack = 2;
        method.code_len = 12;
        method.exception_handlers = vec![ExceptionHandlerProgram {
            start_pc: 4,
            end_pc: 5,
            handler_index: 7,
            catch_class: Some(ClassId::NullPointerException),
        }];
        assert_eq!(
            method
                .validate_with_environment(
                    &methods,
                    &vm.program.fields,
                    &vm.program.class_environment,
                    &[],
                    &[]
                )
                .expect_err("reading uninitialized constructor alias in handler must be rejected")
                .kind,
            PrepareErrorKind::UninitializedLocal
        );
    }

    #[test]
    fn incomplete_scan_finds_new_objects_after_collection() {
        let mut vm = machine(true);
        vm.allocate_string(JavaString::empty(), false).unwrap();
        assert!(!gc::incomplete_cleanup(&mut vm, &[]));
        assert_eq!(vm.incomplete_scan_from, vm.next_object_id);

        let first = vm.allocate_object(ClassId::String).unwrap();
        vm.allocate_string(JavaString::empty(), false).unwrap();
        assert!(gc::incomplete_cleanup(&mut vm, &[]));
        assert_eq!(vm.incomplete_scan_from, first.0);
        let plan = vm.plan_collection(&[], &[]).unwrap();
        vm.apply_collection(plan, &mut [], None);
        assert!(!gc::incomplete_cleanup(&mut vm, &[]));

        let second = vm.allocate_object(ClassId::String).unwrap();
        assert!(gc::incomplete_cleanup(&mut vm, &[]));
        assert_eq!(vm.incomplete_scan_from, second.0);
    }

    #[test]
    fn incomplete_cleanup_keeps_live_uninitialized_aliases_and_reclaims_only_orphans() {
        let mut vm = machine(true);
        let live = vm.allocate_object(ClassId::String).unwrap();
        let orphan = vm.allocate_object(ClassId::String).unwrap();
        vm.frames
            .last_mut()
            .unwrap()
            .stack
            .push(Value::UninitializedObject(live));
        assert!(gc::incomplete_cleanup(&mut vm, &[]));
        let pc = vm.pc();
        assert_eq!(vm.step(), Step::GarbageCollected { objects: 1 });
        assert_eq!(vm.pc(), pc);
        assert!(heap_object(&vm.objects, orphan).is_none());
        assert!(
            !heap_object(&vm.objects, live)
                .unwrap()
                .construction_complete
        );
        assert_eq!(
            vm.frames.last().unwrap().stack.last(),
            Some(&Value::UninitializedObject(live))
        );
    }
}
