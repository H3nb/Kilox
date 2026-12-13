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
            let receiver_offset = 1 + usize::from(is_put);
            let receiver_index = self.frames[current].stack.len() - receiver_offset;
            let receiver_value = self.frames[current].stack[receiver_index];
            if receiver_value == Value::Null {
                return Ok(Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                )));
            }
            let field = &self.program.fields[field_id];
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
                let value = *self.frames[current]
                    .stack
                    .last()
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
                let frame = &mut self.frames[current];
                frame.stack.truncate(receiver_index);
                frame.position += 1;
            } else {
                let slot = field.slot;
                let value_type = field.value_type;
                let Some(raw) = self
                    .profile_instance_fields(receiver_id)
                    .map(|fields| fields[slot])
                else {
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                let frame = &mut self.frames[current];
                frame.stack[receiver_index] = decode_field_value(value_type, raw);
                frame.position += 1;
            }
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        if let Op::PutStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            let value = *self.frames[current]
                .stack
                .last()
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
            let start = self.frames[current].stack.len() - 5;
            let operands = &self.frames[current].stack[start..];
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
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.position += 1;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        let zero_divisor = match instruction.op {
            Op::Divide | Op::Remainder => self.frames[current].stack.last() == Some(&Value::Int(0)),
            Op::DivideLong | Op::RemainderLong => {
                self.frames[current].stack.last() == Some(&Value::Long(0))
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
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(frame.stack.len() - dimensions);
                    frame.stack.push(Value::Object(id));
                    frame.position += 1;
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
            let Some(Value::Int(length)) = self.frames[current].stack.last().copied() else {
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
            let frame = &mut self.frames[current];
            *frame
                .stack
                .last_mut()
                .ok_or(ExecutionError::InternalInvariant("verified array size"))? =
                Value::Object(id);
            frame.position += 1;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        if matches!(instruction.op, Op::ArrayLength | Op::ArrayLoad(_)) {
            let frame = &mut self.frames[current];
            match array_access::read(&self.objects, &mut frame.stack, instruction.op) {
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
                match array_access::store_primitive(&mut self.objects, &mut frame.stack, kind) {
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
            let start = self.frames[current].stack.len() - 3;
            let id = match self.frames[current].stack[start] {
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
            let Value::Int(index) = self.frames[current].stack[start + 1] else {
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
            let reference = self.frames[current].stack[start + 2];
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
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.position += 1;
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
            frame.stack.push(Value::UninitializedObject(id));
            frame.position += 1;
            self.incomplete_clean = was_clean;
            debug_assert!(
                runtime_stack_words(&frame.stack) <= self.program.methods[frame.method].max_stack
            );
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
                self.frames[current].stack.push(value);
                self.frames[current].position += 1;
                return Ok(Some(Step::Advanced { next_pc: self.pc() }));
            }
        }

        Ok(None)
    }
}
