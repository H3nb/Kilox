// SPDX-License-Identifier: GPL-3.0-only
//! WP02: original Java 1.4 class -> checked integer subset -> VM-owned frame.
//! Not CLDC verification: fixtures have no legacy StackMap preverification.

use kilox::classfile::{parse_class, Attribute, Constant};
use kilox::execution::{
    IntMachine, IntProgram, PrepareError, PrepareErrorKind, ReferenceProgramError, Step, Value,
};

const NESTED: &[u8] = include_bytes!("../fixtures/compiled/NestedStaticCalls.class");
const REFERENCE_IDENTITY: &[u8] = include_bytes!("../fixtures/compiled/ReferenceIdentity.class");
const GUEST_STATE_GRAPH: &[u8] = include_bytes!("../fixtures/compiled/GuestStateGraph.class");
const SUSPENDED_CALL: &[u8] = include_bytes!("../fixtures/compiled/CheckpointState.class");

use super::execution_tests::*;

#[test]
fn original_nested_invocations_select_descriptors_and_preserve_callers() {
    let class = parse_class(NESTED).unwrap();
    let program = IntProgram::prepare_with_calls(&class, b"evaluate", b"(I)I").unwrap();
    for (input, expected) in [
        (i32::MIN, 7),
        (-3, 1),
        (-1, 5),
        (0, 7),
        (4, 15),
        (i32::MAX, 5),
    ] {
        let mut vm = IntMachine::with_int_arg(program.clone(), input);
        assert_eq!(vm.run(200), Some(expected));
        assert_eq!(vm.frames().len(), 0);
        assert_eq!(vm.failure(), None);
    }

    let overload = IntProgram::prepare_with_calls(&class, b"adjust", b"()I").unwrap();
    assert_eq!(IntMachine::new(overload).run(10), Some(4));

    let mut vm = IntMachine::with_int_arg(program, 4);
    assert_eq!(vm.run(0), None);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // iload_0
    assert_eq!(vm.frames().len(), 1);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // invokestatic adjust(I)I
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.frames()[0].operand_stack(), &[]); // caller argument transferred
    assert_eq!(vm.frames()[1].locals(), &[Some(Value::Int(4))]);
    assert_eq!(vm.frame_pc(0), Some(4)); // caller resumes after the 3-byte invoke
    assert_eq!(vm.run(1), None);
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.run(100), Some(15));
    assert_eq!(vm.step(), Step::AlreadyReturned(15));
}

#[test]
fn original_reference_identity_preserves_aliases_and_null_through_a_call() {
    let class = parse_class(REFERENCE_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.object_count(), 0);
    assert_eq!(vm.run(200), Some(0));
    assert_eq!(vm.object_count(), 2);
    assert_eq!(vm.result(), Some(0));
}

#[test]
fn class_preparation_rejects_a_primitive_reference_return() {
    let malformed = replace_code_byte(REFERENCE_IDENTITY, b"echo", 0, 0x03); // iconst_0
    assert!(parse_class(&malformed).is_ok());
    assert_eq!(
        IntProgram::prepare_reference_program_from_bytes(&malformed, b"evaluate", b"()I")
            .unwrap_err(),
        ReferenceProgramError::Prepare(PrepareError {
            pc: 1,
            kind: PrepareErrorKind::TypeMismatch,
        })
    );
}

