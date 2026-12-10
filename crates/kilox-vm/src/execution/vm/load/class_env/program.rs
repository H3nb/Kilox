// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

pub type ReferenceMethodShape = (Vec<ValueType>, ReturnType, Vec<Option<ClassId>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
}

impl ValueType {
    pub fn local_slots(self) -> usize {
        if matches!(self, Self::Long | Self::Double) {
            2
        } else {
            1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationValue {
    Int,
    Long,
    Float,
    Double,
    WideTail,
    Reference(ClassId),
    Null,
    Uninitialized { site: usize, class: ClassId },
    UninitializedThis(ClassId),
}

impl VerificationValue {
    pub fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    pub pc: usize,
    pub op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExceptionHandlerProgram {
    pub start_pc: usize,
    pub end_pc: usize,
    pub handler_index: usize,
    pub catch_class: Option<ClassId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodProgram {
    pub instructions: Vec<Instruction>,
    pub code_len: usize,
    pub max_stack: usize,
    pub max_locals: usize,
    pub parameters: Vec<ValueType>,
    pub return_type: ReturnType,
    pub owner: ClassId,
    pub access_flags: u16,
    pub is_static: bool,
    pub constructor: bool,
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub exception_handlers: Vec<ExceptionHandlerProgram>,
    pub native_hook: Option<HostOperation>,
    pub switches: Vec<SwitchProgram>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    Virtual,
    Interface,
    Special,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSiteProgram {
    pub owner: ClassId,
    pub kind: CallKind,
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub parameters: Vec<ValueType>,
    pub return_type: ReturnType,
    pub targets: Vec<(ClassId, usize)>,
}

impl CallSiteProgram {
    pub fn target_for(&self, receiver: ClassId) -> Option<usize> {
        match self.kind {
            CallKind::Special => self.targets.first().map(|(_, target)| *target),
            CallKind::Virtual | CallKind::Interface => self
                .targets
                .iter()
                .find(|(class, _)| *class == receiver)
                .map(|(_, target)| *target),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProgram {
    pub owner: ClassId,
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub value_type: ValueType,
    pub constant_value: Option<FieldConstantValue>,
    pub access_flags: u16,
    pub is_static: bool,
    pub slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldConstantValue {
    Primitive(Value),
    StringLiteral(usize),
}

impl FieldProgram {
    pub fn initial_value(&self) -> Value {
        match self.constant_value {
            Some(FieldConstantValue::Primitive(value)) => self.normalize_store_value(value),
            Some(FieldConstantValue::StringLiteral(_)) | None => default_value(self.value_type),
        }
    }

    pub fn normalize_store_value(&self, value: Value) -> Value {
        match (self.descriptor.as_slice(), value) {
            (b"Z", Value::Int(raw)) => Value::Int(raw & 1),
            (b"B", Value::Int(raw)) => Value::Int(i32::from(raw as i8)),
            (b"C", Value::Int(raw)) => Value::Int(i32::from(raw as u16)),
            (b"S", Value::Int(raw)) => Value::Int(i32::from(raw as i16)),
            _ => value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntProgram {
    pub methods: Vec<MethodProgram>,
    pub entry: usize,
    pub entries: Vec<usize>,
    pub fields: Vec<FieldProgram>,
    pub call_sites: Vec<CallSiteProgram>,
    pub class_environment: ClassEnvironment,
    pub string_literals: Vec<JavaString>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FrameShape {
    pub stack: Vec<VerificationValue>,
    pub locals: Vec<Option<VerificationValue>>,
    pub constructor_super_initialized: bool,
}

#[derive(Clone, Copy)]
pub struct OpcodeAdmission {
    pub calls: bool,
    pub references: bool,
    pub monitors: bool,
    pub large_methods: bool,
}

pub fn error(pc: usize, kind: PrepareErrorKind) -> PrepareError {
    PrepareError { pc, kind }
}

pub fn parameter_local_slots(parameters: &[ValueType], has_receiver: bool) -> usize {
    parameters
        .iter()
        .map(|parameter| parameter.local_slots())
        .sum::<usize>()
        + usize::from(has_receiver)
}

pub fn verification_stack_words(stack: &[VerificationValue]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub fn runtime_stack_words(stack: &[Value]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub fn stack_group_start<T>(
    stack: &[T],
    mut words: u8,
    is_wide: impl Fn(&T) -> bool,
) -> Result<usize, PrepareErrorKind> {
    let mut start = stack.len();
    while words != 0 {
        start = start
            .checked_sub(1)
            .ok_or(PrepareErrorKind::StackUnderflow)?;
        let width = 1 + u8::from(is_wide(&stack[start]));
        words = words
            .checked_sub(width)
            .ok_or(PrepareErrorKind::TypeMismatch)?;
    }
    Ok(start)
}

pub fn apply_stack_operation<T: Copy>(
    op: Op,
    stack: &mut Vec<T>,
    is_wide: impl Fn(&T) -> bool,
) -> Result<(), PrepareErrorKind> {
    // JVM stack instructions address one- or two-word groups. A group boundary
    // may fall between values but may never split a long or double.
    let (words, beneath) = match op {
        Op::Pop | Op::Duplicate => (1, 0),
        Op::Pop2 | Op::Duplicate2 => (2, 0),
        Op::DuplicateUnder { words, beneath } => (words, beneath),
        Op::Swap => (1, 1),
        _ => unreachable!("typed stack operation"),
    };
    let top = stack_group_start(stack, words, &is_wide)?;
    let base = stack_group_start(&stack[..top], beneath, is_wide)?;
    match op {
        Op::Pop | Op::Pop2 => stack.truncate(top),
        Op::Swap => stack.swap(base, top),
        _ => {
            let copied = stack.len() - top;
            stack.extend_from_within(top..);
            if base != top {
                stack[base..].rotate_right(copied);
            }
        }
    }
    Ok(())
}

pub fn operand(bytes: &[u8], at: usize, offset: usize) -> Result<u8, PrepareError> {
    bytes
        .get(offset)
        .copied()
        .ok_or_else(|| error(at, PrepareErrorKind::TruncatedOperand))
}

pub fn branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let hi = operand(bytes, at, at + 1)?;
    let lo = operand(bytes, at, at + 2)?;
    let offset = i16::from_be_bytes([hi, lo]) as i32;
    let target = at as i32 + offset;
    if target < 0 || target >= bytes.len() as i32 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}
