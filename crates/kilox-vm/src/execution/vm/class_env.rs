// SPDX-License-Identifier: GPL-3.0-only

use super::*;

mod bootstrap;
mod lookup;
mod program;

pub(in crate::execution) const BOOTSTRAP_CLASS_COUNT: usize = 29;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ClassInfo {
    pub(in crate::execution) id: ClassId,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) superclass: Option<ClassId>,
    pub(in crate::execution) interfaces: Vec<ClassId>,
    pub(in crate::execution) is_interface: bool,
    pub(in crate::execution) is_abstract: bool,
    pub(in crate::execution) profile_backed_fields: bool,
    pub(in crate::execution) instance_field_count: usize,
    pub(in crate::execution) instance_layout: Vec<usize>,
    pub(in crate::execution) declared_fields: Vec<usize>,
    pub(in crate::execution) methods: Vec<MethodDeclaration>,
}

impl ClassInfo {
    pub(in crate::execution) fn profile(
        name: &[u8],
        access_flags: u16,
        superclass: Option<ClassId>,
    ) -> Self {
        Self {
            id: ClassId::Object,
            name: name.to_vec(),
            access_flags,
            superclass,
            interfaces: Vec::new(),
            is_interface: access_flags & 0x0200 != 0,
            is_abstract: access_flags & 0x0400 != 0,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MethodDeclaration {
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) program_method: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ClassEnvironment {
    pub(in crate::execution) bootstrap: Vec<ClassInfo>,
    pub(in crate::execution) users: Vec<ClassInfo>,
    pub(in crate::execution) profile_classes: Vec<Option<ClassId>>,
    pub(in crate::execution) application_base: Option<ClassId>,
    pub(in crate::execution) profile_calls: Vec<ProfileCallSpec>,
    pub(in crate::execution) profile_factory: ProfileFactory,
    pub(in crate::execution) guest_class_count: usize,
    pub(in crate::execution) guest_offset: usize,
    pub(in crate::execution) library_field_count: usize,
    pub(in crate::execution) typed_arrays: Vec<(ClassInfo, ClassId)>,
    pub(in crate::execution) arrays_by_component: BTreeMap<ClassId, ClassId>,
    pub(in crate::execution) nested_array_name_bytes: usize,
    pub(in crate::execution) by_name: BTreeMap<Vec<u8>, ClassId>,
    pub(in crate::execution) initializers: BTreeMap<ClassId, usize>,
    pub(in crate::execution) reflection_factories: BTreeMap<ClassId, usize>,
}

pub(in crate::execution) use lookup::{
    callback_member, is_callback_descriptor, is_host_callback_access, reject_protected_guest_call,
    resolve_symbolic_method, select_class_implementation, select_instance_method,
};
pub use program::IntProgram;
#[allow(unused_imports)]
pub(in crate::execution) use program::{
    apply_stack_operation, branch_target, error, operand, parameter_local_slots,
    runtime_stack_words, stack_group_start, verification_stack_words, CallKind, CallSiteProgram,
    ExceptionHandlerProgram, FieldConstantValue, FieldProgram, FrameShape, Instruction,
    MethodProgram, OpcodeAdmission, ReferenceMethodShape, ReturnType, ValueType, VerificationValue,
};
