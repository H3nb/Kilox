// SPDX-License-Identifier: GPL-3.0-only
//! Prepared profile call metadata shared by the verifier and interpreter.

use std::any::Any;
use std::fmt::Debug;

use super::{
    error, ClassEnvironment, ClassId, FieldProgram, IntProgram, MethodProgram, PrepareError,
    PrepareErrorKind, ValueType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct ProfileCallId(pub(in crate::execution) u16);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ProfileCallSignature {
    pub(in crate::execution) parameters: Vec<ValueType>,
    pub(in crate::execution) result: Option<ValueType>,
    pub(in crate::execution) owner: Option<ClassId>,
    pub(in crate::execution) receiver: Option<ClassId>,
    pub(in crate::execution) method: ProfileMethodConstraint,
    pub(in crate::execution) affects_timed_events: bool,
    pub(in crate::execution) affects_presentation: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ProfileMethodConstraint {
    #[default]
    Any,
    InitializedConstructor,
    ConstructorLocal,
    Owners([ClassId; 2]),
    Exact {
        name: &'static [u8],
        descriptor: &'static [u8],
        constructor: bool,
    },
}

trait ProfileOperation: Send + Debug {
    fn as_any(&self) -> &dyn Any;
    fn clone_boxed(&self) -> Box<dyn ProfileOperation>;
    fn operation_eq(&self, other: &dyn ProfileOperation) -> bool;
}

impl<T: Any + Send + Debug + Copy + Eq> ProfileOperation for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn clone_boxed(&self) -> Box<dyn ProfileOperation> {
        Box::new(*self)
    }

    fn operation_eq(&self, other: &dyn ProfileOperation) -> bool {
        other.as_any().downcast_ref::<Self>() == Some(self)
    }
}

#[derive(Debug)]
pub(in crate::execution) struct ProfileCallSpec {
    pub(in crate::execution) signature: ProfileCallSignature,
    operation: Box<dyn ProfileOperation>,
}

impl ProfileCallSpec {
    pub(in crate::execution) fn new<T: Any + Send + Debug + Copy + Eq>(
        signature: ProfileCallSignature,
        operation: T,
    ) -> Self {
        Self {
            signature,
            operation: Box::new(operation),
        }
    }

    pub(in crate::execution) fn operation<T: Any + Copy>(&self) -> Option<T> {
        self.operation.as_any().downcast_ref().copied()
    }
}

impl Clone for ProfileCallSpec {
    fn clone(&self) -> Self {
        Self {
            signature: self.signature.clone(),
            operation: self.operation.clone_boxed(),
        }
    }
}

impl PartialEq for ProfileCallSpec {
    fn eq(&self, other: &Self) -> bool {
        self.signature == other.signature && self.operation.operation_eq(&*other.operation)
    }
}

impl Eq for ProfileCallSpec {}

impl ClassEnvironment {
    pub(in crate::execution) fn profile_call(&self, id: ProfileCallId) -> Option<&ProfileCallSpec> {
        self.profile_calls.get(usize::from(id.0))
    }

    pub(in crate::execution) fn find_profile_call<T: Any + Copy + Eq>(
        &self,
        op: T,
    ) -> Option<ProfileCallId> {
        self.profile_calls
            .iter()
            .position(|call| call.operation::<T>() == Some(op))
            .and_then(|index| u16::try_from(index).ok())
            .map(ProfileCallId)
    }

    pub(in crate::execution) fn register_profile_call(
        &mut self,
        call: ProfileCallSpec,
        pc: usize,
    ) -> Result<ProfileCallId, PrepareError> {
        let index = u16::try_from(self.profile_calls.len()).map_err(|_| {
            error(
                pc,
                PrepareErrorKind::UnsupportedMethod("profile call site limit"),
            )
        })?;
        self.profile_calls
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
        self.profile_calls.push(call);
        Ok(ProfileCallId(index))
    }
}

impl IntProgram {
    pub(in crate::execution) fn direct_profile_call(
        &self,
        method: &MethodProgram,
    ) -> Option<ProfileCallId> {
        self.class_environment
            .profile_factory
            .bootstrap()
            .direct_call(method, &self.class_environment)
    }

    pub(in crate::execution) fn profile_static_text(
        &self,
        field: &FieldProgram,
    ) -> Option<&'static [u8]> {
        self.class_environment
            .profile_factory
            .bootstrap()
            .static_text(field, &self.class_environment)
    }
}
