// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    #[inline]
    pub fn try_step_hot_op(&mut self, current: usize, op: Op) -> Result<bool, ExecutionError> {
        let instruction = Instruction { pc: 0, op };
        let check_incomplete =
            self.incomplete_clean && self.incomplete_scan_from < self.next_object_id;
        let objects = &self.objects;
        let incomplete_clean = &mut self.incomplete_clean;
        let frame = &mut self.frames[current];
        let stack = &mut self.thread_stack;
        let max_stack = self.program.methods[frame.method].max_stack;
        let mut next_position = frame.position + 1;
        match instruction.op {
            Op::ArrayLength | Op::ArrayLoad(_) => {
                match array_access::read(objects, stack, frame, op) {
                    Ok(()) => {}
                    Err(NativeFault::Guest(_)) => return Ok(false),
                    Err(NativeFault::Host(error)) => return Err(error),
                }
            }
            Op::ArrayStore(kind) if kind != ArrayKind::Reference => {
                match array_access::store_primitive(&mut self.objects, stack, frame, kind) {
                    Ok(()) => {}
                    Err(NativeFault::Guest(_)) => return Ok(false),
                    Err(NativeFault::Host(error)) => return Err(error),
                }
            }
            Op::Math(call) => {
                let count = call.arity();
                let mut args = [Value::Null; 2];
                let start = stack.peek_logical_args(frame, count, &mut args)?;
                let value = call.evaluate(&args[..count]);
                frame.sp = start;
                stack.push_value(frame, value)?;
            }
            Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                let Value::Int(value) = stack.pop_value(frame)? else {
                    unreachable!("verified integer unary operand")
                };
                let value = match instruction.op {
                    Op::IntToByte => i32::from(value as i8),
                    Op::IntToChar => i32::from(value as u16),
                    Op::IntToShort => i32::from(value as i16),
                    Op::Negate => value.wrapping_neg(),
                    _ => unreachable!("integer unary instruction"),
                };
                stack.push_value(frame, Value::Int(value))?;
            }
            Op::Nop => {}
            Op::Push(value) => stack.push_value(frame, Value::Int(value))?,
            Op::PushLong(value) => stack.push_value(frame, Value::Long(value))?,
            Op::PushFloat(bits) => stack.push_value(frame, Value::Float(bits))?,
            Op::PushDouble(bits) => stack.push_value(frame, Value::Double(bits))?,
            Op::WideConstant(_) | Op::LoadConstant(_) => {
                unreachable!("constant pool operand was resolved at prepare")
            }
            Op::LoadInt(local) | Op::LoadFloat(local) | Op::LoadReference(local) => {
                let value = stack
                    .local(frame, local)
                    .ok_or(ExecutionError::InternalInvariant("validated local read"))?;
                stack.push_value(frame, value)?;
            }
            Op::LoadLong(local) | Op::LoadDouble(local) => {
                let value = stack
                    .local(frame, local)
                    .ok_or(ExecutionError::InternalInvariant("verified wide local"))?;
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::LoadLong(_), Value::Long(_)) | (Op::LoadDouble(_), Value::Double(_))
                ));
                debug_assert_eq!(
                    stack.tags.get(frame.base_slot + local + 1).copied(),
                    Some(SlotTag::WideTail as u8)
                );
                stack.push_value(frame, value)?;
            }
            Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local) => {
                if check_incomplete
                    && stack
                        .local(frame, local)
                        .is_some_and(|v| is_incomplete_value(objects, v))
                {
                    *incomplete_clean = false;
                }
                let value = stack.pop_value(frame)?;
                stack.store_local(frame, local, value)?;
            }
            Op::StoreLong(local) | Op::StoreDouble(local) => {
                if check_incomplete
                    && (stack
                        .local(frame, local)
                        .is_some_and(|v| is_incomplete_value(objects, v))
                        || stack
                            .local(frame, local + 1)
                            .is_some_and(|v| is_incomplete_value(objects, v)))
                {
                    *incomplete_clean = false;
                }
                let value = stack.pop_value(frame)?;
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::StoreLong(_), Value::Long(_)) | (Op::StoreDouble(_), Value::Double(_))
                ));
                stack.store_local(frame, local, value)?;
            }
            Op::PushNull => stack.push_value(frame, Value::Null)?,
            Op::Pop
            | Op::Pop2
            | Op::Duplicate
            | Op::Duplicate2
            | Op::DuplicateUnder { .. }
            | Op::Swap => {
                if check_incomplete {
                    let dropped_incomplete = (instruction.op == Op::Pop
                        && frame.sp > frame.stack_base
                        && stack
                            .read_slot(frame.sp - 1)
                            .is_some_and(|v| is_incomplete_value(objects, v)))
                        || (instruction.op == Op::Pop2
                            && frame.sp >= frame.stack_base + 2
                            && (stack
                                .read_slot(frame.sp - 1)
                                .is_some_and(|v| is_incomplete_value(objects, v))
                                || stack
                                    .read_slot(frame.sp - 2)
                                    .is_some_and(|v| is_incomplete_value(objects, v))));
                    if dropped_incomplete {
                        *incomplete_clean = false;
                    }
                }
                stack.apply_stack_op(frame, instruction.op, max_stack)?;
            }
            Op::Increment(local, amount) => {
                let Some(Value::Int(value)) = stack.local(frame, local) else {
                    unreachable!("validated integer local")
                };
                let abs = frame.base_slot + local;
                stack.vals[abs] = encode_int_field(value.wrapping_add(amount));
            }
            Op::Add
            | Op::Subtract
            | Op::Multiply
            | Op::Divide
            | Op::Remainder
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::UnsignedShiftRight => {
                if matches!(instruction.op, Op::Divide | Op::Remainder)
                    && stack.peek_top(frame) == Some(Value::Int(0))
                {
                    return Ok(false);
                }
                let Value::Int(rhs) = stack.pop_value(frame)? else {
                    unreachable!("validated RHS")
                };
                let Value::Int(lhs) = stack.pop_value(frame)? else {
                    unreachable!("validated LHS")
                };
                let value = match instruction.op {
                    Op::Add => lhs.wrapping_add(rhs),
                    Op::Subtract => lhs.wrapping_sub(rhs),
                    Op::Multiply => lhs.wrapping_mul(rhs),
                    // Zero was dispatched before mutation; MIN / -1 wraps in Java.
                    Op::Divide => lhs.wrapping_div(rhs),
                    Op::Remainder => lhs.wrapping_rem(rhs),
                    Op::And => lhs & rhs,
                    Op::Or => lhs | rhs,
                    Op::Xor => lhs ^ rhs,
                    // JVM shift distances use the low five bits, including negatives.
                    Op::ShiftLeft => lhs << (rhs as u32 & 31),
                    Op::ShiftRight => lhs >> (rhs as u32 & 31),
                    Op::UnsignedShiftRight => ((lhs as u32) >> (rhs as u32 & 31)) as i32,
                    _ => unreachable!("integer arithmetic instruction"),
                };
                stack.push_value(frame, Value::Int(value))?;
            }
            Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. } => {
                let Value::Float(rhs) = stack.pop_value(frame)? else {
                    unreachable!("verified float RHS")
                };
                let Value::Float(lhs) = stack.pop_value(frame)? else {
                    unreachable!("verified float LHS")
                };
                let (lhs, rhs) = (f32::from_bits(lhs), f32::from_bits(rhs));
                let value = match instruction.op {
                    Op::AddFloat => float_result(lhs + rhs),
                    Op::SubtractFloat => float_result(lhs - rhs),
                    Op::MultiplyFloat => float_result(lhs * rhs),
                    Op::DivideFloat => float_result(lhs / rhs),
                    Op::RemainderFloat => float_result(lhs % rhs),
                    Op::CompareFloat { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("binary float instruction"),
                };
                stack.push_value(frame, value)?;
            }
            Op::NegateFloat
            | Op::IntToFloat
            | Op::LongToFloat
            | Op::FloatToInt
            | Op::FloatToLong
            | Op::NegateDouble
            | Op::IntToDouble
            | Op::LongToDouble
            | Op::FloatToDouble
            | Op::DoubleToInt
            | Op::DoubleToLong
            | Op::DoubleToFloat => {
                let input = stack.pop_value(frame)?;
                let output = match (instruction.op, input) {
                    (Op::NegateFloat, Value::Float(bits)) => Value::Float(bits ^ 0x8000_0000),
                    (Op::IntToFloat, Value::Int(value)) => Value::Float((value as f32).to_bits()),
                    (Op::LongToFloat, Value::Long(value)) => Value::Float((value as f32).to_bits()),
                    // Rust's saturating, toward-zero casts implement the JVM rules,
                    // including NaN to zero and infinities to the integer endpoints.
                    (Op::FloatToInt, Value::Float(bits)) => Value::Int(f32::from_bits(bits) as i32),
                    (Op::FloatToLong, Value::Float(bits)) => {
                        Value::Long(f32::from_bits(bits) as i64)
                    }
                    (Op::NegateDouble, Value::Double(bits)) => Value::Double(bits ^ (1 << 63)),
                    (Op::IntToDouble, Value::Int(value)) => {
                        Value::Double(f64::from(value).to_bits())
                    }
                    (Op::LongToDouble, Value::Long(value)) => {
                        Value::Double((value as f64).to_bits())
                    }
                    (Op::FloatToDouble, Value::Float(bits)) => {
                        double_result(f64::from(f32::from_bits(bits)))
                    }
                    (Op::DoubleToInt, Value::Double(bits)) => {
                        Value::Int(f64::from_bits(bits) as i32)
                    }
                    (Op::DoubleToLong, Value::Double(bits)) => {
                        Value::Long(f64::from_bits(bits) as i64)
                    }
                    (Op::DoubleToFloat, Value::Double(bits)) => {
                        float_result(f64::from_bits(bits) as f32)
                    }
                    _ => unreachable!("verified floating-point unary instruction"),
                };
                stack.push_value(frame, output)?;
            }
            Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. } => {
                let Value::Double(rhs) = stack.pop_value(frame)? else {
                    unreachable!("verified double RHS")
                };
                let Value::Double(lhs) = stack.pop_value(frame)? else {
                    unreachable!("verified double LHS")
                };
                let lhs = f64::from_bits(lhs);
                let rhs = f64::from_bits(rhs);
                let value = match instruction.op {
                    Op::AddDouble => double_result(lhs + rhs),
                    Op::SubtractDouble => double_result(lhs - rhs),
                    Op::MultiplyDouble => double_result(lhs * rhs),
                    Op::DivideDouble => double_result(lhs / rhs),
                    Op::RemainderDouble => double_result(lhs % rhs),
                    Op::CompareDouble { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("verified double binary instruction"),
                };
                stack.push_value(frame, value)?;
            }
            Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::DivideLong
            | Op::RemainderLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong => {
                if matches!(instruction.op, Op::DivideLong | Op::RemainderLong)
                    && stack.peek_top(frame) == Some(Value::Long(0))
                {
                    return Ok(false);
                }
                let Value::Long(rhs) = stack.pop_value(frame)? else {
                    unreachable!("validated long RHS")
                };
                let Value::Long(lhs) = stack.pop_value(frame)? else {
                    unreachable!("validated long LHS")
                };
                let value = match instruction.op {
                    Op::AddLong => lhs.wrapping_add(rhs),
                    Op::SubtractLong => lhs.wrapping_sub(rhs),
                    Op::MultiplyLong => lhs.wrapping_mul(rhs),
                    Op::DivideLong => lhs.wrapping_div(rhs),
                    Op::RemainderLong => lhs.wrapping_rem(rhs),
                    Op::AndLong => lhs & rhs,
                    Op::OrLong => lhs | rhs,
                    Op::XorLong => lhs ^ rhs,
                    _ => unreachable!("long arithmetic instruction"),
                };
                stack.push_value(frame, Value::Long(value))?;
            }
            Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                let Value::Int(distance) = stack.pop_value(frame)? else {
                    unreachable!("validated long shift distance")
                };
                let Value::Long(value) = stack.pop_value(frame)? else {
                    unreachable!("validated long shift value")
                };
                let distance = distance as u32 & 63;
                let result = match instruction.op {
                    Op::ShiftLeftLong => value << distance,
                    Op::ShiftRightLong => value >> distance,
                    Op::UnsignedShiftRightLong => ((value as u64) >> distance) as i64,
                    _ => unreachable!("long shift instruction"),
                };
                stack.push_value(frame, Value::Long(result))?;
            }
            Op::NegateLong => {
                let Value::Long(value) = stack.pop_value(frame)? else {
                    unreachable!("validated long negation")
                };
                stack.push_value(frame, Value::Long(value.wrapping_neg()))?;
            }
            Op::IntToLong => {
                let Value::Int(value) = stack.pop_value(frame)? else {
                    unreachable!("validated i2l")
                };
                stack.push_value(frame, Value::Long(i64::from(value)))?;
            }
            Op::LongToInt => {
                let Value::Long(value) = stack.pop_value(frame)? else {
                    unreachable!("validated l2i")
                };
                stack.push_value(frame, Value::Int(value as i32))?;
            }
            Op::CompareLong => {
                let Value::Long(rhs) = stack.pop_value(frame)? else {
                    unreachable!("validated lcmp RHS")
                };
                let Value::Long(lhs) = stack.pop_value(frame)? else {
                    unreachable!("validated lcmp LHS")
                };
                stack.push_value(
                    frame,
                    Value::Int(match lhs.cmp(&rhs) {
                        std::cmp::Ordering::Less => -1,
                        std::cmp::Ordering::Equal => 0,
                        std::cmp::Ordering::Greater => 1,
                    }),
                )?;
            }
            Op::ZeroBranch(condition, target) => {
                let Value::Int(value) = stack.pop_value(frame)? else {
                    unreachable!("validated unary integer branch")
                };
                if condition.test(value, 0) {
                    next_position = target;
                }
            }
            Op::CompareBranch(condition, target) => {
                let Value::Int(rhs) = stack.pop_value(frame)? else {
                    unreachable!("validated RHS")
                };
                let Value::Int(lhs) = stack.pop_value(frame)? else {
                    unreachable!("validated LHS")
                };
                if condition.test(lhs, rhs) {
                    next_position = target;
                }
            }
            Op::ReferenceCompareBranch(condition, target) => {
                let rhs = stack.pop_value(frame)?;
                let lhs = stack.pop_value(frame)?;
                let same_reference = reference_identity(lhs) == reference_identity(rhs);
                let take_branch = match condition {
                    Comparison::Equal => same_reference,
                    Comparison::NotEqual => !same_reference,
                    _ => unreachable!("only reference equality branches are decoded"),
                };
                if take_branch {
                    next_position = target;
                }
            }
            Op::NullBranch(branch_if_null, target) => {
                let value = stack.pop_value(frame)?;
                if matches!(value, Value::Null) == branch_if_null {
                    next_position = target;
                }
            }
            Op::GetStatic(field_id) => {
                let field = &self.program.fields[field_id];
                if self.program.profile_static_text(field).is_some() {
                    return Ok(false);
                }
                stack.push_value(frame, self.static_fields[field.slot])?;
            }
            Op::PutStatic(field_id) => {
                let field = &self.program.fields[field_id];
                let value = stack
                    .peek_top(frame)
                    .ok_or(ExecutionError::InternalInvariant("verified field value"))?;
                if !runtime_value_assignable(
                    value,
                    field.value_type,
                    &self.program.class_environment,
                    objects,
                ) {
                    return Ok(false);
                }
                let value = stack.pop_value(frame)?;
                if check_incomplete && is_incomplete_value(objects, self.static_fields[field.slot])
                {
                    *incomplete_clean = false;
                }
                self.static_fields[field.slot] = field.normalize_store_value(value);
            }
            Op::Goto(target) => next_position = target,
            Op::Switch(id) => {
                let Value::Int(key) = stack.pop_value(frame)? else {
                    unreachable!("verified switch key")
                };
                next_position = self.program.methods[frame.method].switches[id].destination(key);
            }
            _ => {
                return Ok(false);
            }
        }
        debug_assert!(frame.stack_words() <= max_stack);
        frame.position = next_position;
        Ok(true)
    }
}

pub fn compare_floating<T: PartialOrd>(left: T, right: T, nan_result: i32) -> Value {
    use std::cmp::Ordering;
    Value::Int(match left.partial_cmp(&right) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Equal) => 0,
        Some(Ordering::Greater) => 1,
        None => nan_result,
    })
}

pub fn double_result(value: f64) -> Value {
    let bits = if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    };
    Value::Double(bits)
}

pub fn float_result(value: f32) -> Value {
    // Keep arithmetic-produced NaNs deterministic across host processors.
    let bits = if value.is_nan() {
        0x7fc0_0000
    } else {
        value.to_bits()
    };
    Value::Float(bits)
}

#[inline]
pub(super) fn is_incomplete_value(objects: &[ObjectRecord], value: Value) -> bool {
    match value {
        Value::UninitializedObject(_) => true,
        Value::Object(id) => {
            heap_object(objects, id).is_some_and(|object| !object.construction_complete)
        }
        _ => false,
    }
}
