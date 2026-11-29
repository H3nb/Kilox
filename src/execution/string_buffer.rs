// SPDX-License-Identifier: GPL-3.0-only
//! Bounded CLDC StringBuffer storage and the supported guest bindings.

use super::*;
use crate::class_library::integral;

pub(super) const MAX_BUFFER_BYTES: usize = 1024 * 1024;
pub(super) const DEFAULT_CAPACITY: usize = 16;
pub(super) const METHOD_ALLOWANCE: usize = CONSTRUCTORS.len() + CALLS.len();

const MAX_CAPACITY: usize = MAX_BUFFER_BYTES / 2;
const NULL_UNITS: [u16; 4] = [b'n' as u16, b'u' as u16, b'l' as u16, b'l' as u16];
const TRUE_UNITS: &[u16] = &[b't' as u16, b'r' as u16, b'u' as u16, b'e' as u16];
const FALSE_UNITS: &[u16] = &[
    b'f' as u16,
    b'a' as u16,
    b'l' as u16,
    b's' as u16,
    b'e' as u16,
];
const PUBLIC_SYNCHRONIZED: u16 = 0x0021;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Constructor {
    Empty,
    Capacity,
    String,
}

const CONSTRUCTORS: [Constructor; 3] = [
    Constructor::Empty,
    Constructor::Capacity,
    Constructor::String,
];

