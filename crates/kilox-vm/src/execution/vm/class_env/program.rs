// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

pub(in crate::execution) type ReferenceMethodShape =
    (Vec<ValueType>, ReturnType, Vec<Option<ClassId>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ValueType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
}

impl ValueType {
    pub(in crate::execution) fn local_slots(self) -> usize {
        if matches!(self, Self::Long | Self::Double) {
            2
        } else {
            1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum VerificationValue {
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
    pub(in crate::execution) fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ReturnType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct Instruction {
    pub(in crate::execution) pc: usize,
    pub(in crate::execution) op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct ExceptionHandlerProgram {
    pub(in crate::execution) start_pc: usize,
    pub(in crate::execution) end_pc: usize,
    pub(in crate::execution) handler_index: usize,
    pub(in crate::execution) catch_class: Option<ClassId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MethodProgram {
    pub(in crate::execution) instructions: Vec<Instruction>,
    pub(in crate::execution) code_len: usize,
    pub(in crate::execution) max_stack: usize,
    pub(in crate::execution) max_locals: usize,
    pub(in crate::execution) parameters: Vec<ValueType>,
    pub(in crate::execution) return_type: ReturnType,
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) is_static: bool,
    pub(in crate::execution) constructor: bool,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) exception_handlers: Vec<ExceptionHandlerProgram>,
    pub(in crate::execution) native_hook: Option<HostOperation>,
    pub(in crate::execution) switches: Vec<SwitchProgram>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum CallKind {
    Virtual,
    Interface,
    Special,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct CallSiteProgram {
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) kind: CallKind,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) parameters: Vec<ValueType>,
    pub(in crate::execution) return_type: ReturnType,
    pub(in crate::execution) targets: Vec<(ClassId, usize)>,
}

impl CallSiteProgram {
    pub(in crate::execution) fn target_for(&self, receiver: ClassId) -> Option<usize> {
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
pub(in crate::execution) struct FieldProgram {
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) value_type: ValueType,
    pub(in crate::execution) constant_value: Option<FieldConstantValue>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) is_static: bool,
    pub(in crate::execution) slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum FieldConstantValue {
    Primitive(Value),
    StringLiteral(usize),
}

impl FieldProgram {
    pub(in crate::execution) fn initial_value(&self) -> Value {
        match self.constant_value {
            Some(FieldConstantValue::Primitive(value)) => self.normalize_store_value(value),
            Some(FieldConstantValue::StringLiteral(_)) | None => default_value(self.value_type),
        }
    }

    pub(in crate::execution) fn normalize_store_value(&self, value: Value) -> Value {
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
    pub(in crate::execution) methods: Vec<MethodProgram>,
    pub(in crate::execution) entry: usize,
    pub(in crate::execution) entries: Vec<usize>,
    pub(in crate::execution) fields: Vec<FieldProgram>,
    pub(in crate::execution) call_sites: Vec<CallSiteProgram>,
    pub(in crate::execution) class_environment: ClassEnvironment,
    pub(in crate::execution) string_literals: Vec<JavaString>,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::execution) struct FrameShape {
    pub(in crate::execution) stack: Vec<VerificationValue>,
    pub(in crate::execution) locals: Vec<Option<VerificationValue>>,
    pub(in crate::execution) constructor_super_initialized: bool,
}

#[derive(Clone, Copy)]
pub(in crate::execution) struct OpcodeAdmission {
    pub(in crate::execution) calls: bool,
    pub(in crate::execution) references: bool,
    pub(in crate::execution) monitors: bool,
    pub(in crate::execution) large_methods: bool,
}

pub(in crate::execution) fn error(pc: usize, kind: PrepareErrorKind) -> PrepareError {
    PrepareError { pc, kind }
}

pub(in crate::execution) fn parameter_local_slots(
    parameters: &[ValueType],
    has_receiver: bool,
) -> usize {
    parameters
        .iter()
        .map(|parameter| parameter.local_slots())
        .sum::<usize>()
        + usize::from(has_receiver)
}

pub(in crate::execution) fn verification_stack_words(stack: &[VerificationValue]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub(in crate::execution) fn runtime_stack_words(stack: &[Value]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub(in crate::execution) fn stack_group_start<T>(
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

pub(in crate::execution) fn apply_stack_operation<T: Copy>(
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

pub(in crate::execution) fn operand(
    bytes: &[u8],
    at: usize,
    offset: usize,
) -> Result<u8, PrepareError> {
    bytes
        .get(offset)
        .copied()
        .ok_or_else(|| error(at, PrepareErrorKind::TruncatedOperand))
}

pub(in crate::execution) fn branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let hi = operand(bytes, at, at + 1)?;
    let lo = operand(bytes, at, at + 2)?;
    let offset = i16::from_be_bytes([hi, lo]) as i32;
    let target = at as i32 + offset;
    if target < 0 || target >= bytes.len() as i32 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}