#[test]
fn original_guest_state_graph_executes_and_is_inspectable_before_finish() {
    let class = parse_class(GUEST_STATE_GRAPH).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..500 {
        if vm.frame_method_signature(3)
            == Some((
                b"finish".as_slice(),
                b"(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I".as_slice(),
            ))
            && vm.frame_pc(3) == Some(0)
        {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }

    assert_eq!(vm.frames().len(), 4);
    assert_eq!(
        vm.frame_method_signature(0),
        Some((b"evaluate".as_slice(), b"()I".as_slice()))
    );
    assert_eq!(
        vm.frame_method_signature(1),
        Some((
            b"link".as_slice(),
            b"(LGuestStateGraph;LGuestStateGraph;)I".as_slice()
        ))
    );
    assert_eq!(
        vm.frame_method_signature(2),
        Some((
            b"inspect".as_slice(),
            b"(LGuestStateGraph;LGuestStateGraph;)I".as_slice()
        ))
    );
    assert_eq!(vm.frame_pc(3), Some(0)); // host stops before finish's first opcode

    let Value::Object(parent) = vm.frames()[3].locals()[0].unwrap() else {
        panic!("finish parent is a guest object")
    };
    let Value::Object(child) = vm.frames()[3].locals()[1].unwrap() else {
        panic!("finish child is a guest object")
    };
    let Value::Object(alias) = vm.frames()[3].locals()[2].unwrap() else {
        panic!("finish alias is a guest object")
    };
    assert_ne!(parent, child);
    assert_eq!(child, alias);
    assert_eq!(
        vm.static_field(b"root", b"LGuestStateGraph;"),
        Some(Value::Object(parent))
    );
    assert_eq!(
        vm.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(2))
    );
    assert_eq!(
        vm.instance_field(parent, b"next", b"LGuestStateGraph;"),
        Some(Value::Object(child))
    );
    assert_eq!(
        vm.instance_field(parent, b"payload", b"I"),
        Some(Value::Int(10))
    );
    assert_eq!(
        vm.instance_field(child, b"payload", b"I"),
        Some(Value::Int(15))
    );
    assert_eq!(
        vm.instance_field(child, b"next", b"LGuestStateGraph;"),
        Some(Value::Null)
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(vm.operand_stack(), &[Value::Object(parent)]);

    assert_eq!(vm.run(100), Some(0));
    assert_eq!(vm.result(), Some(0));
    assert_eq!(vm.object_count(), 2);
}

#[test]
fn suspended_static_call_keeps_the_caller_prefix_and_local_slots() {
    let prepare = |entry: &[u8]| {
        IntMachine::new(
            IntProgram::prepare_reference_program_from_bytes(SUSPENDED_CALL, entry, b"()I")
                .unwrap(),
        )
    };
    let mut machine = prepare(b"evaluate");
    let signature = Some((b"helper".as_slice(), b"(I)I".as_slice()));
    for _ in 0..100 {
        if machine.frames().len() == 2
            && machine.frame_method_signature(1) == signature
            && machine.frame_pc(1) == Some(2)
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    assert_eq!(machine.frame_method_signature(1), signature);
    assert_eq!(machine.frame_pc(1), Some(2));
    assert_eq!(machine.frame_pc(0), Some(33));
    assert_eq!(machine.frames()[0].operand_stack(), &[Value::Int(5)]);
    assert_eq!(
        machine.frames()[0].locals(),
        &[Some(Value::Int(2)), Some(Value::Int(99))]
    );
    assert_eq!(machine.frames()[1].locals(), &[Some(Value::Int(3))]);
    assert_eq!(machine.run(100), Some(13));
    assert_eq!(prepare(b"altEntry").run(10), Some(2));
}

#[test]
fn byte_preparation_rejects_oversize_input_before_class_parsing() {
    let too_large = vec![0; 512 * 1024 + 1];
    assert_eq!(
        IntProgram::prepare_reference_program_from_bytes(&too_large, b"evaluate", b"()I"),
        Err(ReferenceProgramError::InputTooLarge)
    );
}

#[test]
fn guest_field_resolution_checks_constant_pool_pair_type_and_staticness() {
    let mut duplicate = parse_class(GUEST_STATE_GRAPH).unwrap();
    duplicate.fields[1].name_index = duplicate.fields[0].name_index;
    duplicate.fields[1].descriptor_index = duplicate.fields[0].descriptor_index;
    assert_eq!(
        IntProgram::prepare_reference_program(&duplicate, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::DuplicateField
    );

    let wrong_staticness = replace_code_byte(GUEST_STATE_GRAPH, b"evaluate", 32, 0xb2);
    let class = parse_class(&wrong_staticness).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 32,
            kind: PrepareErrorKind::InvalidFieldReference,
        }
    );

    let mut wrong_constant_kind = parse_class(GUEST_STATE_GRAPH).unwrap();
    let field_ref = wrong_constant_kind
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Fieldref {
                name_and_type_index,
                ..
            } => match wrong_constant_kind
                .constant_pool
                .get(*name_and_type_index as usize)
            {
                Some(Constant::NameAndType { name_index, .. }) => {
                    wrong_constant_kind.utf8_bytes(*name_index) == Some(b"next")
                }
                _ => false,
            },
            _ => false,
        })
        .unwrap();
    wrong_constant_kind.constant_pool[field_ref] = Constant::Utf8(b"not-a-field-ref");
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_constant_kind, b"evaluate", b"()I")
            .unwrap_err(),
        PrepareError {
            pc: 32,
            kind: PrepareErrorKind::InvalidFieldReference,
        }
    );

    let mut wrong_owner = parse_class(GUEST_STATE_GRAPH).unwrap();
    let object_class = wrong_owner
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                wrong_owner.utf8_bytes(*name_index) == Some(b"java/lang/Object")
            }
            _ => false,
        })
        .unwrap() as u16;
    let field_ref = wrong_owner
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Fieldref {
                name_and_type_index,
                ..
            } => match wrong_owner.constant_pool.get(*name_and_type_index as usize) {
                Some(Constant::NameAndType { name_index, .. }) => {
                    wrong_owner.utf8_bytes(*name_index) == Some(b"next")
                }
                _ => false,
            },
            _ => false,
        })
        .unwrap();
    let Some(Constant::Fieldref { class_index, .. }) = wrong_owner.constant_pool.get_mut(field_ref)
    else {
        unreachable!("collected Fieldref index")
    };
    *class_index = object_class;
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_owner, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 32,
            kind: PrepareErrorKind::InvalidFieldReference,
        }
    );

    let mut missing = parse_class(GUEST_STATE_GRAPH).unwrap();
    let payload_name_index = missing
        .fields
        .iter()
        .find(|field| missing.utf8_bytes(field.name_index) == Some(b"payload"))
        .unwrap()
        .name_index;
    let next_field_index = missing
        .fields
        .iter()
        .position(|field| missing.utf8_bytes(field.name_index) == Some(b"next"))
        .unwrap();
    missing.fields[next_field_index].name_index = payload_name_index;
    assert_eq!(
        IntProgram::prepare_reference_program(&missing, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 32,
            kind: PrepareErrorKind::UnresolvedField,
        }
    );

    let mut wrong_type = parse_class(GUEST_STATE_GRAPH).unwrap();
    let int_descriptor = wrong_type
        .fields
        .iter()
        .find(|field| wrong_type.utf8_bytes(field.name_index) == Some(b"payload"))
        .unwrap()
        .descriptor_index;
    let next_field_index = wrong_type
        .fields
        .iter()
        .position(|field| wrong_type.utf8_bytes(field.name_index) == Some(b"next"))
        .unwrap();
    wrong_type.fields[next_field_index].descriptor_index = int_descriptor;
    let next_name_and_types: Vec<usize> = wrong_type
        .constant_pool
        .iter()
        .filter_map(|constant| match constant {
            Constant::Fieldref {
                name_and_type_index,
                ..
            } => match wrong_type.constant_pool.get(*name_and_type_index as usize) {
                Some(Constant::NameAndType { name_index, .. })
                    if wrong_type.utf8_bytes(*name_index) == Some(b"next") =>
                {
                    Some(*name_and_type_index as usize)
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    for index in next_name_and_types {
        let Some(Constant::NameAndType {
            descriptor_index, ..
        }) = wrong_type.constant_pool.get_mut(index)
        else {
            unreachable!("collected NameAndType index")
        };
        *descriptor_index = int_descriptor;
    }
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_type, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 35,
            kind: PrepareErrorKind::TypeMismatch,
        }
    );
}

#[test]
fn guest_allocation_defaults_then_runs_the_guest_and_object_constructors() {
    let class = parse_class(GUEST_STATE_GRAPH).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_method_signature(1)
            == Some((b"create".as_slice(), b"()LGuestStateGraph;".as_slice()))
            && vm.frame_pc(1) == Some(0)
        {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(1), Some(0));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // new allocates defaults only
    let Value::UninitializedObject(id) = vm.operand_stack()[0] else {
        panic!("new yields an allocation-site value")
    };
    assert_eq!(vm.object_count(), 1);
    assert_eq!(
        vm.instance_field(id, b"next", b"LGuestStateGraph;"),
        Some(Value::Null)
    );
    assert_eq!(vm.instance_field(id, b"payload", b"I"), Some(Value::Int(0)));
    assert_eq!(
        vm.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // dup is separate
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // guest invokespecial
    assert_eq!(
        vm.frame_method_signature(2),
        Some((b"<init>".as_slice(), b"()V".as_slice()))
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // aload_0
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // Object constructor frame
    assert_eq!(
        vm.frame_method_signature(3),
        Some((b"<init>".as_slice(), b"()V".as_slice()))
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // Object constructor returns
    assert_eq!(vm.frames().len(), 3);
    assert_eq!(vm.frames()[2].locals()[0], Some(Value::Object(id)));
    assert_eq!(
        vm.frames()[1].operand_stack(),
        &[Value::UninitializedObject(id)]
    );

    while vm
        .frame_method_signature(2)
        .is_some_and(|(name, _)| name == b"<init>")
    {
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(
        vm.frame_method_signature(1),
        Some((b"create".as_slice(), b"()LGuestStateGraph;".as_slice()))
    );
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    assert_eq!(
        vm.instance_field(id, b"payload", b"I"),
        Some(Value::Int(10))
    );
    assert_eq!(
        vm.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(1))
    );
}

#[test]
fn guest_static_fields_are_owned_by_each_machine() {
    let class = parse_class(GUEST_STATE_GRAPH).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut first = IntMachine::new(program.clone());
    let mut second = IntMachine::new(program);

    assert_eq!(
        first.static_field(b"root", b"LGuestStateGraph;"),
        Some(Value::Null)
    );
    assert_eq!(
        first.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(first.run(500), Some(0));
    assert_eq!(
        first.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(2))
    );
    assert_eq!(
        second.static_field(b"root", b"LGuestStateGraph;"),
        Some(Value::Null)
    );
    assert_eq!(
        second.static_field(b"constructorCalls", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(second.run(500), Some(0));
}

#[test]
fn reference_admission_preserves_w12_class_flags_and_ignores_unknown_attributes() {
    let mut non_final = parse_class(REFERENCE_IDENTITY).unwrap();
    non_final.access_flags &= !0x0010; // ACC_FINAL is not needed by the W12 slice.
    let program = IntProgram::prepare_reference_program(&non_final, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(256), Some(0));

    let mut abstract_static = parse_class(REFERENCE_IDENTITY).unwrap();
    abstract_static.access_flags = (abstract_static.access_flags & !0x0010) | 0x0400;
    let program =
        IntProgram::prepare_reference_program(&abstract_static, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(256), Some(0));

    let mut unknown_attribute = parse_class(REFERENCE_IDENTITY).unwrap();
    assert!(unknown_attribute.attributes.is_empty());
    let name_index = unknown_attribute
        .constant_pool
        .iter()
        .position(|constant| matches!(constant, Constant::Utf8(name) if *name == b"echo"))
        .expect("existing UTF-8 constant can name an unknown attribute")
        as u16;
    unknown_attribute.attributes.push(Attribute {
        name_index,
        // The input ends with its 2-byte class-attribute count; this empty
        // attribute's info would start after its 6-byte header.
        info_offset: REFERENCE_IDENTITY.len() + 6,
        info: &[],
    });
    let program =
        IntProgram::prepare_reference_program(&unknown_attribute, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(256), Some(0));
}

#[test]
fn w13_unary_branches_do_not_expand_legacy_preparers() {
    let mut class = parse_class(REFERENCE_IDENTITY).unwrap();
    let entry_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    class.methods[entry_index]
        .code
        .as_mut()
        .unwrap()
        .instructions = b"\x03\x99\x00\x05\x04\xac\x03\xac";
    class.methods[entry_index].code.as_mut().unwrap().max_stack = 1;
    class.methods[entry_index].code.as_mut().unwrap().max_locals = 0;

    assert_eq!(
        IntProgram::prepare(&class, b"evaluate").unwrap_err(),
        PrepareError {
            pc: 1,
            kind: PrepareErrorKind::UnsupportedOpcode(0x99),
        }
    );
    assert_eq!(
        IntProgram::prepare_with_calls(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 1,
            kind: PrepareErrorKind::UnsupportedOpcode(0x99),
        }
    );
}
