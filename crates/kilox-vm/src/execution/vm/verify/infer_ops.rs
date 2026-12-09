// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl MethodProgram {
    pub(super) fn step_scalar_and_field_op(
        &self,
        instruction: &Instruction,
        index: usize,
        out: &mut FrameShape,
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
    ) -> Result<Vec<usize>, PrepareError> {
        let successors = match instruction.op {
            Op::ArrayCopy => {
                for expected in [
                    ValueType::Int,
                    ValueType::Int,
                    ValueType::Reference(ClassId::Object),
                    ValueType::Int,
                    ValueType::Reference(ClassId::Object),
                ] {
                    let actual = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(actual, expected, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                vec![index + 1]
            }
            Op::ArrayLength => {
                let reference = pop_type(&mut out.stack, instruction.pc)?;
                if reference != VerificationValue::Null
                    && !matches!(reference, VerificationValue::Reference(class) if is_array_class(class))
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::ArrayLoad(kind) | Op::ArrayStore(kind) => {
                if matches!(instruction.op, Op::ArrayStore(_)) {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, kind.stack_type(), environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let reference = pop_type(&mut out.stack, instruction.pc)?;
                let loaded = match reference {
                    VerificationValue::Null if kind == ArrayKind::Reference => {
                        VerificationValue::Null
                    }
                    VerificationValue::Null => verification_value_type(kind.stack_type()),
                    VerificationValue::Reference(array) if kind == ArrayKind::Reference => {
                        environment
                            .reference_component(array)
                            .map(VerificationValue::Reference)
                            .ok_or_else(|| error(instruction.pc, PrepareErrorKind::TypeMismatch))?
                    }
                    VerificationValue::Reference(array)
                        if array == kind.class()
                            || (kind == ArrayKind::Byte && array == ClassId::BooleanArray) =>
                    {
                        verification_value_type(kind.stack_type())
                    }
                    _ => return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch)),
                };
                if matches!(instruction.op, Op::ArrayLoad(_)) {
                    out.stack.push(loaded);
                }
                vec![index + 1]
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
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::DivideLong
            | Op::RemainderLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                let distance = pop_type(&mut out.stack, instruction.pc)?;
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if value != VerificationValue::Long || distance != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::NegateLong => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::IntToLong => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::LongToInt => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::CompareLong => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. } => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Float || rhs != VerificationValue::Float {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let result = if matches!(instruction.op, Op::CompareFloat { .. }) {
                    VerificationValue::Int
                } else {
                    VerificationValue::Float
                };
                out.stack.push(result);
                vec![index + 1]
            }
            Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. } => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Double || rhs != VerificationValue::Double {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let result = if matches!(instruction.op, Op::CompareDouble { .. }) {
                    VerificationValue::Int
                } else {
                    VerificationValue::Double
                };
                out.stack.push(result);
                vec![index + 1]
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
                let (input, result) = match instruction.op {
                    Op::IntToFloat => (VerificationValue::Int, VerificationValue::Float),
                    Op::LongToFloat => (VerificationValue::Long, VerificationValue::Float),
                    Op::FloatToInt => (VerificationValue::Float, VerificationValue::Int),
                    Op::FloatToLong => (VerificationValue::Float, VerificationValue::Long),
                    Op::IntToDouble => (VerificationValue::Int, VerificationValue::Double),
                    Op::LongToDouble => (VerificationValue::Long, VerificationValue::Double),
                    Op::FloatToDouble => (VerificationValue::Float, VerificationValue::Double),
                    Op::DoubleToInt => (VerificationValue::Double, VerificationValue::Int),
                    Op::DoubleToLong => (VerificationValue::Double, VerificationValue::Long),
                    Op::DoubleToFloat => (VerificationValue::Double, VerificationValue::Float),
                    Op::NegateDouble => (VerificationValue::Double, VerificationValue::Double),
                    _ => (VerificationValue::Float, VerificationValue::Float),
                };
                if pop_type(&mut out.stack, instruction.pc)? != input {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(result);
                vec![index + 1]
            }
            Op::GetStatic(field_id) => {
                let field = fields.get(field_id).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                })?;
                if !field.is_static {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidFieldReference,
                    ));
                }
                out.stack.push(verification_value_type(field.value_type));
                vec![index + 1]
            }
            Op::PutStatic(field_id) => {
                let field = fields.get(field_id).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                })?;
                if !field.is_static {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidFieldReference,
                    ));
                }
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if !assignable_to(value, field.value_type, environment) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                vec![index + 1]
            }
            Op::GetField(field_id, symbolic_owner) => {
                let field = fields.get(field_id).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                })?;
                if field.is_static {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidFieldReference,
                    ));
                }
                let receiver = pop_type(&mut out.stack, instruction.pc)?;
                if !matches!(receiver, VerificationValue::Null)
                    && !matches!(receiver, VerificationValue::Reference(class)
                            if environment.is_assignable(class, symbolic_owner) && protected_field_receiver(environment, field, self.owner, class))
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(verification_value_type(field.value_type));
                vec![index + 1]
            }
            Op::PutField(field_id, symbolic_owner) => {
                let field = fields.get(field_id).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                })?;
                if field.is_static {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidFieldReference,
                    ));
                }
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if !assignable_to(value, field.value_type, environment) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let receiver = pop_type(&mut out.stack, instruction.pc)?;
                let valid_receiver = match receiver {
                    VerificationValue::Null => true,
                    VerificationValue::Reference(class) => {
                        environment.is_assignable(class, symbolic_owner)
                            && protected_field_receiver(environment, field, self.owner, class)
                    }
                    VerificationValue::UninitializedThis(class) => {
                        self.constructor
                            && class == self.owner
                            && field.owner == self.owner
                            && environment.is_assignable(class, symbolic_owner)
                    }
                    _ => false,
                };
                if !valid_receiver {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                vec![index + 1]
            }
            Op::MonitorEnter | Op::MonitorExit => {
                if !matches!(
                    pop_type(&mut out.stack, instruction.pc)?,
                    VerificationValue::Reference(_) | VerificationValue::Null
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                vec![index + 1]
            }
            Op::ObjectMonitor(call) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !matches!(
                    pop_type(&mut out.stack, instruction.pc)?,
                    VerificationValue::Reference(_) | VerificationValue::Null
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                vec![index + 1]
            }
            _ => {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::UnsupportedOpcode(0),
                ))
            }
        };
        Ok(successors)
    }
}
