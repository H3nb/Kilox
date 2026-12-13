// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 String bindings. UTF-16 values and canonical identities are VM state.

use crate::class_library::string::{JavaString, StringError};
use crate::execution::vm::{
    gc, heap_object, ClassId, ExecutionError, IntFrame, IntMachine, IntProgram, ObjectBody,
    ObjectRecord, Op, ThreadStack, Value,
};
#[cfg(test)]
use crate::execution::vm::{Instruction, PrepareErrorKind};

// Independent host payload budget, charged in UTF-16 bytes, including intern roots.
pub const MAX_STRING_BYTES: usize = 1024 * 1024;
pub const BUFFER_CLASS: &[u8] = b"java/lang/StringBuffer";
pub const BUFFER_CONSTRUCTOR: &[u8] = b"(Ljava/lang/StringBuffer;)V";
// Each supported constructor descriptor can add one deduplicated wrapper.
const OBJECT_VALUE_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;)Ljava/lang/String;";

mod binding;
mod charset;
mod dispatch;

#[allow(unused_imports)]
pub use binding::{
    constructor_target, enqueue_buffer_constructor, enqueue_object_value, is_object_value_method,
    literal, resolves_object_value, StringCall, StringConstructor,
};
#[derive(Debug)]
pub enum StringFault {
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

pub fn allocation_need(
    program: &IntProgram,
    stack: &ThreadStack,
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
            | StringConstructor::BytesCharset => stack.local(frame, 1).and_then(units).unwrap_or(0),
            // The synchronized snapshot has already allocated its payload.
            StringConstructor::Buffer => return gc::AllocationNeed::String(0),
            StringConstructor::CharsRange
            | StringConstructor::BytesRange
            | StringConstructor::BytesRangeCharset => match stack.local(frame, 3) {
                Some(Value::Int(n)) => usize::try_from(n).unwrap_or(0),
                _ => 0,
            },
        },
        Op::StringCall(call) => {
            let count = call.argument_count();
            let mut args = [Value::Null; 6];
            if stack
                .peek_logical_args_opt(frame, count, &mut args)
                .is_none()
            {
                return gc::AllocationNeed::Object;
            }
            let args = &args[..count];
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

#[cfg(test)]
mod tests;

impl IntMachine {
    pub fn allocate_ascii_string(&mut self, text: &[u8]) -> Result<Value, StringFault> {
        let mut units = Vec::new();
        units
            .try_reserve(text.len())
            .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
        units.extend(text.iter().copied().map(u16::from));
        let value = JavaString::from_owned_units(units)
            .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
        self.allocate_string(value, true).map(Value::Object)
    }
}
