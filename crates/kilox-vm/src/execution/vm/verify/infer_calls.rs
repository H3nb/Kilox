// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl MethodProgram {
    pub(super) fn step_call_op(
        &self,
        instruction: &Instruction,
        index: usize,
        out: &mut FrameShape,
        methods: &[MethodProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<usize>, PrepareError> {
        let successors = match instruction.op {
            Op::ProfileCall(ProfileCall::MidletNotify(_, owner)) => {
                let receiver = pop_type(&mut out.stack, instruction.pc)?;
                if !assignable_to(receiver, ValueType::Reference(owner), environment) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::MidletAppProperty(owner)) => {
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(ClassId::String),
                    environment,
                ) || !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(owner),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(verification_value_type(ValueType::Reference(
                    ClassId::String,
                )));
                vec![index + 1]
            }
            Op::ProfileCall(ProfileCall::MidletPlatformRequest(owner)) => {
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(ClassId::String),
                    environment,
                ) || !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    ValueType::Reference(owner),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::SessionCall(service) => {
                for _ in 0..service.argument_count() {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::CurrentTimeMillis => {
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::SystemGc => vec![index + 1],
            Op::NativeCall(id) => {
                if let Some(result) = id.result_in(environment) {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::SystemCall(call) => {
                if !assignable_to(
                    pop_type(&mut out.stack, instruction.pc)?,
                    call.argument(),
                    environment,
                ) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                if let Some(result) = call.result() {
                    out.stack.push(verification_value_type(result));
                }
                vec![index + 1]
            }
            Op::Call(target) => {
                let callee = &methods[target];
                if !callee.is_static && !callee.constructor {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                let parameter_count = callee.parameters.len();
                let receiver_count = usize::from(callee.constructor);
                let needed = parameter_count + receiver_count;
                if out.stack.len() < needed {
                    return Err(error(instruction.pc, PrepareErrorKind::StackUnderflow));
                }
                let argument_start = out.stack.len() - parameter_count;
                for (value, parameter) in out.stack[argument_start..].iter().zip(&callee.parameters)
                {
                    if !assignable_to(*value, *parameter, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                let base = out.stack.len() - needed;
                let initialized = if callee.constructor {
                    let receiver = out.stack[base];
                    if is_protected_method(callee.access_flags)
                        && !same_runtime_package(environment, callee.owner, self.owner)
                        && !matches!(receiver, VerificationValue::UninitializedThis(_))
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "protected constructor requires superclass initialization",
                            ),
                        ));
                    }
                    let initialized_class = match receiver {
                        VerificationValue::Uninitialized { site, class }
                            if class == callee.owner =>
                        {
                            let token = VerificationValue::Uninitialized { site, class };
                            Some((token, VerificationValue::Reference(class)))
                        }
                        VerificationValue::UninitializedThis(class)
                            if self.constructor
                                && class == self.owner
                                && environment.is_constructor_delegation(class, callee.owner) =>
                        {
                            Some((
                                VerificationValue::UninitializedThis(class),
                                VerificationValue::Reference(class),
                            ))
                        }
                        _ => None,
                    };
                    Some(initialized_class.ok_or_else(|| {
                        diagnostics::record_prepare_detail(format!(
                            "invalid constructor receiver {receiver:?} for callee {:?}",
                            callee.owner
                        ));
                        error(instruction.pc, PrepareErrorKind::InvalidConstructor)
                    })?)
                } else {
                    None
                };
                if self.constructor
                    && out.stack.get(base).is_some_and(|receiver| {
                        matches!(receiver, VerificationValue::UninitializedThis(class)
                                if *class == self.owner
                                    && environment.is_constructor_delegation(*class, callee.owner))
                    })
                {
                    out.constructor_super_initialized = true;
                }
                out.stack.truncate(base);
                if let Some((old, new)) = initialized {
                    for value in &mut out.stack {
                        if *value == old {
                            *value = new;
                        }
                    }
                    for value in out.locals.iter_mut().flatten() {
                        if *value == old {
                            *value = new;
                        }
                    }
                }
                match callee.return_type {
                    ReturnType::Int => out.stack.push(VerificationValue::Int),
                    ReturnType::Long => out.stack.push(VerificationValue::Long),
                    ReturnType::Float => out.stack.push(VerificationValue::Float),
                    ReturnType::Double => out.stack.push(VerificationValue::Double),
                    ReturnType::Reference(class) => {
                        out.stack.push(VerificationValue::Reference(class))
                    }
                    ReturnType::Void => {}
                }
                vec![index + 1]
            }
            Op::CallInstance(site_id) => {
                let call_site = call_sites.get(site_id).ok_or_else(|| {
                    error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                })?;
                let needed = call_site.parameters.len() + 1;
                let base = out
                    .stack
                    .len()
                    .checked_sub(needed)
                    .ok_or_else(|| error(instruction.pc, PrepareErrorKind::StackUnderflow))?;
                let receiver = out.stack[base];
                if !is_initialized_reference(receiver)
                    || !assignable_to(receiver, ValueType::Reference(call_site.owner), environment)
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                for (value, parameter) in out.stack[base + 1..].iter().zip(&call_site.parameters) {
                    if !assignable_to(*value, *parameter, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.truncate(base);
                match call_site.return_type {
                    ReturnType::Int => out.stack.push(VerificationValue::Int),
                    ReturnType::Long => out.stack.push(VerificationValue::Long),
                    ReturnType::Float => out.stack.push(VerificationValue::Float),
                    ReturnType::Double => out.stack.push(VerificationValue::Double),
                    ReturnType::Reference(class) => {
                        out.stack.push(VerificationValue::Reference(class))
                    }
                    ReturnType::Void => {}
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
