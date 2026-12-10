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
            Op::ProfileCall(ProfileCall::CommandInit(_)) => {
                if !self.constructor
                    || self.owner != environment.midp_id(MidpClass::Command)
                    || !out.constructor_super_initialized
                {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                }
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::GameCanvasInit) => {
                if !self.constructor
                    || self.owner != environment.midp_id(MidpClass::GameCanvas)
                    || self.name != b"<init>"
                    || self.descriptor != b"(Z)V"
                    || !out.constructor_super_initialized
                    || !out.stack.is_empty()
                    || out.locals.get(1).copied().flatten() != Some(VerificationValue::Int)
                {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                }
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::GameCanvas(call)) => {
                let (name, descriptor) = call.signature();
                let result = call.result(environment);
                if self.owner != environment.midp_id(MidpClass::GameCanvas)
                    || self.constructor
                    || self.name != name
                    || self.descriptor != descriptor
                    || self
                        .parameters
                        .iter()
                        .copied()
                        .ne(call.parameters().iter().map(|arg| arg.resolve(environment)))
                    || self.return_type
                        != match result {
                            None => ReturnType::Void,
                            Some(ValueType::Int) => ReturnType::Int,
                            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                                unreachable!("GameCanvas result")
                            }
                        }
                {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        parameter.resolve(environment),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(environment.midp_id(MidpClass::GameCanvas)),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = result {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::Form(call)) => {
                let (name, descriptor) = call.signature();
                let parameters = call.parameters(environment).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                })?;
                let result = call.result(environment);
                let return_type = match result {
                    None => ReturnType::Void,
                    Some(ValueType::Int) => ReturnType::Int,
                    Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                    _ => unreachable!("Form result"),
                };
                if !call.belongs_to(self.owner, environment)
                    || self.name != name
                    || self.descriptor != descriptor
                    || self.parameters != parameters
                    || self.return_type != return_type
                    || self.constructor != call.is_constructor()
                    || self.constructor && !out.constructor_super_initialized
                {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                for parameter in parameters.iter().rev() {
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
                    ValueType::Reference(self.owner),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = result {
                    out.stack.push(verification_value_type(result));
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
            Op::ProfileCall(ProfileCall::HttpCall(call)) => {
                for parameter in call.parameters().iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        *parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if let Some(receiver_class) = call.receiver_class(environment) {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(receiver_class),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if let Some(result) = call.result(environment) {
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
            Op::ProfileCall(ProfileCall::CommandCall(call)) => {
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(environment.midp_id(MidpClass::Command)),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(verification_value_type(call.result()));
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::Media(call)) => {
                if !media::generated(self, environment) {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                for parameter in call.operands_in(environment).into_iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if let Some(result) = call.result(environment) {
                    out.stack.push(verification_value_type(result));
                }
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
            Op::ProfileCall(ProfileCall::RmsCall(call)) => {
                for parameter in call.parameters_in(environment).into_iter().rev() {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        parameter,
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !call.is_static()
                    && !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(environment.midp_id(MidpClass::RecordStore)),
                        environment,
                    )
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = call.result(environment) {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::Lcdui(call)) => {
                for parameter in call.parameters_in(environment).iter().rev() {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, *parameter, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if !call.is_static() {
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(
                        receiver,
                        ValueType::Reference(call.owner(environment)),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                if let Some(result) = call.result_in(environment) {
                    out.stack.push(verification_value_type(result));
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
