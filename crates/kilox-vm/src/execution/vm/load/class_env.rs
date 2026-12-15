// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[path = "class_env/bootstrap.rs"]
mod bootstrap;
#[path = "class_env/lookup.rs"]
mod lookup;
#[path = "class_env/program.rs"]
mod program;

pub const BOOTSTRAP_CLASS_COUNT: usize = 29;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassInfo {
    pub id: ClassId,
    pub name: Vec<u8>,
    pub access_flags: u16,
    pub superclass: Option<ClassId>,
    pub interfaces: Vec<ClassId>,
    pub is_interface: bool,
    pub is_abstract: bool,
    pub profile_backed_fields: bool,
    pub instance_field_count: usize,
    pub instance_layout: Vec<usize>,
    pub ref_slots: Box<[u16]>,
    pub declared_fields: Vec<usize>,
    pub methods: Vec<MethodDeclaration>,
}

impl ClassInfo {
    pub fn profile(name: &[u8], access_flags: u16, superclass: Option<ClassId>) -> Self {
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
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodDeclaration {
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub access_flags: u16,
    pub program_method: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassEnvironment {
    pub bootstrap: Vec<ClassInfo>,
    pub users: Vec<ClassInfo>,
    pub profile_classes: Vec<Option<ClassId>>,
    pub application_base: Option<ClassId>,
    pub profile_calls: Vec<ProfileCallSpec>,
    pub profile_factory: ProfileFactory,
    pub guest_class_count: usize,
    pub guest_offset: usize,
    pub library_field_count: usize,
    pub typed_arrays: Vec<(ClassInfo, ClassId)>,
    pub arrays_by_component: BTreeMap<ClassId, ClassId>,
    pub nested_array_name_bytes: usize,
    pub by_name: BTreeMap<Vec<u8>, ClassId>,
    pub initializers: BTreeMap<ClassId, usize>,
    pub reflection_factories: BTreeMap<ClassId, usize>,
    pub(crate) dropped_class_reasons: BTreeMap<Vec<u8>, String>,
    pub(crate) linkage_messages: Vec<String>,
    pub(crate) linkage_message_index: BTreeMap<String, u32>,
}

pub use lookup::{
    callback_member, is_callback_descriptor, is_host_callback_access, reject_protected_guest_call,
    resolve_symbolic_method, select_class_implementation, select_instance_method,
};
pub use program::IntProgram;
#[allow(unused_imports)]
pub use program::{
    apply_stack_operation, branch_target, error, operand, parameter_local_slots, stack_group_start,
    verification_stack_words, CallKind, CallSiteProgram, ExceptionHandlerProgram,
    FieldConstantValue, FieldProgram, FrameShape, Instruction, MethodProgram, OpcodeAdmission,
    ReferenceMethodShape, ReturnType, ValueType, VerificationValue,
};