impl Constructor {
    pub(super) fn descriptor(self) -> &'static [u8] {
        match self {
            Self::Empty => b"()V",
            Self::Capacity => b"(I)V",
            Self::String => b"(Ljava/lang/String;)V",
        }
    }

    fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Empty => &[],
            Self::Capacity => &[ValueType::Int],
            Self::String => &[ValueType::Reference(ClassId::String)],
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        matches!(
            (self, class),
            (Self::Capacity, ClassId::NegativeArraySizeException)
                | (Self::String, ClassId::NullPointerException)
        )
    }

    fn initial_contents(
        self,
        argument: Option<Value>,
        objects: &[ObjectRecord],
    ) -> Result<(&[u16], usize), StringFault> {
        match (self, argument) {
            (Self::Empty, _) => Ok((&[], DEFAULT_CAPACITY)),
            (Self::Capacity, Some(Value::Int(capacity))) => {
                let capacity = usize::try_from(capacity)
                    .map_err(|_| StringFault::Guest(ClassId::NegativeArraySizeException))?;
                Ok((&[], capacity))
            }
            (Self::String, Some(Value::Null)) => {
                Err(StringFault::Guest(ClassId::NullPointerException))
            }
            (Self::String, Some(Value::Object(id))) => {
                let units = string_units(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
                let capacity = units
                    .len()
                    .checked_add(DEFAULT_CAPACITY)
                    .ok_or(ExecutionError::StringLimitExceeded)?;
                Ok((units, capacity))
            }
            _ => Err(ExecutionError::InvalidConstructorState.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    AppendString,
    AppendObject,
    AppendCharArray,
    AppendCharArrayRange,
    ToString,
    AppendChar,
    AppendBoolean,
    AppendInt,
    AppendLong,
    AppendFloat,
    AppendDouble,
    Length,
    Capacity,
    EnsureCapacity,
    SetLength,
    InsertString,
    InsertChar,
    InsertInt,
    InsertCharArray,
    GetChars,
    CharAt,
    SetCharAt,
    Delete,
    DeleteCharAt,
    InsertLong,
    InsertFloat,
    InsertDouble,
    InsertObject,
    InsertBoolean,
    Reverse,
}

const CALLS: &[Call] = &[
    Call::AppendString,
    Call::AppendObject,
    Call::AppendCharArray,
    Call::AppendCharArrayRange,
    Call::ToString,
    Call::AppendChar,
    Call::AppendBoolean,
    Call::AppendInt,
    Call::AppendLong,
    Call::AppendFloat,
    Call::AppendDouble,
    Call::Length,
    Call::Capacity,
    Call::EnsureCapacity,
    Call::SetLength,
    Call::InsertString,
    Call::InsertChar,
    Call::InsertInt,
    Call::InsertCharArray,
    Call::GetChars,
    Call::CharAt,
    Call::SetCharAt,
    Call::Delete,
    Call::DeleteCharAt,
    Call::InsertLong,
    Call::InsertFloat,
    Call::InsertDouble,
    Call::InsertObject,
    Call::InsertBoolean,
    Call::Reverse,
];

impl Call {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner != b"java/lang/StringBuffer" {
            return None;
        }
        CALLS
            .iter()
            .copied()
            .find(|call| call.signature() == (name, descriptor))
    }

    pub(super) fn owner(self) -> ClassId {
        ClassId::StringBuffer
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::AppendString => (b"append", b"(Ljava/lang/String;)Ljava/lang/StringBuffer;"),
            Self::AppendObject => (b"append", b"(Ljava/lang/Object;)Ljava/lang/StringBuffer;"),
            Self::AppendCharArray => (b"append", b"([C)Ljava/lang/StringBuffer;"),
            Self::AppendCharArrayRange => (b"append", b"([CII)Ljava/lang/StringBuffer;"),
            Self::ToString => (b"toString", b"()Ljava/lang/String;"),
            Self::AppendChar => (b"append", b"(C)Ljava/lang/StringBuffer;"),
            Self::AppendBoolean => (b"append", b"(Z)Ljava/lang/StringBuffer;"),
            Self::AppendInt => (b"append", b"(I)Ljava/lang/StringBuffer;"),
            Self::AppendLong => (b"append", b"(J)Ljava/lang/StringBuffer;"),
            Self::AppendFloat => (b"append", b"(F)Ljava/lang/StringBuffer;"),
            Self::AppendDouble => (b"append", b"(D)Ljava/lang/StringBuffer;"),
            Self::Length => (b"length", b"()I"),
            Self::Capacity => (b"capacity", b"()I"),
            Self::EnsureCapacity => (b"ensureCapacity", b"(I)V"),
            Self::SetLength => (b"setLength", b"(I)V"),
            Self::InsertString => (b"insert", b"(ILjava/lang/String;)Ljava/lang/StringBuffer;"),
            Self::InsertChar => (b"insert", b"(IC)Ljava/lang/StringBuffer;"),
            Self::InsertInt => (b"insert", b"(II)Ljava/lang/StringBuffer;"),
            Self::InsertCharArray => (b"insert", b"(I[C)Ljava/lang/StringBuffer;"),
            Self::GetChars => (b"getChars", b"(II[CI)V"),
            Self::CharAt => (b"charAt", b"(I)C"),
            Self::SetCharAt => (b"setCharAt", b"(IC)V"),
            Self::Delete => (b"delete", b"(II)Ljava/lang/StringBuffer;"),
            Self::DeleteCharAt => (b"deleteCharAt", b"(I)Ljava/lang/StringBuffer;"),
            Self::InsertLong => (b"insert", b"(IJ)Ljava/lang/StringBuffer;"),
            Self::InsertFloat => (b"insert", b"(IF)Ljava/lang/StringBuffer;"),
            Self::InsertDouble => (b"insert", b"(ID)Ljava/lang/StringBuffer;"),
            Self::InsertObject => (b"insert", b"(ILjava/lang/Object;)Ljava/lang/StringBuffer;"),
            Self::InsertBoolean => (b"insert", b"(IZ)Ljava/lang/StringBuffer;"),
            Self::Reverse => (b"reverse", b"()Ljava/lang/StringBuffer;"),
        }
    }

    /// Parameters exclude the receiver, as JVM method descriptors do.
    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::AppendString => &[ValueType::Reference(ClassId::String)],
            Self::AppendObject => &[ValueType::Reference(ClassId::Object)],
            Self::AppendCharArray => &[ValueType::Reference(ClassId::CharArray)],
            Self::AppendCharArrayRange => &[
                ValueType::Reference(ClassId::CharArray),
                ValueType::Int,
                ValueType::Int,
            ],
            Self::InsertString => &[ValueType::Int, ValueType::Reference(ClassId::String)],
            Self::InsertObject => &[ValueType::Int, ValueType::Reference(ClassId::Object)],
            Self::InsertChar
            | Self::InsertBoolean
            | Self::InsertInt
            | Self::SetCharAt
            | Self::Delete => &[ValueType::Int, ValueType::Int],
            Self::InsertLong => &[ValueType::Int, ValueType::Long],
            Self::InsertFloat => &[ValueType::Int, ValueType::Float],
            Self::InsertDouble => &[ValueType::Int, ValueType::Double],
            Self::InsertCharArray => &[ValueType::Int, ValueType::Reference(ClassId::CharArray)],
            Self::GetChars => &[
                ValueType::Int,
                ValueType::Int,
                ValueType::Reference(ClassId::CharArray),
                ValueType::Int,
            ],
            Self::AppendChar
            | Self::AppendBoolean
            | Self::AppendInt
            | Self::EnsureCapacity
            | Self::SetLength
            | Self::CharAt
            | Self::DeleteCharAt => &[ValueType::Int],
            Self::AppendLong => &[ValueType::Long],
            Self::AppendFloat => &[ValueType::Float],
            Self::AppendDouble => &[ValueType::Double],
            Self::ToString | Self::Length | Self::Capacity | Self::Reverse => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self.return_type() {
            ReturnType::Reference(class) => Some(ValueType::Reference(class)),
            ReturnType::Int => Some(ValueType::Int),
            ReturnType::Void => None,
            _ => unreachable!("StringBuffer return type"),
        }
    }

    fn return_type(self) -> ReturnType {
        match self {
            Self::ToString => ReturnType::Reference(ClassId::String),
            Self::Length | Self::Capacity | Self::CharAt => ReturnType::Int,
            Self::EnsureCapacity | Self::SetLength | Self::GetChars | Self::SetCharAt => {
                ReturnType::Void
            }
            _ => ReturnType::Reference(ClassId::StringBuffer),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::NullPointerException
            || (matches!(
                self,
                Self::InsertString
                    | Self::InsertObject
                    | Self::InsertChar
                    | Self::InsertBoolean
                    | Self::InsertInt
                    | Self::InsertCharArray
                    | Self::InsertLong
                    | Self::InsertFloat
                    | Self::InsertDouble
                    | Self::CharAt
                    | Self::SetCharAt
                    | Self::Delete
                    | Self::DeleteCharAt
            ) && class == ClassId::StringIndexOutOfBoundsException)
            || (matches!(
                self,
                Self::AppendCharArrayRange | Self::GetChars | Self::SetLength
            ) && class == ClassId::IndexOutOfBoundsException)
    }

    pub(super) fn uses_char_array(self) -> bool {
        matches!(
            self,
            Self::AppendCharArray
                | Self::AppendCharArrayRange
                | Self::InsertCharArray
                | Self::GetChars
        )
    }
}

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    let class = environment
        .class_mut(ClassId::StringBuffer)
        .expect("StringBuffer bootstrap class");
    class
        .methods
        .extend(CONSTRUCTORS.iter().map(|constructor| MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: constructor.descriptor().to_vec(),
            access_flags: 0x0001,
            program_method: None,
        }));
    class.methods.extend(CALLS.iter().map(|call| {
        let (name, descriptor) = call.signature();
        MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: PUBLIC_SYNCHRONIZED,
            program_method: None,
        }
    }));
}

