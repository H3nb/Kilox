// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::cldc::{double_text, legacy_charset, strings};
use crate::execution::vm::{
    out_of_memory, ClassId, ExecutionError, IntMachine, NativeFault, SessionServiceHandler, Value,
};

use super::NativeId;

pub fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    match id {
        NativeId::RuntimeTotalMemory => {
            Ok(Some(Value::Long(out_of_memory::heap_memory(machine).0)))
        }
        NativeId::RuntimeFreeMemory => Ok(Some(Value::Long(out_of_memory::heap_memory(machine).1))),
        NativeId::ByteArrayOutputClosed => Err(NativeFault::Guest(ClassId::IoException)),
        NativeId::ByteArrayOutputCapacity => {
            use crate::class_library::byte_array_output::MAX_BUFFER_BYTES;
            let locals = &machine.frames[frame_index].locals;
            let [Some(Value::Int(current)), Some(Value::Long(required)), ..] = locals.as_slice()
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let limit = MAX_BUFFER_BYTES as i64;
            if *required > limit {
                return Err(ExecutionError::ArrayLimitExceeded.into());
            }
            let capacity = (i64::from(*current) * 2).min(limit).max(*required);
            Ok(Some(Value::Int(capacity as i32)))
        }
        NativeId::ResolveInputStreamEncoding | NativeId::ResolveLegacyEncoding => {
            let enc = machine.frames[frame_index]
                .locals
                .first()
                .copied()
                .flatten()
                .unwrap_or(Value::Null);
            if enc == Value::Null {
                return Err(NativeFault::Guest(ClassId::NullPointerException));
            }
            let text = machine.string_value(enc).map_err(|error| match error {
                strings::StringFault::Guest(class) => NativeFault::Guest(class),
                strings::StringFault::Host(reason) => NativeFault::Host(reason),
            })?;
            let units = text.as_units();
            let value = if id == NativeId::ResolveInputStreamEncoding {
                legacy_charset::reader_encoding_code(units)
            } else {
                legacy_charset::code(units).unwrap_or(-1)
            };
            Ok(Some(Value::Int(value)))
        }
        NativeId::DecodeLegacyStep | NativeId::EncodeLegacyChar => {
            let locals = &machine.frames[frame_index].locals;
            let [Some(Value::Int(code)), Some(Value::Int(value)), ..] = locals.as_slice() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if id == NativeId::EncodeLegacyChar {
                let encoding =
                    legacy_charset::encoding(*code).ok_or(ExecutionError::InvalidHeapState)?;
                return Ok(Some(Value::Int(legacy_charset::encode_char(
                    *value as u16,
                    encoding,
                ))));
            }
            let Some(Some(Value::Int(next))) = locals.get(2) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let result = legacy_charset::reader_step(*code, *value, *next)
                .ok_or(ExecutionError::InvalidHeapState)?;
            Ok(Some(Value::Long(result)))
        }
        NativeId::FloatParse => {
            let input = machine.frames[frame_index].locals[0].unwrap_or(Value::Null);
            let text = machine.string_value(input).map_err(|error| match error {
                strings::StringFault::Guest(class) => NativeFault::Guest(class),
                strings::StringFault::Host(reason) => NativeFault::Host(reason),
            })?;
            let bits = double_text::parse_float(text.as_units())?
                .ok_or(NativeFault::Guest(ClassId::NumberFormatException))?;
            Ok(Some(Value::Float(bits)))
        }
        NativeId::Profile(index) => {
            let bindings = machine
                .program
                .class_environment
                .profile_factory
                .native_bindings()
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            (bindings.dispatch)(index, machine, frame_index, services)
        }
    }
}
