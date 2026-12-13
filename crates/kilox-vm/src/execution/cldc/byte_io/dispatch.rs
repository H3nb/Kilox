// SPDX-License-Identifier: GPL-3.0-only
use super::binding::native_call;
use super::standard_streams;
use super::{closed_slot, integer, stream_slots, IoCall, IoFault};
use crate::class_library::byte_array_output::{self as buffer, BufferError, BufferWrite};
use crate::execution::vm::{
    decode_int_field, decode_ref_field, decode_ref_value, encode_int_field, encode_ref_field, gc,
    heap_object, heap_object_mut, parameter_local_slots, ArrayKind, ClassId, ExecutionError,
    IntFrame, IntMachine, IntProgram, MachineOutcome, ObjectBody, ObjectId, ObjectRecord, Op, Step,
    ThreadStack, Value,
};

impl IntMachine {
    pub(crate) fn stream_fields(&self, id: ObjectId) -> Result<(Value, i32), IoFault> {
        let (buf, count) = stream_slots(&self.program)?;
        let object = heap_object(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_class_assignable(object.class, ClassId::StandardOutputSink)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let fields = object
            .instance_fields()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let count = decode_int_field(fields[count]);
        Ok((decode_ref_value(fields[buf]), count))
    }

    pub fn commit_stream(
        &mut self,
        receiver: ObjectId,
        buffer: Option<ObjectId>,
        count: i32,
    ) -> Result<(), ExecutionError> {
        let (buf_slot, count_slot) = stream_slots(&self.program)?;
        let fields = heap_object_mut(&mut self.objects, receiver)
            .and_then(ObjectRecord::instance_fields_mut)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if let Some(buffer) = buffer {
            fields[buf_slot] = encode_ref_field(Some(buffer));
        }
        fields[count_slot] = encode_int_field(count);
        Ok(())
    }

    pub(super) fn byte_array_reference(&self, value: Value) -> Result<ObjectId, IoFault> {
        match value {
            Value::Null => Err(IoFault::Guest(ClassId::NullPointerException)),
            Value::Object(id) if self.byte_array(id).is_some() => Ok(id),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    pub(crate) fn byte_array_range(
        &self,
        array: Value,
        offset: i32,
        length: i32,
    ) -> Result<(ObjectId, i32, i32), IoFault> {
        let id = self.byte_array_reference(array)?;
        let size = self
            .byte_array(id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .len();
        if offset < 0
            || length < 0
            || offset as usize > size
            || length as usize > size - offset as usize
        {
            return Err(IoFault::Guest(ClassId::IndexOutOfBoundsException));
        }
        Ok((id, offset, length))
    }

    pub(super) fn call_byte_io(
        &mut self,
        call: IoCall,
        args: &[Value],
    ) -> Result<Option<Value>, IoFault> {
        if let IoCall::Input(call) = call {
            return self.call_byte_input(call, args);
        }
        if let IoCall::PackageInput(call) = call {
            return self.call_package_input(call, args);
        }
        let receiver = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(IoFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        // Source validation precedes storage inspection. No destination mutation
        // occurs until all ranges, budgets, identities and field slots are ready.
        let range = if matches!(call, IoCall::WriteRange | IoCall::CheckRange) {
            Some(self.byte_array_range(args[1], integer(args[2]), integer(args[3]))?)
        } else {
            None
        };
        if call == IoCall::CheckRange {
            return Ok(None);
        }
        let (storage, count) = self.stream_fields(receiver)?;
        if let Some(slot) = closed_slot(&self.program.class_environment) {
            let fields = heap_object_mut(&mut self.objects, receiver)
                .and_then(ObjectRecord::instance_fields_mut)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let closed = fields
                .get_mut(slot)
                .ok_or(ExecutionError::InvalidHeapState)?;
            if call == IoCall::Close {
                *closed = encode_int_field(1);
                return Ok(None);
            }
            if matches!(call, IoCall::WriteByte | IoCall::WriteRange)
                && decode_int_field(*closed) == 1
            {
                return Err(IoFault::Guest(ClassId::IoException));
            }
        } else if call == IoCall::Close {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        let Value::Object(buffer_id) = storage else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let current_buffer = self
            .byte_array(buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        buffer::size(current_buffer, count)?;
        let additional = range.map_or(1, |(_, _, length)| length as usize);
        let old_length = current_buffer.len();
        let mut effective_count = count;
        {
            let cap = standard_streams::MAX_STANDARD_SINK_BYTES;
            if (count as usize).saturating_add(additional) > cap {
                effective_count = 0;
            }
            match buffer::required_buffer_length(old_length, effective_count, additional) {
                Ok(required)
                    if required <= cap
                        && (required == old_length
                            || self
                                .array_allocation_budget(ArrayKind::Byte, required)
                                .is_ok()) => {}
                Ok(_) | Err(BufferError::LimitExceeded) => {
                    self.wrap_standard_sink_write(receiver, buffer_id, old_length, range, args[1])?;
                    return Ok(None);
                }
                Err(other) => return Err(other.into()),
            }
        }
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let write = if let Some((source, offset, length)) = range {
            if source == buffer_id {
                let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                    unreachable!()
                };
                buffer::write_buffer_range(values, effective_count, offset, length)?
            } else {
                let source = self
                    .objects
                    .iter()
                    .position(|object| object.id == source)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (before, after) = self.objects.split_at_mut(destination.max(source));
                let (destination, source) = if destination < source {
                    (&mut before[destination], &after[0])
                } else {
                    (&mut after[0], &before[source])
                };
                let (ObjectBody::ByteArray(destination), ObjectBody::ByteArray(source)) =
                    (&mut destination.body, &source.body)
                else {
                    unreachable!()
                };
                buffer::write_bytes(destination, effective_count, source, offset, length)?
            }
        } else {
            let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                unreachable!()
            };
            buffer::write_byte(values, effective_count, integer(args[1]))?
        };
        match write {
            BufferWrite::InPlace { count } => self.commit_stream(receiver, None, count)?,
            BufferWrite::Replacement { buffer, count } => {
                let id = self.install_byte_array(buffer)?;
                self.commit_stream(receiver, Some(id), count)?;
            }
        }
        Ok(None)
    }

    fn wrap_standard_sink_write(
        &mut self,
        receiver: ObjectId,
        buffer_id: ObjectId,
        old_length: usize,
        range: Option<(ObjectId, i32, i32)>,
        byte_arg: Value,
    ) -> Result<(), ExecutionError> {
        let tail = range
            .map_or(1, |(_, _, length)| length as usize)
            .min(old_length);
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if let Some((source, offset, length)) = range {
            let src_start = offset as usize + length as usize - tail;
            if source == buffer_id {
                let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                    unreachable!()
                };
                values.copy_within(src_start..src_start + tail, 0);
            } else {
                let source_pos = self
                    .objects
                    .iter()
                    .position(|object| object.id == source)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (before, after) = self.objects.split_at_mut(destination.max(source_pos));
                let (dst_obj, src_obj) = if destination < source_pos {
                    (&mut before[destination], &after[0])
                } else {
                    (&mut after[0], &before[source_pos])
                };
                let (ObjectBody::ByteArray(dst), ObjectBody::ByteArray(src)) =
                    (&mut dst_obj.body, &src_obj.body)
                else {
                    unreachable!()
                };
                dst[..tail].copy_from_slice(&src[src_start..src_start + tail]);
            }
        } else if tail > 0 {
            let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                unreachable!()
            };
            values[0] = integer(byte_arg) as i8;
        }
        self.commit_stream(receiver, None, tail as i32)
    }

    pub fn step_byte_io(
        &mut self,
        current: usize,
        call: IoCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let count = call.parameters().len() + 1;
        let mut args = [Value::Null; 4];
        let start = match self.frame_stack_args(current, count, &mut args) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        match self.call_byte_io(call, &args[..count]) {
            Ok(value) => {
                if let Err(reason) = self.finish_stack_call(current, start, value) {
                    return self.fail_step(reason);
                }
                Step::Advanced { next_pc: self.pc() }
            }
            Err(IoFault::Guest(class)) => self.throw_implicit_exception(class, pc, owns_monitor),
            Err(IoFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}

pub fn allocation_need(
    program: &IntProgram,
    stack: &ThreadStack,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let operation = program.methods[frame.method].instructions[frame.position].op;
    let call = match operation {
        Op::ByteIo(call) => call,
        Op::CallInstance(site) => {
            let site = &program.call_sites[site];
            let arg_slots = parameter_local_slots(&site.parameters, true);
            let Some(start) = frame
                .sp
                .checked_sub(arg_slots)
                .filter(|&s| s >= frame.stack_base)
            else {
                return gc::AllocationNeed::Object;
            };
            let Some(Value::Object(id)) = stack.read_slot(start) else {
                return gc::AllocationNeed::Object;
            };
            let Some(object) = heap_object(objects, id) else {
                return gc::AllocationNeed::Object;
            };
            let Some(target) = site.target_for(object.class) else {
                return gc::AllocationNeed::Object;
            };
            let Some(call) = program.methods.get(target).and_then(native_call) else {
                return gc::AllocationNeed::Object;
            };
            call
        }
        _ => return gc::AllocationNeed::Object,
    };
    if matches!(call, IoCall::Input(_) | IoCall::PackageInput(_)) {
        return gc::AllocationNeed::Object;
    }
    let count = call.parameters().len() + 1;
    let mut args = [Value::Null; 4];
    if stack
        .peek_logical_args_opt(frame, count, &mut args)
        .is_none()
    {
        return gc::AllocationNeed::Object;
    }
    let Value::Object(id) = args[0] else {
        return gc::AllocationNeed::Object;
    };
    let Some(fields) = heap_object(objects, id).and_then(ObjectRecord::instance_fields) else {
        return gc::AllocationNeed::Object;
    };
    let Ok((buf_slot, count_slot)) = stream_slots(program) else {
        return gc::AllocationNeed::Object;
    };
    let (Some(buf), Some(count)) = (
        fields.get(buf_slot).copied().and_then(decode_ref_field),
        fields.get(count_slot).copied().map(decode_int_field),
    ) else {
        return gc::AllocationNeed::Object;
    };
    let Some(object) = heap_object(objects, buf) else {
        return gc::AllocationNeed::Object;
    };
    let Some(size) = object.array_len() else {
        return gc::AllocationNeed::Object;
    };
    if count < 0 || count as usize > size {
        return gc::AllocationNeed::Object;
    }
    let needed = match call {
        IoCall::WriteByte => buffer::required_buffer_length(size, count, 1)
            .ok()
            .filter(|n| *n != size)
            .unwrap_or(0),
        IoCall::WriteRange => Some(integer(args[3]))
            .filter(|n| *n >= 0)
            .and_then(|n| buffer::required_buffer_length(size, count, n as usize).ok())
            .filter(|n| *n != size)
            .unwrap_or(0),
        _ => return gc::AllocationNeed::Object,
    };
    gc::AllocationNeed::Array(needed)
}