fn method_kind(method: &MethodProgram) -> Option<Call> {
    if method.owner != ClassId::StringBuffer || method.is_static || method.constructor {
        return None;
    }
    Call::resolve(b"java/lang/StringBuffer", &method.name, &method.descriptor)
}

pub(super) fn is_class(class: ClassId) -> bool {
    class == ClassId::StringBuffer
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method_kind(method).is_some()
}

pub(super) fn uses_implicit_monitor(method: &MethodProgram) -> bool {
    matches!(
        method_kind(method),
        Some(Call::AppendObject | Call::InsertObject)
    )
}

pub(super) fn wrapper_holds_monitor(method: &MethodProgram, position: usize) -> bool {
    // The straight-line wrappers acquire at instruction 1.
    generated(method)
        && !uses_implicit_monitor(method)
        && (2..method.instructions.len() - 1).contains(&position)
}

pub(super) fn valid_wrapper_receiver(
    frame: &IntFrame,
    method: &MethodProgram,
    id: ObjectId,
) -> bool {
    let Some(call) = method_kind(method) else {
        return true;
    };
    let receiver = Value::Object(id);
    if frame.locals.first() != Some(&Some(receiver)) {
        return false;
    }
    let Some(instruction) = method.instructions.get(frame.position) else {
        return false;
    };
    if call == Call::AppendObject {
        return (frame.position == 0 || frame.stack.first() == Some(&receiver))
            && (!matches!(instruction.op, Op::NullBranch(..) | Op::CallInstance(_))
                || frame.locals.get(1) == Some(&frame.stack.last().copied()));
    }
    if call == Call::InsertObject {
        return (frame.position == 0 || frame.stack.first() == Some(&receiver))
            && (!matches!(instruction.op, Op::NullBranch(..) | Op::CallInstance(_))
                || frame.locals.get(2) == Some(&frame.stack.last().copied()));
    }
    // The straight-line wrappers never change their receiver or argument.
    let returns_receiver = call.return_type() == ReturnType::Reference(ClassId::StringBuffer);
    match instruction.op {
        Op::MonitorEnter => frame.stack.first() == Some(&receiver),
        Op::LoadReference(1..) | Op::LoadInt(_) | Op::LoadLong(_) | Op::StringBuffer(_) => {
            let mut local = 1;
            frame.stack.first() == Some(&receiver)
                && frame
                    .stack
                    .iter()
                    .skip(1)
                    .zip(call.parameters())
                    .all(|(value, parameter)| {
                        let matches_local = frame.locals.get(local) == Some(&Some(*value));
                        local += parameter.local_slots();
                        matches_local
                    })
        }
        Op::MonitorExit => {
            frame.stack.last() == Some(&receiver)
                && (!returns_receiver || frame.stack.first() == Some(&receiver))
        }
        Op::ReturnReference => !returns_receiver || frame.stack.first() == Some(&receiver),
        Op::LoadReference(0) if frame.position == method.instructions.len() - 3 => {
            !returns_receiver || frame.stack.first() == Some(&receiver)
        }
        _ => true,
    }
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
    let call = Call::resolve(
        b"java/lang/StringBuffer",
        &declaration.name,
        &declaration.descriptor,
    )
    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let id = if matches!(call, Call::AppendObject | Call::InsertObject) {
        let to_string = byte_io::virtual_site(
            queue,
            ClassId::Object,
            b"toString",
            b"()Ljava/lang/String;",
            pc,
        )?;
        queue
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
        let id = queue.methods.len();
        let method = if call == Call::AppendObject {
            build_append_object(to_string)
        } else {
            build_insert_object(to_string)
        };
        queue.methods.push(Some(method));
        id
    } else {
        call_target(call, queue.methods, pc)?
    };
    queue
        .environment
        .class_mut(owner)
        .expect("StringBuffer owner")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

pub(super) fn legacy_call_site(
    call: Call,
    methods: &mut Vec<Option<MethodProgram>>,
    sites: &mut Vec<CallSiteProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if matches!(call, Call::AppendObject | Call::InsertObject) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "Object append/insert requires a prepared class bundle",
            ),
        ));
    }
    let target = call_target(call, methods, pc)?;
    if let Some(id) = sites
        .iter()
        .position(|site| site.targets.as_slice() == [(ClassId::StringBuffer, target)])
    {
        return Ok(id);
    }
    let (name, descriptor) = call.signature();
    sites
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = sites.len();
    sites.push(CallSiteProgram {
        owner: ClassId::StringBuffer,
        kind: CallKind::Virtual,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        parameters: call.parameters().to_vec(),
        return_type: call.return_type(),
        targets: vec![(ClassId::StringBuffer, target)],
    });
    Ok(id)
}

fn call_target(
    call: Call,
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = methods
        .iter()
        .position(|method| method.as_ref().and_then(method_kind) == Some(call))
    {
        return Ok(id);
    }
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = methods.len();
    methods.push(Some(build_method(call)));
    Ok(id)
}

fn build_append_object(to_string: usize) -> MethodProgram {
    // Keep the buffer receiver below either the virtual result or the null
    // marker. The existing String append also handles a null toString result.
    let ops = vec![
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::NullBranch(true, 6),
        Op::LoadReference(1),
        Op::CallInstance(to_string),
        Op::Goto(7),
        Op::PushNull,
        Op::StringBuffer(Call::AppendString),
        Op::ReturnReference,
    ];
    method_with_body(Call::AppendObject, ops, 2)
}

