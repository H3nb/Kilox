// SPDX-License-Identifier: GPL-3.0-only
use super::extensions::*;
use super::midp_net_rms::http_connection;
use super::midp_profile::MidpProfileState;
use super::midp_ui::{command, form_binding, ui};
use super::vm::*;
use crate::profile::natives::NativeId;
use kilox_classfile::archive::PackageArchive;
use kilox_classfile::classfile::{parse_class, ClassFile, Code, Constant};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::vm::gc::Marker;

mod arrays;
mod compat;
#[path = "tests/gc.rs"]
mod gc_tests;
mod heap_and_gc;
mod host_and_lifecycle;
mod lazy_link_compat;
mod linkage_messages;
mod midp_ui_and_media;

pub(super) fn profile_bundles() -> [ClasslibBundle; 2] {
    [
        ClasslibBundle::Cldc,
        ClasslibBundle::Profile(super::factory()),
    ]
}

const REFERENCE_IDENTITY: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/compiled/ReferenceIdentity.class"
));

const HOST_REQUEST: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/compiled/HostRequest.class"
));

fn test_provider(owner: u8, activation: u8) -> TestIdentityProvider {
    TestIdentityProvider {
        owner: Ok(HostIdentity::new([owner; 16])),
        activation: Ok(HostIdentity::new([activation; 16])),
    }
}

fn prepare_reference(class: &ClassFile<'_>) -> Result<IntProgram, PrepareError> {
    IntProgram::prepare_reference_program(class, b"evaluate", b"()I")
}

fn class_index(class: &ClassFile<'_>, name: &[u8]) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| match constant {
            Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name) => {
                Some(index as u16)
            }
            _ => None,
        })
        .expect("class reference in original fixture")
}

fn object_constructor_index(class: &ClassFile<'_>) -> u16 {
    method_reference_index(class, b"java/lang/Object", b"<init>", b"()V")
}

fn replace_evaluate_code<'a>(
    class: &mut ClassFile<'a>,
    bytes: &'a [u8],
    max_stack: u16,
    max_locals: u16,
) {
    replace_method_code(class, b"evaluate", bytes, max_stack, max_locals);
}

fn replace_method_code<'a>(
    class: &mut ClassFile<'a>,
    name: &[u8],
    bytes: &'a [u8],
    max_stack: u16,
    max_locals: u16,
) {
    let index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(name))
        .expect("method in original fixture");
    let code = class.methods[index]
        .code
        .as_mut()
        .expect("evaluate Code attribute");
    code.instructions = bytes;
    code.max_stack = max_stack;
    code.max_locals = max_locals;
}

fn primitive_array_program(bytes: &[u8], max_stack: u16) -> Result<IntProgram, PrepareError> {
    let code = Code {
        max_stack,
        max_locals: 0,
        instructions: bytes,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Int,
        ClassId::User(0),
        false,
        false,
        true,
    )?;
    method.validate(&[], &[])?;
    Ok(IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    })
}

#[derive(Clone, Copy)]
struct TestIdentityProvider {
    owner: Result<HostIdentity, HostIdentityError>,
    activation: Result<HostIdentity, HostIdentityError>,
}

fn method_reference_index(
    class: &ClassFile<'_>,
    owner: &[u8],
    name: &[u8],
    descriptor: &[u8],
) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| {
            let Constant::Methodref {
                class_index,
                name_and_type_index,
            } = constant
            else {
                return None;
            };
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = &class.constant_pool[*name_and_type_index as usize]
            else {
                return None;
            };
            (referenced_class_name(class, *class_index, 0).is_ok_and(|value| value == owner)
                && class.utf8_bytes(*name_index) == Some(name)
                && class.utf8_bytes(*descriptor_index) == Some(descriptor))
            .then_some(index as u16)
        })
        .expect("required method reference in original fixture")
}

impl HostIdentityProvider for TestIdentityProvider {
    fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError> {
        self.owner
    }

    fn reserve_activation(
        &mut self,
        _owner: HostIdentity,
    ) -> Result<HostIdentity, HostIdentityError> {
        self.activation
    }
}

fn test_profile(arena: MidpObjectArena, ui: Option<ui::UiState>) -> impl VmProfile {
    MidpProfileState {
        arena,
        ui,
        ..Default::default()
    }
}
