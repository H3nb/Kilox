// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    pub(super) fn try_step_object_and_array_op(
        &mut self,
        current: usize,
        method_id: usize,
        instruction: &Instruction,
        owns_monitor: bool,
    ) -> Result<Option<Step>, ExecutionError> {
        if let Op::GetField(field_id, symbolic_owner) | Op::PutField(field_id, symbolic_owner) =
            instruction.op
        {
            let is_put = matches!(instruction.op, Op::PutField(..));
            let field = &self.program.fields[field_id];
            let val_slots = if is_put {
                field.value_type.local_slots()
            } else {
                0
            };
            let receiver_index = self.frames[current]
                .sp
                .checked_sub(1 + val_slots)
                .filter(|&s| s >= self.frames[current].stack_base)
                .ok_or(ExecutionError::InternalInvariant("verified field receiver"))?;
            let receiver_value = self
                .thread_stack
                .read_slot(receiver_index)
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            if receiver_value == Value::Null {
                return Ok(Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                )));
            }
            let (receiver_id, allow_uninitialized_this) = match receiver_value {
                Value::Object(id) => (id, false),
                Value::UninitializedObject(id)
                    if is_put
                        && self.program.methods[method_id].constructor
                        && self.frames[current].invocation_receiver == Some(id) =>
                {
                    (id, true)
                }
                _ => {
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
            };
            let Some(object_idx) = object_index(&self.objects, receiver_id) else {
                return Err(ExecutionError::UnsupportedClassOperation);
            };
            let object_class = self.objects[object_idx].class;
            // JVMS §4.10.1.9: before super.<init> returns, a constructor may write
            // instance fields declared by its own class even when constructing a subclass.
            if allow_uninitialized_this && field.owner != self.program.methods[method_id].owner {
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            let valid_receiver = self
                .program
                .class_environment
                .is_assignable(object_class, symbolic_owner)
                && protected_field_receiver(
                    &self.program.class_environment,
                    field,
                    self.program.methods[method_id].owner,
                    object_class,
                );
            if !valid_receiver {
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            if is_put {
                let value = self
                    .frame_stack_peek(current)
                    .ok_or(ExecutionError::InternalInvariant("verified field value"))?;
                if !runtime_value_assignable(
                    value,
                    field.value_type,
                    &self.program.class_environment,
                    &self.objects,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
                let slot = field.slot;
                let value_type = field.value_type;
                let normalized = field.normalize_store_value(value);
                let encoded = encode_field_value(value_type, normalized)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let previous_raw = {
                    let Some(fields) = self.profile_instance_fields_mut(receiver_id) else {
                        return Err(ExecutionError::UnsupportedClassOperation);
                    };
                    let cell = &mut fields[slot];
                    let previous = *cell;
                    *cell = encoded;
                    previous
                };
                if self.incomplete_clean
                    && self.incomplete_scan_from < self.next_object_id
                    && matches!(value_type, ValueType::Reference(_))
                    && previous_raw != 0
                    && heap_object(&self.objects, ObjectId(previous_raw))
                        .is_some_and(|object| !object.construction_complete)
                {
                    self.incomplete_clean = false;
                }
                self.finish_stack_call(current, receiver_index, None)?;
            } else {
                let slot = field.slot;
                let value_type = field.value_type;
                let Some(raw) = self
                    .profile_instance_fields(receiver_id)
                    .map(|fields| fields[slot])
                else {
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                self.finish_stack_call(
                    current,
                    receiver_index,
                    Some(decode_field_value(value_type, raw)),
                )?;
            }
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        if let Op::PutStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            let value = self
                .frame_stack_peek(current)
                .ok_or(ExecutionError::InternalInvariant("verified static value"))?;
            if !runtime_value_assignable(
                value,
                field.value_type,
                &self.program.class_environment,
                &self.objects,
            ) {
                return Err(ExecutionError::UnsupportedClassOperation);
            }
        }
        if instruction.op == Op::ArrayCopy {
            let mut operands = [Value::Null; 5];
            let start = self.frame_stack_args(current, 5, &mut operands)?;
            let (Value::Int(source_offset), Value::Int(destination_offset), Value::Int(length)) =
                (operands[1], operands[3], operands[4])
            else {
                unreachable!("verified arraycopy integer arguments")
            };
            match self.copy_array(
                operands[0],
                source_offset,
                operands[2],
                destination_offset,
                length,
            ) {
                Ok(()) => {}
                Err(NativeFault::Guest(class)) => {
                    return Ok(Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    )))
                }
                Err(NativeFault::Host(error)) => return Err(error),
            }
            self.finish_stack_call(current, start, None)?;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        let zero_divisor = match instruction.op {
            Op::Divide | Op::Remainder => self.frame_stack_peek(current) == Some(Value::Int(0)),
            Op::DivideLong | Op::RemainderLong => {
                self.frame_stack_peek(current) == Some(Value::Long(0))
            }
            _ => false,
        };
        if zero_divisor {
            return Ok(Some(self.throw_implicit_exception(
                ClassId::ArithmeticException,
                instruction.pc,
                owns_monitor,
            )));
        }
        if matches!(
            instruction.op,
            Op::InstanceOfMissing | Op::CheckCast(_) | Op::InstanceOf(_)
        ) {
            return Ok(Some(self.step_type_check(
                current,
                instruction.op,
                instruction.pc,
                owns_monitor,
            )));
        }
        if let Op::NewMultiArray { class, dimensions } = instruction.op {
            let dimensions = usize::from(dimensions);
            match self.allocate_multi_array(current, class, dimensions) {
                Ok(Some(id)) => {
                    let start = self.frames[current].sp - dimensions;
                    self.finish_stack_call(current, start, Some(Value::Object(id)))?;
                    return Ok(Some(Step::Advanced { next_pc: self.pc() }));
                }
                Ok(None) => {
                    return Ok(Some(self.throw_implicit_exception(
                        ClassId::NegativeArraySizeException,
                        instruction.pc,
                        owns_monitor,
                    )));
                }
                Err(reason) => {
                    return Err(reason);
                }
            }
        }
        let array_to_allocate = match instruction.op {
            Op::NewArray(kind) => Some(kind.class()),
            Op::NewTypedArray(class) => Some(class),
            _ => None,
        };
        if let Some(class) = array_to_allocate {
            let Some(Value::Int(length)) = self.frame_stack_peek(current) else {
                unreachable!("verified array size")
            };
            if length < 0 {
                return Ok(Some(self.throw_implicit_exception(
                    ClassId::NegativeArraySizeException,
                    instruction.pc,
                    owns_monitor,
                )));
            }
            let id = match self.allocate_array(class, length as usize) {
                Ok(id) => id,
                Err(reason) => {
                    return Err(reason);
                }
            };
            let start = self.frames[current]
                .sp
                .checked_sub(1)
                .filter(|&s| s >= self.frames[current].stack_base)
                .ok_or(ExecutionError::InternalInvariant("verified array size"))?;
            self.finish_stack_call(current, start, Some(Value::Object(id)))?;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        if matches!(instruction.op, Op::ArrayLength | Op::ArrayLoad(_)) {
            let frame = &mut self.frames[current];
            match array_access::read(&self.objects, &mut self.thread_stack, frame, instruction.op) {
                Ok(()) => {}
                Err(NativeFault::Guest(class)) => {
                    return Ok(Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    )))
                }
                Err(NativeFault::Host(error)) => return Err(error),
            }
            frame.position += 1;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        if let Op::ArrayStore(kind) = instruction.op {
            if kind != ArrayKind::Reference {
                let frame = &mut self.frames[current];
                match array_access::store_primitive(
                    &mut self.objects,
                    &self.thread_stack,
                    frame,
                    kind,
                ) {
                    Ok(()) => {}
                    Err(NativeFault::Guest(class)) => {
                        return Ok(Some(self.throw_implicit_exception(
                            class,
                            instruction.pc,
                            owns_monitor,
                        )))
                    }
                    Err(NativeFault::Host(error)) => return Err(error),
                }
                frame.position += 1;
                return Ok(Some(Step::Advanced { next_pc: self.pc() }));
            }
            let mut operands = [Value::Null; 3];
            let start = self.frame_stack_args(current, 3, &mut operands)?;
            let id = match operands[0] {
                Value::Object(id) => id,
                Value::Null => {
                    return Ok(Some(self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    )));
                }
                _ => unreachable!("verified array reference"),
            };
            let object_index = object_index(&self.objects, id)
                .ok_or(ExecutionError::InternalInvariant("live array"))?;
            let object = &self.objects[object_index];
            let length = object
                .array_len()
                .ok_or(ExecutionError::InternalInvariant("verified array body"))?;
            let Value::Int(index) = operands[1] else {
                unreachable!("verified array index");
            };
            let index = index as usize;
            if index >= length {
                return Ok(Some(self.throw_implicit_exception(
                    ClassId::ArrayIndexOutOfBoundsException,
                    instruction.pc,
                    owns_monitor,
                )));
            }
            let reference = operands[2];
            let component = self
                .program
                .class_environment
                .reference_component(object.class)
                .ok_or(ExecutionError::InternalInvariant(
                    "verified reference array",
                ))?;
            if !runtime_value_assignable(
                reference,
                ValueType::Reference(component),
                &self.program.class_environment,
                &self.objects,
            ) {
                return Ok(Some(self.throw_implicit_exception(
                    ClassId::ArrayStoreException,
                    instruction.pc,
                    owns_monitor,
                )));
            }
            let value = match reference {
                Value::Null => ObjectId(0),
                Value::Object(id) => id,
                _ => unreachable!("verified reference array store"),
            };
            let ObjectBody::ReferenceArray(values) = &mut self.objects[object_index].body else {
                unreachable!("verified reference array")
            };
            let previous = values[index];
            values[index] = value;
            if self.incomplete_clean
                && self.incomplete_scan_from < self.next_object_id
                && previous.0 != 0
                && heap_object(&self.objects, previous)
                    .is_some_and(|object| !object.construction_complete)
            {
                self.incomplete_clean = false;
            }
            self.finish_stack_call(current, start, None)?;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }

        if let Op::AllocateObject(class) = instruction.op {
            let was_clean = self.incomplete_clean;
            let id = match self.allocate_object(class) {
                Ok(id) => id,
                Err(reason) => {
                    return Err(reason);
                }
            };
            let frame = &mut self.frames[current];
            self.thread_stack
                .push_value(frame, Value::UninitializedObject(id))?;
            frame.position += 1;
            self.incomplete_clean = was_clean;
            debug_assert!(frame.stack_words() <= self.program.methods[frame.method].max_stack);
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }

        if let Op::GetStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            if let Some(text) = self.program.profile_static_text(field) {
                let value = match self.allocate_ascii_string(text) {
                    Ok(value) => value,
                    Err(StringFault::Guest(class)) => {
                        return Ok(Some(self.throw_implicit_exception(
                            class,
                            instruction.pc,
                            owns_monitor,
                        )));
                    }
                    Err(StringFault::Host(reason)) => {
                        return Err(reason);
                    }
                };
                let frame = &mut self.frames[current];
                self.thread_stack.push_value(frame, value)?;
                frame.position += 1;
                return Ok(Some(Step::Advanced { next_pc: self.pc() }));
            }
        }

        Ok(None)
    }
}
