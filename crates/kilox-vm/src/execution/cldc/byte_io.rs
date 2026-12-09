// SPDX-License-Identifier: GPL-3.0-only
//! OutputStream defaults and the bounded host diagnostics sink.

use super::{byte_input, standard_streams};
use crate::class_library::byte_array_output::BufferError;
use crate::execution::vm::{
    error, rebuild_instance_layouts, ClassEnvironment, ClassId, ExecutionError, FieldProgram,
    IntProgram, PrepareError, PrepareErrorKind, Value, ValueType,
};
#[cfg(test)]
use crate::execution::vm::{heap_object, ArrayKind, IntMachine, Op, Step};

mod binding;
mod dispatch;

pub(in crate::execution) use binding::{
    enqueue_builtin, ensure_fields, is_class, native_call, register_classes, uses, virtual_site,
};
pub(in crate::execution) use dispatch::allocation_need;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum IoCall {
    Input(byte_input::Call),
    PackageInput(byte_input::Call),
    WriteByte,
    WriteRange,
    Close,
    CheckRange,
}
impl IoCall {
    pub(in crate::execution) fn owner(self) -> ClassId {
        if let Self::Input(call) = self {
            return call.owner();
        }
        if matches!(self, Self::PackageInput(_)) {
            return ClassId::PackageInputStream;
        }
        if self == Self::CheckRange {
            ClassId::OutputStream
        } else {
            ClassId::StandardOutputSink
        }
    }
    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Input(call) | Self::PackageInput(call) => call.parameters(),
            Self::WriteByte => &[ValueType::Int],
            Self::WriteRange | Self::CheckRange => &[
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Int,
                ValueType::Int,
            ],
            _ => &[],
        }
    }
    pub(in crate::execution) fn result(self) -> Option<ValueType> {
        match self {
            Self::Input(call) | Self::PackageInput(call) => call.result(),
            _ => None,
        }
    }
}

pub(super) enum IoFault {
    Guest(ClassId),
    Host(ExecutionError),
}
impl From<ExecutionError> for IoFault {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}
impl From<BufferError> for IoFault {
    fn from(error: BufferError) -> Self {
        match error {
            BufferError::InvalidInitialCapacity => Self::Guest(ClassId::IllegalArgumentException),
            BufferError::IndexOutOfBounds => Self::Guest(ClassId::IndexOutOfBoundsException),
            BufferError::AllocationFailed => Self::Host(ExecutionError::AllocationFailed),
            BufferError::LimitExceeded => Self::Host(ExecutionError::ArrayLimitExceeded),
            BufferError::InvalidCount => Self::Host(ExecutionError::UnsupportedClassOperation),
        }
    }
}

fn stream_slots(program: &IntProgram) -> Result<(usize, usize), ExecutionError> {
    let fields = &program.fields;
    let slot = |name: &[u8]| {
        fields
            .iter()
            .find(|field| field.owner == ClassId::StandardOutputSink && field.name == name)
            .map(|field| field.slot)
            .ok_or(ExecutionError::InvalidHeapState)
    };
    Ok((slot(b"buf")?, slot(b"count")?))
}

fn closed_slot(environment: &ClassEnvironment) -> Option<usize> {
    let layout = &environment
        .class(ClassId::StandardOutputSink)?
        .instance_layout;
    (layout.len() == 3).then_some(2)
}

fn ensure_closed_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if closed_slot(environment).is_some() {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let field = fields.len();
    fields.push(FieldProgram {
        owner: ClassId::StandardOutputSink,
        name: b"closed".to_vec(),
        descriptor: b"Z".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 2,
    });
    // This VM-owned bit is present only in programs that link byte-array close.
    let class = environment
        .class_mut(ClassId::StandardOutputSink)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    class.instance_layout.push(field);
    class.instance_field_count += 1;
    rebuild_instance_layouts(environment, fields)
}

pub(in crate::execution) fn integer(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("validated integer argument")
    };
    value
}

#[cfg(test)]
mod tests;
