// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl MethodProgram {
    pub(super) fn verify_profile_call(
        &self,
        id: ProfileCallId,
        pc: usize,
        out: &mut FrameShape,
        env: &ClassEnvironment,
    ) -> Result<(), PrepareError> {
        let spec = &env
            .profile_call(id)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?
            .signature;
        let initialized_constructor =
            self.constructor && spec.owner == Some(self.owner) && out.constructor_super_initialized;
        let return_type = match spec.result {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Long) => ReturnType::Long,
            Some(ValueType::Float) => ReturnType::Float,
            Some(ValueType::Double) => ReturnType::Double,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
        };
        let valid = match spec.method {
            ProfileMethodConstraint::Any => true,
            ProfileMethodConstraint::Owners(owners) => owners.contains(&self.owner),
            ProfileMethodConstraint::InitializedConstructor => initialized_constructor,
            ProfileMethodConstraint::ConstructorLocal => {
                initialized_constructor
                    && self.name == b"<init>"
                    && self.descriptor == b"(Z)V"
                    && out.stack.is_empty()
                    && out.locals.get(1).copied().flatten() == Some(VerificationValue::Int)
            }
            ProfileMethodConstraint::Exact {
                name,
                descriptor,
                constructor,
            } => {
                spec.owner == Some(self.owner)
                    && self.name == name
                    && self.descriptor == descriptor
                    && self.parameters == spec.parameters
                    && self.return_type == return_type
                    && self.constructor == constructor
                    && (!constructor || initialized_constructor)
            }
        };
        if !valid {
            let kind = match spec.method {
                ProfileMethodConstraint::InitializedConstructor
                | ProfileMethodConstraint::ConstructorLocal => PrepareErrorKind::InvalidConstructor,
                _ => PrepareErrorKind::InvalidMethodReference,
            };
            return Err(error(pc, kind));
        }
        for parameter in spec
            .parameters
            .iter()
            .copied()
            .rev()
            .chain(spec.receiver.map(ValueType::Reference))
        {
            if !assignable_to(pop_type(&mut out.stack, pc)?, parameter, env) {
                return Err(error(pc, PrepareErrorKind::TypeMismatch));
            }
        }
        if let Some(result) = spec.result {
            out.stack.push(verification_value_type(result));
        }
        Ok(())
    }
}