fn build_insert_object(to_string: usize) -> MethodProgram {
    // Keep receiver and offset below the virtual toString result or null marker.
    let ops = vec![
        Op::LoadReference(0),
        Op::LoadInt(1),
        Op::LoadReference(2),
        Op::NullBranch(true, 7),
        Op::LoadReference(2),
        Op::CallInstance(to_string),
        Op::Goto(8),
        Op::PushNull,
        Op::StringBuffer(Call::InsertString),
        Op::ReturnReference,
    ];
    method_with_body(Call::InsertObject, ops, 3)
}

fn build_method(call: Call) -> MethodProgram {
    let mut ops = vec![Op::LoadReference(0), Op::MonitorEnter, Op::LoadReference(0)];
    let mut local_slots = 1;
    for parameter in call.parameters() {
        ops.push(match parameter {
            ValueType::Reference(_) => Op::LoadReference(local_slots),
            ValueType::Int => Op::LoadInt(local_slots),
            ValueType::Long => Op::LoadLong(local_slots),
            ValueType::Float => Op::LoadFloat(local_slots),
            ValueType::Double => Op::LoadDouble(local_slots),
        });
        local_slots += parameter.local_slots();
    }
    ops.extend([
        Op::StringBuffer(call),
        Op::LoadReference(0),
        Op::MonitorExit,
        match call.return_type() {
            ReturnType::Reference(_) => Op::ReturnReference,
            ReturnType::Int => Op::ReturnInt,
            ReturnType::Void => Op::ReturnVoid,
            _ => unreachable!("StringBuffer wrapper return type"),
        },
    ]);
    method_with_body(call, ops, local_slots)
}

fn method_with_body(call: Call, ops: Vec<Op>, local_slots: usize) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let code_len = ops.len();
    MethodProgram {
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        code_len,
        max_stack: local_slots.max(2),
        max_locals: local_slots,
        parameters: call.parameters().to_vec(),
        return_type: call.return_type(),
        owner: ClassId::StringBuffer,
        access_flags: PUBLIC_SYNCHRONIZED,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(super) fn constructor_target(
    descriptor: &[u8],
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let constructor = CONSTRUCTORS
        .into_iter()
        .find(|constructor| constructor.descriptor() == descriptor)
        .ok_or_else(|| {
            error(
                pc,
                PrepareErrorKind::UnsupportedMethod("StringBuffer constructor outside subset"),
            )
        })?;
    if let Some(id) = methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::StringBuffer
                && method.constructor
                && method.descriptor == descriptor
        })
    }) {
        return Ok(id);
    }
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = methods.len();
    let mut method = bootstrap_super_constructor(ClassId::StringBuffer, 1);
    method.parameters = constructor.parameters().to_vec();
    method.max_locals = 1 + method.parameters.len();
    method.descriptor = descriptor.to_vec();
    method.instructions.insert(
        2,
        Instruction {
            pc: 4,
            op: Op::StringBufferInit(constructor),
        },
    );
    method.instructions[3].pc = 5;
    method.code_len = 6;
    methods.push(Some(method));
    Ok(id)
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| {
            matches!(
                instruction.op,
                Op::StringBuffer(_)
                    | Op::StringBufferInit(_)
                    | Op::StringInit(StringConstructor::Buffer)
            )
        })
}

fn primitive_units(call: Call, value: Value, scratch: &mut [u16; 65]) -> &[u16] {
    match (call, value) {
        (Call::AppendChar | Call::InsertChar, Value::Int(value)) => {
            scratch[0] = value as u16;
            &scratch[..1]
        }
        (Call::AppendBoolean | Call::InsertBoolean, Value::Int(value)) => {
            if value & 1 != 0 {
                TRUE_UNITS
            } else {
                FALSE_UNITS
            }
        }
        (Call::AppendInt | Call::InsertInt, Value::Int(value)) => {
            integral::decimal_units(scratch, i64::from(value))
        }
        (Call::AppendLong | Call::InsertLong, Value::Long(value)) => {
            integral::decimal_units(scratch, value)
        }
        (Call::AppendFloat | Call::InsertFloat, Value::Float(bits)) => {
            if let Ok(formatted) = double_text::format_float(bits) {
                let len = formatted.len().min(scratch.len());
                scratch[..len].copy_from_slice(&formatted[..len]);
                &scratch[..len]
            } else {
                &[]
            }
        }
        (Call::AppendDouble | Call::InsertDouble, Value::Double(bits)) => {
            if let Ok(formatted) = double_text::format(bits) {
                let len = formatted.len().min(scratch.len());
                scratch[..len].copy_from_slice(&formatted[..len]);
                &scratch[..len]
            } else {
                &[]
            }
        }
        _ => unreachable!("verified primitive StringBuffer argument"),
    }
}

fn string_units(objects: &[ObjectRecord], id: ObjectId) -> Option<&[u16]> {
    match heap_object(objects, id)? {
        ObjectRecord {
            class: ClassId::String,
            construction_complete: true,
            body: ObjectBody::String { value, .. },
            ..
        } => Some(value.as_units()),
        _ => None,
    }
}

fn char_array_units(objects: &[ObjectRecord], id: ObjectId) -> Option<&[u16]> {
    match heap_object(objects, id)? {
        ObjectRecord {
            class: ClassId::CharArray,
            construction_complete: true,
            body: ObjectBody::CharArray(units),
            ..
        } => Some(units),
        _ => None,
    }
}

