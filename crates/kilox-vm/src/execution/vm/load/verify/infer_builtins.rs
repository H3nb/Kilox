// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl MethodProgram {
    pub(super) fn step_builtin_op(
        &self,
        instruction: &Instruction,
        index: usize,
        out: &mut FrameShape,
        environment: &ClassEnvironment,
    ) -> Result<Vec<usize>, PrepareError> {
        let successors = match instruction.op {
            Op::StringLiteral(_) => {
                out.stack
                    .push(VerificationValue::Reference(ClassId::String));
                vec![index + 1]
            }
            Op::StringInit(_) => {
                if !self.constructor
                    || self.owner != ClassId::String
                    || !out.constructor_super_initialized
                {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                }
                vec![index + 1]
            }
            Op::ThreadInit(kind) => {
                if !self.constructor
                    || self.owner != ClassId::Thread
                    || !out.constructor_super_initialized
                    || java_thread::ThreadConstructor::resolve(&self.name, &self.descriptor)
                        != Some(kind)
                {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                }
                vec![index + 1]
            }

            Op::ByteIo(call) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(call.owner()),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = call.result() {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }

            Op::ThrowableTraceLength => {
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(ClassId::Throwable),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::ThrowableTraceFrame => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int
                    || !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Throwable),
                        environment,
                    )
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack
                    .push(VerificationValue::Reference(ClassId::String));
                vec![index + 1]
            }
            Op::JavaThread(call) => {
                let (name, descriptor) = call.signature();
                if self.owner != ClassId::Thread
                    || self.constructor
                    || self.name != name
                    || self.descriptor != descriptor
                    || self.is_static != call.is_static()
                {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !call.is_static()
                    && !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Thread),
                        environment,
                    )
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = call.result() {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::StringCall(call) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !call.is_static()
                    && !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::String),
                        environment,
                    )
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = call.result() {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::DoubleText(call) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(verification_value_type(call.result()));
                vec![index + 1]
            }
            Op::FloatText(call) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(verification_value_type(call.result()));
                vec![index + 1]
            }
            Op::ScalarBits(call) => {
                if pop_type(&mut out.stack, instruction.pc)?
                    != verification_value_type(call.parameter())
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(verification_value_type(call.result()));
                vec![index + 1]
            }
            Op::BoxedIntegral(call) => {
                for argument in call.arguments().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *argument,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(verification_value_type(call.result()));
                vec![index + 1]
            }
            Op::Math(call) => {
                let kind = verification_value_type(call.value_type());
                for _ in 0..call.arity() {
                    if pop_type(&mut out.stack, instruction.pc)? != kind {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(kind);
                vec![index + 1]
            }

            Op::ClassCall(call) => {
                for parameter in call.parameters().iter().rev() {
                    let parameter = match call {
                        ClassCall::GetClass(symbolic_owner) => ValueType::Reference(symbolic_owner),
                        _ => *parameter,
                    };
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(verification_value_type(call.result()));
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
