// SPDX-License-Identifier: GPL-3.0-only

#[path = "verify/decode.rs"]
mod decode;
#[path = "verify/exceptions.rs"]
mod exceptions;
#[path = "verify/infer.rs"]
mod infer;
#[path = "verify/infer_builtins.rs"]
mod infer_builtins;
#[path = "verify/infer_calls.rs"]
mod infer_calls;
#[path = "verify/infer_ops.rs"]
mod infer_ops;
#[path = "verify/profile_calls.rs"]
mod profile_calls;
#[path = "verify/types.rs"]
mod types;

use super::*;

pub use exceptions::{bootstrap_super_constructor, ensure_runtime_exception_constructor};
pub(super) use exceptions::{
    exception_constructor_id, number_format_exception_constructor_target,
    register_bootstrap_constructors,
};
pub(super) use stack_map::{check_exception_table_budget, check_uninitialized_back_edge};
pub(super) use types::{
    assignable_to, is_initialized_reference, is_reference_value, is_throwable_class,
    is_uninitialized, pop_type, store_verifier_local, superclass, verification_value_type,
};
pub use types::{class_id_for_name, class_name, merge_successor_state};

impl MethodProgram {
    pub fn decode(
        code: &Code<'_>,
        arguments: usize,
        allow_calls: bool,
    ) -> Result<Self, PrepareError> {
        Self::decode_typed(
            code,
            vec![ValueType::Int; arguments],
            ReturnType::Int,
            ClassId::User(0),
            false,
            allow_calls,
            false,
        )
    }

    pub fn decode_typed(
        code: &Code<'_>,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
        owner: ClassId,
        constructor: bool,
        allow_calls: bool,
        allow_reference_ops: bool,
    ) -> Result<Self, PrepareError> {
        Self::decode_typed_with_admission(
            code,
            parameters,
            return_type,
            owner,
            constructor,
            OpcodeAdmission {
                calls: allow_calls,
                references: allow_reference_ops,
                monitors: false,
                large_methods: false,
            },
            !constructor,
        )
    }

    pub fn validate(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
    ) -> Result<(), PrepareError> {
        self.validate_with_environment(
            methods,
            fields,
            &ClassEnvironment::test_environment(),
            &[],
            &[],
        )
    }

    pub fn validate_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
        stack_map: &[stack_map::Frame],
    ) -> Result<(), PrepareError> {
        self.validate_with_environment_mode(
            methods,
            fields,
            environment,
            call_sites,
            stack_map,
            false,
        )
    }

    pub fn validate_with_environment_mode(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
        stack_map: &[stack_map::Frame],
        allow_unreachable: bool,
    ) -> Result<(), PrepareError> {
        let states = self.infer_frame_states(methods, fields, environment, call_sites)?;
        stack_map::check_verified_frames(self, &states, stack_map, environment, allow_unreachable)
    }

    /// Validate the method with the same data-flow analysis used at prepare
    /// time, returning only the requested instruction-entry facts.
    #[cfg(test)]
    pub fn validate_at_positions(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        self.validate_at_positions_with_environment(
            methods,
            fields,
            requested_positions,
            &ClassEnvironment::test_environment(),
            &[],
        )
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn validate_at_positions_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        let states = self.infer_frame_states(methods, fields, environment, call_sites)?;
        stack_map::collect_reachable_positions(self, &states, requested_positions)
    }
}

#[cfg(test)]
#[path = "verify/tests.rs"]
mod tests;