fn char_array_range(
    offset: i32,
    length: i32,
    array_length: usize,
) -> Result<std::ops::Range<usize>, StringFault> {
    let offset = usize::try_from(offset)
        .map_err(|_| StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    let length = usize::try_from(length)
        .map_err(|_| StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    let end = offset
        .checked_add(length)
        .filter(|&end| end <= array_length)
        .ok_or(StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    Ok(offset..end)
}

fn get_chars_ranges(
    source_begin: i32,
    source_end: i32,
    destination_begin: i32,
    source_length: usize,
    destination_length: usize,
) -> Result<(std::ops::Range<usize>, std::ops::Range<usize>), StringFault> {
    let source_begin = usize::try_from(source_begin)
        .map_err(|_| StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    let source_end = usize::try_from(source_end)
        .map_err(|_| StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    let destination_begin = usize::try_from(destination_begin)
        .map_err(|_| StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    if source_begin > source_end || source_end > source_length {
        return Err(StringFault::Guest(ClassId::IndexOutOfBoundsException));
    }
    let destination_end = destination_begin
        .checked_add(source_end - source_begin)
        .filter(|&end| end <= destination_length)
        .ok_or(StringFault::Guest(ClassId::IndexOutOfBoundsException))?;
    Ok((source_begin..source_end, destination_begin..destination_end))
}

pub(super) fn allocation_need(
    program: &IntProgram,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> Option<gc::AllocationNeed> {
    match program.methods[frame.method].instructions[frame.position].op {
        Op::StringBufferInit(constructor) => Some(
            constructor
                .initial_contents(frame.locals.get(1).copied().flatten(), objects)
                .map(|(_, capacity)| gc::AllocationNeed::StringBuffer(capacity.saturating_mul(2)))
                .unwrap_or(gc::AllocationNeed::Object),
        ),
        Op::StringBuffer(call) => {
            let receiver_position = frame.stack.len() - call.parameters().len() - 1;
            let Some(Value::Object(receiver_id)) = frame.stack.get(receiver_position).copied()
            else {
                return Some(gc::AllocationNeed::Object);
            };
            let Some(object) = heap_object(objects, receiver_id) else {
                return Some(gc::AllocationNeed::Object);
            };
            let ObjectBody::StringBuffer(state) = &object.body else {
                return Some(gc::AllocationNeed::Object);
            };
            let added_length = match call {
                Call::AppendObject | Call::InsertObject => {
                    unreachable!("Object append/insert uses a guest wrapper")
                }
                Call::AppendString | Call::InsertString => {
                    if call == Call::InsertString
                        && state
                            .insertion_offset(frame.stack[receiver_position + 1])
                            .is_err()
                    {
                        return Some(gc::AllocationNeed::Object);
                    }
                    let argument = frame.stack.last().copied().unwrap_or(Value::Null);
                    match argument {
                        Value::Null => NULL_UNITS.len(),
                        Value::Object(id) => string_units(objects, id).map_or(0, <[u16]>::len),
                        _ => 0,
                    }
                }
                Call::AppendCharArray => {
                    let Value::Object(id) = frame.stack[receiver_position + 1] else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Some(units) = char_array_units(objects, id) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    units.len()
                }
                Call::AppendCharArrayRange => {
                    let Value::Object(id) = frame.stack[receiver_position + 1] else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Some(units) = char_array_units(objects, id) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let (Value::Int(offset), Value::Int(length)) = (
                        frame.stack[receiver_position + 2],
                        frame.stack[receiver_position + 3],
                    ) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    match char_array_range(offset, length, units.len()) {
                        Ok(range) => range.len(),
                        Err(_) => return Some(gc::AllocationNeed::Object),
                    }
                }
                Call::InsertCharArray => {
                    if state
                        .insertion_offset(frame.stack[receiver_position + 1])
                        .is_err()
                    {
                        return Some(gc::AllocationNeed::Object);
                    }
                    let Value::Object(id) = frame.stack[receiver_position + 2] else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Some(units) = char_array_units(objects, id) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    units.len()
                }
                Call::GetChars => {
                    let (Value::Int(source_begin), Value::Int(source_end)) = (
                        frame.stack[receiver_position + 1],
                        frame.stack[receiver_position + 2],
                    ) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Value::Object(destination_id) = frame.stack[receiver_position + 3] else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Value::Int(destination_begin) = frame.stack[receiver_position + 4] else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    let Some(destination) = char_array_units(objects, destination_id) else {
                        return Some(gc::AllocationNeed::Object);
                    };
                    if get_chars_ranges(
                        source_begin,
                        source_end,
                        destination_begin,
                        state.units.len(),
                        destination.len(),
                    )
                    .is_err()
                    {
                        return Some(gc::AllocationNeed::Object);
                    }
                    return None;
                }
                Call::ToString => {
                    return Some(gc::AllocationNeed::String(
                        state.units.len().saturating_mul(2),
                    ));
                }
                Call::Length | Call::Capacity | Call::Reverse => return None,
                Call::CharAt | Call::SetCharAt | Call::Delete | Call::DeleteCharAt => {
                    return state
                        .edit_range(call, &frame.stack[receiver_position + 1..])
                        .err()
                        .map(|_| gc::AllocationNeed::Object);
                }
                Call::EnsureCapacity | Call::SetLength => {
                    let Value::Int(minimum) = frame.stack[receiver_position + 1] else {
                        unreachable!("verified length or capacity argument");
                    };
                    if call == Call::SetLength && minimum < 0 {
                        return Some(gc::AllocationNeed::Object);
                    }
                    let minimum = minimum.max(0) as usize;
                    if minimum <= state.capacity {
                        return None;
                    }
                    return buffer_growth(state, state.capacity_for_length(minimum));
                }
                primitive @ (Call::InsertChar
                | Call::InsertBoolean
                | Call::InsertInt
                | Call::InsertLong
                | Call::InsertFloat
                | Call::InsertDouble) => {
                    if state
                        .insertion_offset(frame.stack[receiver_position + 1])
                        .is_err()
                    {
                        return Some(gc::AllocationNeed::Object);
                    }
                    primitive_units(primitive, frame.stack[receiver_position + 2], &mut [0; 65])
                        .len()
                }
                primitive @ (Call::AppendChar
                | Call::AppendBoolean
                | Call::AppendInt
                | Call::AppendLong
                | Call::AppendFloat
                | Call::AppendDouble) => {
                    primitive_units(primitive, frame.stack[receiver_position + 1], &mut [0; 65])
                        .len()
                }
            };
            buffer_growth(state, state.capacity_after_addition(added_length))
        }
        _ => None,
    }
}

fn buffer_growth(
    state: &State,
    capacity: Result<usize, ExecutionError>,
) -> Option<gc::AllocationNeed> {
    match capacity {
        Ok(capacity) if capacity == state.capacity => None,
        Ok(capacity) => Some(gc::AllocationNeed::StringBuffer(
            (capacity - state.capacity) * 2,
        )),
        Err(_) => Some(gc::AllocationNeed::StringBuffer(MAX_BUFFER_BYTES)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct State {
    pub(super) units: Vec<u16>,
    pub(super) capacity: usize,
}

impl State {
    pub(super) fn uninitialized() -> Self {
        Self {
            units: Vec::new(),
            capacity: 0,
        }
    }

    fn initialized(contents: &[u16], capacity: usize) -> Result<Self, ExecutionError> {
        let mut units = Vec::new();
        units
            .try_reserve_exact(capacity)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        units.extend_from_slice(contents);
        Ok(Self { units, capacity })
    }

    pub(super) fn from_checkpoint(
        units: Vec<u16>,
        capacity: usize,
    ) -> Result<Self, CheckpointError> {
        if capacity < units.len() || capacity > MAX_CAPACITY {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let mut units = units;
        units
            .try_reserve_exact(capacity - units.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        Ok(Self { units, capacity })
    }

    fn insertion_offset(&self, value: Value) -> Result<usize, StringFault> {
        let Value::Int(offset) = value else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        usize::try_from(offset)
            .ok()
            .filter(|&offset| offset <= self.units.len())
            .ok_or(StringFault::Guest(ClassId::StringIndexOutOfBoundsException))
    }

    fn edit_range(
        &self,
        call: Call,
        args: &[Value],
    ) -> Result<std::ops::Range<usize>, StringFault> {
        let start = self.insertion_offset(args[0])?;
        let end = if call == Call::Delete {
            let Value::Int(end) = args[1] else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            usize::try_from(end)
                .ok()
                .map(|end| end.min(self.units.len()))
        } else {
            (start < self.units.len()).then_some(start + 1)
        };
        end.filter(|&end| start <= end)
            .map(|end| start..end)
            .ok_or(StringFault::Guest(ClassId::StringIndexOutOfBoundsException))
    }

    fn capacity_after_addition(&self, added_length: usize) -> Result<usize, ExecutionError> {
        let required = self
            .units
            .len()
            .checked_add(added_length)
            .ok_or(ExecutionError::StringLimitExceeded)?;
        self.capacity_for_length(required)
    }

    fn capacity_for_length(&self, required: usize) -> Result<usize, ExecutionError> {
        if required <= self.capacity {
            return Ok(self.capacity);
        }
        let doubled = self
            .capacity
            .checked_mul(2)
            .and_then(|capacity| capacity.checked_add(2))
            .unwrap_or(usize::MAX);
        let capacity = required.max(doubled);
        if capacity > MAX_CAPACITY {
            return Err(ExecutionError::StringLimitExceeded);
        }
        Ok(capacity)
    }

    fn insert_with_capacity(
        &mut self,
        offset: usize,
        units: &[u16],
        capacity: usize,
    ) -> Result<(), ExecutionError> {
        let old_length = self.units.len();
        let new_length = old_length.saturating_add(units.len());
        if offset > old_length || capacity < new_length {
            return Err(ExecutionError::InvalidHeapState);
        }
        self.reserve_capacity(capacity)?;
        if offset == old_length {
            self.units.extend_from_slice(units);
        } else if !units.is_empty() {
            let end = offset + units.len();
            self.units.resize(new_length, 0);
            self.units.copy_within(offset..old_length, end);
            self.units[offset..end].copy_from_slice(units);
        }
        Ok(())
    }

    fn reserve_capacity(&mut self, capacity: usize) -> Result<(), ExecutionError> {
        if capacity < self.capacity || capacity > MAX_CAPACITY {
            return Err(ExecutionError::InvalidHeapState);
        }
        self.units
            .try_reserve_exact(capacity.saturating_sub(self.units.len()))
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.capacity = capacity;
        Ok(())
    }
}

impl IntMachine {
    pub(super) fn initialize_string_buffer(
        &mut self,
        current: usize,
        constructor: Constructor,
    ) -> Result<(), StringFault> {
        let receiver = self.frames[current]
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let argument = self.frames[current].locals.get(1).copied().flatten();
        let (units, capacity) = constructor.initial_contents(argument, &self.objects)?;
        self.string_buffer_budget(receiver, capacity)?;
        let initial = State::initialized(units, capacity)?;
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if object.class != ClassId::StringBuffer
            || object.construction_complete
            || !matches!(&object.body, ObjectBody::StringBuffer(state) if state.units.is_empty() && state.capacity == 0)
        {
            return Err(ExecutionError::InvalidConstructorState.into());
        }
        object.body = ObjectBody::StringBuffer(initial);
        self.string_buffer_bytes += capacity * 2;
        Ok(())
    }

    pub(super) fn string_buffer_state(&self, id: ObjectId) -> Result<&State, StringFault> {
        match heap_object(&self.objects, id) {
            Some(ObjectRecord {
                class: ClassId::StringBuffer,
                construction_complete: true,
                body: ObjectBody::StringBuffer(state),
                ..
            }) => Ok(state),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    fn string_buffer_budget(
        &self,
        receiver: ObjectId,
        capacity: usize,
    ) -> Result<(), ExecutionError> {
        let existing =
            heap_object(&self.objects, receiver).map_or(0, ObjectRecord::string_buffer_bytes);
        let requested = capacity
            .checked_mul(2)
            .ok_or(ExecutionError::StringLimitExceeded)?;
        self.string_buffer_bytes
            .saturating_sub(existing)
            .checked_add(requested)
            .filter(|total| *total <= MAX_BUFFER_BYTES)
            .map(|_| ())
            .ok_or(ExecutionError::StringLimitExceeded)
    }

    fn call_string_buffer(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Option<Value>, StringFault> {
        let Value::Object(receiver) = args[0] else {
            return Err(StringFault::Guest(ClassId::NullPointerException));
        };
        let state = self.string_buffer_state(receiver)?;
        match call {
            Call::CharAt | Call::SetCharAt | Call::Delete | Call::DeleteCharAt => {
                let range = state.edit_range(call, &args[1..])?;
                if call == Call::CharAt {
                    return Ok(Some(Value::Int(i32::from(state.units[range.start]))));
                }
                let object = heap_object_mut(&mut self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::StringBuffer(state) = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                if call == Call::SetCharAt {
                    let Value::Int(unit) = args[2] else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    state.units[range.start] = unit as u16;
                    Ok(None)
                } else {
                    drop(state.units.drain(range));
                    Ok(Some(Value::Object(receiver)))
                }
            }
            Call::AppendCharArray | Call::AppendCharArrayRange | Call::InsertCharArray => {
                let (offset, source_value) = match call {
                    Call::AppendCharArray => (state.units.len(), args[1]),
                    Call::AppendCharArrayRange => (state.units.len(), args[1]),
                    Call::InsertCharArray => (state.insertion_offset(args[1])?, args[2]),
                    _ => unreachable!("matched char-array transfer call"),
                };
                let Value::Object(source_id) = source_value else {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                };
                let source_units = char_array_units(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let source_range = if call == Call::AppendCharArrayRange {
                    let (Value::Int(source_offset), Value::Int(source_length)) = (args[2], args[3])
                    else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    char_array_range(source_offset, source_length, source_units.len())?
                } else {
                    0..source_units.len()
                };
                let old_capacity = state.capacity;
                let capacity = state.capacity_after_addition(source_range.len())?;
                if capacity > old_capacity {
                    self.string_buffer_budget(receiver, capacity)?;
                }
                let receiver_index = object_index(&self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let source_index = object_index(&self.objects, source_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if receiver_index == source_index {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                let (buffer, source) =
                    distinct_objects_mut(&mut self.objects, receiver_index, source_index);
                let ObjectBody::StringBuffer(state) = &mut buffer.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let ObjectBody::CharArray(units) = &source.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                state.insert_with_capacity(offset, &units[source_range], capacity)?;
                self.string_buffer_bytes += (capacity - old_capacity) * 2;
                Ok(Some(Value::Object(receiver)))
            }
            Call::GetChars => {
                let (Value::Int(source_begin), Value::Int(source_end)) = (args[1], args[2]) else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let Value::Object(destination_id) = args[3] else {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                };
                let Value::Int(destination_begin) = args[4] else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let destination_units = char_array_units(&self.objects, destination_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (source_range, destination_range) = get_chars_ranges(
                    source_begin,
                    source_end,
                    destination_begin,
                    state.units.len(),
                    destination_units.len(),
                )?;
                let receiver_index = object_index(&self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let destination_index = object_index(&self.objects, destination_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if receiver_index == destination_index {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                let (buffer, destination) =
                    distinct_objects_mut(&mut self.objects, receiver_index, destination_index);
                let ObjectBody::StringBuffer(state) = &buffer.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let ObjectBody::CharArray(destination) = &mut destination.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                destination[destination_range].copy_from_slice(&state.units[source_range]);
                Ok(None)
            }
            Call::AppendString | Call::InsertString => {
                let (offset, source) = if call == Call::InsertString {
                    (state.insertion_offset(args[1])?, args[2])
                } else {
                    (state.units.len(), args[1])
                };
                let added_length = match source {
                    Value::Null => NULL_UNITS.len(),
                    Value::Object(id) => self.string_value(Value::Object(id))?.as_units().len(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                let old_capacity = state.capacity;
                let capacity = state.capacity_after_addition(added_length)?;
                if capacity > old_capacity {
                    self.string_buffer_budget(receiver, capacity)?;
                }
                if let Value::Object(source_id) = source {
                    let receiver_index = object_index(&self.objects, receiver)
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    let source_index = object_index(&self.objects, source_id)
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    if receiver_index == source_index {
                        return Err(ExecutionError::InvalidHeapState.into());
                    }
                    let (buffer, source) =
                        distinct_objects_mut(&mut self.objects, receiver_index, source_index);
                    let ObjectBody::StringBuffer(state) = &mut buffer.body else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    let ObjectBody::String { value, .. } = &source.body else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    state.insert_with_capacity(offset, value.as_units(), capacity)?;
                } else {
                    let object = heap_object_mut(&mut self.objects, receiver)
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    let ObjectBody::StringBuffer(state) = &mut object.body else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    state.insert_with_capacity(offset, &NULL_UNITS, capacity)?;
                }
                self.string_buffer_bytes += (capacity - old_capacity) * 2;
                Ok(Some(Value::Object(receiver)))
            }
            Call::ToString => {
                let units = self.string_buffer_state(receiver)?.units.as_slice();
                self.string_budget(units.len().saturating_mul(2))?;
                let value = JavaString::from_units(units).map_err(StringFault::from)?;
                let string = self.allocate_string(value, false)?;
                Ok(Some(Value::Object(string)))
            }
            Call::AppendObject | Call::InsertObject => {
                unreachable!("Object append/insert uses a guest wrapper")
            }
            Call::Reverse => {
                let object = heap_object_mut(&mut self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::StringBuffer(state) = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                state.units.reverse();
                Ok(Some(Value::Object(receiver)))
            }
            Call::Length => Ok(Some(Value::Int(state.units.len() as i32))),
            Call::Capacity => Ok(Some(Value::Int(state.capacity as i32))),
            Call::EnsureCapacity | Call::SetLength => {
                let Value::Int(minimum) = args[1] else {
                    unreachable!("verified length or capacity argument");
                };
                if call == Call::SetLength && minimum < 0 {
                    return Err(StringFault::Guest(ClassId::IndexOutOfBoundsException));
                }
                let minimum = minimum.max(0) as usize;
                let old_capacity = state.capacity;
                let capacity = state.capacity_for_length(minimum)?;
                if capacity != old_capacity || call == Call::SetLength {
                    if capacity > old_capacity {
                        self.string_buffer_budget(receiver, capacity)?;
                    }
                    let ObjectBody::StringBuffer(state) =
                        &mut heap_object_mut(&mut self.objects, receiver)
                            .ok_or(ExecutionError::InvalidHeapState)?
                            .body
                    else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    state.reserve_capacity(capacity)?;
                    if call == Call::SetLength {
                        state.units.resize(minimum, 0);
                    }
                    self.string_buffer_bytes += (capacity - old_capacity) * 2;
                }
                Ok(None)
            }
            primitive @ (Call::AppendChar
            | Call::InsertChar
            | Call::InsertBoolean
            | Call::InsertInt
            | Call::InsertLong
            | Call::InsertFloat
            | Call::InsertDouble
            | Call::AppendBoolean
            | Call::AppendInt
            | Call::AppendLong
            | Call::AppendFloat
            | Call::AppendDouble) => {
                let (offset, value) = if matches!(
                    primitive,
                    Call::InsertChar
                        | Call::InsertBoolean
                        | Call::InsertInt
                        | Call::InsertLong
                        | Call::InsertFloat
                        | Call::InsertDouble
                ) {
                    (state.insertion_offset(args[1])?, args[2])
                } else {
                    (state.units.len(), args[1])
                };
                let mut scratch = [0; 65];
                let units = primitive_units(primitive, value, &mut scratch);
                let old_capacity = state.capacity;
                let capacity = state.capacity_after_addition(units.len())?;
                if capacity > old_capacity {
                    self.string_buffer_budget(receiver, capacity)?;
                }
                let object = heap_object_mut(&mut self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let ObjectBody::StringBuffer(state) = &mut object.body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                state.insert_with_capacity(offset, units, capacity)?;
                self.string_buffer_bytes += (capacity - old_capacity) * 2;
                Ok(Some(Value::Object(receiver)))
            }
        }
    }

    pub(super) fn step_string_buffer(
        &mut self,
        current: usize,
        call: Call,
        instruction_pc: usize,
        owns_monitor: bool,
        scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        let count = call.parameters().len() + 1;
        let start = self.frames[current].stack.len() - count;
        let mut args = [Value::Null; 5];
        args[..count].copy_from_slice(&self.frames[current].stack[start..]);
        let result = self.call_string_buffer(call, &args[..count]);
        let result = match result {
            Ok(value) => value,
            Err(fault) => {
                let method = &self.program.methods[self.frames[current].method];
                let acquired_receiver =
                    if wrapper_holds_monitor(method, self.frames[current].position) {
                        match args[0] {
                            Value::Object(id) => Some(id),
                            _ => None,
                        }
                    } else {
                        None
                    };
                let mut fault_owns_monitor = owns_monitor;
                if let (Some(receiver), Some(context)) = (acquired_receiver, scheduler) {
                    let Some(object_index) = object_index(&self.objects, receiver) else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    let Some(monitor) = context
                        .monitors
                        .get_mut(object_index)
                        .and_then(Option::as_mut)
                    else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if monitor.owner_thread != Some(context.thread_id) || monitor.reentry_count == 0
                    {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    }
                    if monitor.reentry_count > 1 {
                        monitor.reentry_count -= 1;
                    } else {
                        monitor.owner_thread = None;
                        monitor.reentry_count = 0;
                    }
                    fault_owns_monitor = context
                        .active_monitors
                        .iter()
                        .filter_map(|&index| context.monitors[index].as_ref())
                        .any(|monitor| monitor.owner_thread == Some(context.thread_id));
                }
                match fault {
                    StringFault::Guest(class) => {
                        return self.throw_implicit_exception(
                            class,
                            instruction_pc,
                            fault_owns_monitor,
                        )
                    }
                    StringFault::Host(reason) => {
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    }
                }
            }
        };
        let frame = &mut self.frames[current];
        frame.stack.truncate(start);
        if let Some(result) = result {
            frame.stack.push(result);
        }
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }
}
