// SPDX-License-Identifier: GPL-3.0-only

use super::vm::unit_test_prelude::*;
use super::*;

mod arrays_and_strings;
mod bundle_and_verify;
mod exception_dispatch;
mod exceptions_and_monitors;
mod fields_access;
mod fields_constructors;
mod heap_and_gc;
mod host_and_lifecycle;
mod midp_ui_and_media;
mod scheduler_and_threads;
mod verifier_references;
mod verifier_stack;

const REFERENCE_IDENTITY: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/ReferenceIdentity.class");
const THROWABLE_IDENTITY: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/ThrowableIdentity.class");
const EXCEPTION_IDENTITY: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/ExceptionIdentity.class");
const GUEST_STATE_GRAPH: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/GuestStateGraph.class");
const CHECKPOINT_STATE: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/CheckpointState.class");
const HOST_REQUEST: &[u8] = include_bytes!("../../../../tests/fixtures/compiled/HostRequest.class");
const NESTED_STATIC_CALLS: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/NestedStaticCalls.class");
const MONITOR_PROOF: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/MonitorProof.class");
const SERVICE_ARCHIVE: &[u8] = include_bytes!("../../../../tests/fixtures/service-archive.jar");
const ACCESS_CALLER: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/access/external/AccessCaller.class");
const HIDDEN_BASE: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/access/internal/HiddenBase.class");
const VISIBLE_CHILD: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/access/internal/VisibleChild.class");
const RUNNABLE_PROOF: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/RunnableProof.class");
const RUNNABLE_ACTION: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/RunnableAction.class");

#[derive(Clone, Copy)]
struct TestIdentityProvider {
    owner: Result<HostIdentity, HostIdentityError>,
    activation: Result<HostIdentity, HostIdentityError>,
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

fn test_provider(owner: u8, activation: u8) -> TestIdentityProvider {
    TestIdentityProvider {
        owner: Ok(HostIdentity::new([owner; 16])),
        activation: Ok(HostIdentity::new([activation; 16])),
    }
}

fn bundle_fixture_classes<'a>() -> Vec<ClassFile<'a>> {
    [
        include_bytes!("../../../../tests/fixtures/compiled/BundleAction.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleBase.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleMiddle.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleLeft.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleRight.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleFault.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleRoot.class").as_slice(),
        include_bytes!("../../../../tests/fixtures/compiled/BundleBackground.class").as_slice(),
    ]
    .into_iter()
    .map(|bytes| parse_class(bytes).unwrap())
    .collect()
}

fn rename_fixture_class(class: &mut ClassFile<'_>, old: &[u8], new: &'static [u8]) {
    let Some(Constant::Utf8(name)) = class
        .constant_pool
        .iter_mut()
        .find(|constant| matches!(constant, Constant::Utf8(name) if *name == old))
    else {
        panic!("fixture class name {old:?} is absent");
    };
    *name = new;
}

fn prepare_reference(class: &ClassFile<'_>) -> Result<IntProgram, PrepareError> {
    IntProgram::prepare_reference_program(class, b"evaluate", b"()I")
}

fn rename_utf8_constants(input: &[u8], original: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert_eq!(original.len(), replacement.len());
    let class = crate::classfile::parse_class(input).unwrap();
    let base = input.as_ptr() as usize;
    let offsets: Vec<usize> = class
        .constant_pool
        .iter()
        .filter_map(|constant| match constant {
            Constant::Utf8(bytes) if *bytes == original => Some(bytes.as_ptr() as usize - base),
            _ => None,
        })
        .collect();
    assert!(!offsets.is_empty(), "UTF-8 constant to rename exists");
    let mut renamed = input.to_vec();
    for offset in offsets {
        renamed[offset..offset + replacement.len()].copy_from_slice(replacement);
    }
    renamed
}

fn verified(bytes: &[u8], stack: u16) -> Result<IntProgram, PrepareError> {
    let code = Code {
        max_stack: stack,
        max_locals: 0,
        instructions: bytes,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    IntProgram::verify(&code, 0)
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

fn verify_typed_test_code(
    instructions: &[u8],
    max_stack: u16,
    max_locals: u16,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
) -> Result<(), PrepareError> {
    let code = Code {
        max_stack,
        max_locals,
        instructions,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode_typed(
        &code,
        parameters,
        return_type,
        ClassId::User(0),
        false,
        false,
        true,
    )?;
    method.validate(&[], &[])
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
