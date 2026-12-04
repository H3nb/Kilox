// SPDX-License-Identifier: GPL-3.0-only
//! WP02: original Java 1.4 class -> checked integer subset -> VM-owned frame.
//! Not CLDC verification: fixtures have no legacy StackMap preverification.

use kilox::classfile::{parse_class, Attribute, Constant, ParseErrorKind};
use kilox::execution::{
    ExecutionError, IntMachine, IntProgram, PrepareError, PrepareErrorKind, ReferenceProgramError,
    Step, Value,
};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/MinimalClass.class");
const LOCALS: &[u8] = include_bytes!("fixtures/compiled/LocalArithmetic.class");
const LOOP: &[u8] = include_bytes!("fixtures/compiled/BranchLoop.class");
const NESTED: &[u8] = include_bytes!("fixtures/compiled/NestedStaticCalls.class");
const RECURSIVE: &[u8] = include_bytes!("fixtures/compiled/RecursiveStaticCalls.class");
const REFERENCE_IDENTITY: &[u8] = include_bytes!("fixtures/compiled/ReferenceIdentity.class");
const THROWABLE_IDENTITY: &[u8] = include_bytes!("fixtures/compiled/ThrowableIdentity.class");
const EXCEPTION_IDENTITY: &[u8] = include_bytes!("fixtures/compiled/ExceptionIdentity.class");
const GUEST_STATE_GRAPH: &[u8] = include_bytes!("fixtures/compiled/GuestStateGraph.class");
const SUSPENDED_CALL: &[u8] = include_bytes!("fixtures/compiled/CheckpointState.class");

fn method_code_offset(input: &[u8], name: &[u8]) -> (usize, usize) {
    let class = parse_class(input).unwrap();
    let method = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(name))
        .expect("fixture method exists");
    let code = method.code.as_ref().expect("fixture method has Code");
    (
        code.instructions.as_ptr() as usize - input.as_ptr() as usize,
        code.instructions.len(),
    )
}

fn replace_code_byte(input: &[u8], method: &[u8], pc: usize, value: u8) -> Vec<u8> {
    let (code_offset, code_len) = method_code_offset(input, method);
    assert!(pc < code_len);
    let mut bytes = input.to_vec();
    bytes[code_offset + pc] = value;
    bytes
}

fn replace_handler_field(
    input: &[u8],
    method: &[u8],
    handler_index: usize,
    field_index: usize,
    value: u16,
) -> Vec<u8> {
    assert!(field_index < 4);
    let (code_offset, code_len) = method_code_offset(input, method);
    let table_start = code_offset + code_len;
    let count = u16::from_be_bytes([input[table_start], input[table_start + 1]]) as usize;
    assert!(handler_index < count);
    let field_offset = table_start + 2 + handler_index * 8 + field_index * 2;
    let mut bytes = input.to_vec();
    bytes[field_offset..field_offset + 2].copy_from_slice(&value.to_be_bytes());
    bytes
}

fn swap_exception_handlers(input: &[u8], method: &[u8], left: usize, right: usize) -> Vec<u8> {
    let (code_offset, code_len) = method_code_offset(input, method);
    let table_start = code_offset + code_len;
    let count = u16::from_be_bytes([input[table_start], input[table_start + 1]]) as usize;
    assert!(left < count && right < count);
    let left_offset = table_start + 2 + left * 8;
    let right_offset = table_start + 2 + right * 8;
    let mut bytes = input.to_vec();
    for byte in 0..8 {
        bytes.swap(left_offset + byte, right_offset + byte);
    }
    bytes
}

#[test]
fn original_class_is_executed_only_after_subset_validation() {
    let class = parse_class(CLASS).unwrap();
    let program = IntProgram::prepare(&class, b"answer").unwrap();
    assert_eq!(program.code_len(), 3);
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.pc(), 0);
    assert_eq!(vm.run(0), None);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 2 });
    assert_eq!(vm.operand_stack(), &[Value::Int(42)]);
    assert_eq!(vm.step(), Step::Returned(42));
    assert_eq!(vm.pc(), 3);
    assert_eq!(vm.step(), Step::AlreadyReturned(42));
}

#[test]
fn other_methods_are_not_assumed_executable() {
    let class = parse_class(CLASS).unwrap();
    assert_eq!(
        IntProgram::prepare(&class, b"<init>").unwrap_err().kind,
        PrepareErrorKind::UnsupportedMethod("signature must be ()I or (I)I")
    );
    assert_eq!(
        IntProgram::prepare(&class, b"notPresent").unwrap_err().kind,
        PrepareErrorKind::MethodNotFound
    );
}

#[test]
fn reference_program_rejects_malformed_angle_bracket_entry_name() {
    let mut class = parse_class(REFERENCE_IDENTITY).unwrap();
    let evaluate_name = class
        .constant_pool
        .iter()
        .position(|constant| matches!(constant, Constant::Utf8(name) if *name == b"evaluate"))
        .expect("fixture contains evaluate method name");
    class.constant_pool[evaluate_name] = Constant::Utf8(b"<badnam>");

    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"<badnam>", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodName
    );
}

#[test]
fn original_local_arithmetic_vectors_and_independent_frames() {
    let class = parse_class(LOCALS).unwrap();
    let program = IntProgram::prepare(&class, b"evaluate").unwrap();
    assert_eq!(program.code_len(), 15);
    for (input, expected) in [(5, 12), (-3, -4), (i32::MAX, 0), (i32::MIN, 2)] {
        let mut vm = IntMachine::with_int_arg(program.clone(), input);
        assert_eq!(vm.locals(), &[Some(Value::Int(input)), None, None]);
        assert_eq!(vm.run(100), Some(expected));
        assert_eq!(vm.result(), Some(expected));
        assert_eq!(vm.step(), Step::AlreadyReturned(expected));
    }

    let mut first = IntMachine::with_int_arg(program.clone(), 5);
    let mut second = IntMachine::with_int_arg(program, -3);
    assert_eq!(first.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(first.operand_stack(), &[Value::Int(5)]);
    assert_eq!(second.pc(), 0);
    assert_eq!(second.operand_stack(), &[]);
    assert_eq!(second.locals(), &[Some(Value::Int(-3)), None, None]);
    assert_eq!(first.run(100), Some(12));
    assert_eq!(second.run(100), Some(-4));
}

#[test]
fn original_loop_vectors_budget_and_pc_boundaries() {
    let class = parse_class(LOOP).unwrap();
    let program = IntProgram::prepare(&class, b"evaluate").unwrap();
    assert_eq!(program.code_len(), 32);
    for (input, expected) in [(-2, 0), (0, 0), (2, 1), (3, 0), (5, 7)] {
        let mut vm = IntMachine::with_int_arg(program.clone(), input);
        assert_eq!(vm.run(1), None);
        assert_eq!(vm.run(0), None);
        assert_eq!(vm.run(1000), Some(expected));
    }

    let mut vm = IntMachine::with_int_arg(program.clone(), 3);
    assert_eq!(vm.run(4), None); // two initialized integer locals
    assert_eq!(vm.pc(), 4);
    assert_eq!(
        vm.locals(),
        &[
            Some(Value::Int(3)),
            Some(Value::Int(0)),
            Some(Value::Int(0))
        ]
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 25 }); // forward goto
    assert_eq!(vm.run(2), None);
    assert_eq!(vm.pc(), 27);
    assert_eq!(vm.operand_stack(), &[Value::Int(0), Value::Int(3)]);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 7 }); // signed backward if_icmplt
    assert_eq!(vm.operand_stack(), &[]);

    // A single run budget is not a global lifetime cap. The guest can be
    // paused in a backward loop with its next PC and locals intact.
    let mut one = IntMachine::with_int_arg(program.clone(), 5);
    let mut other = IntMachine::with_int_arg(program, 2);
    for _ in 0..10 {
        assert_eq!(one.run(1), None);
    }
    assert_ne!(one.pc(), other.pc());
    assert_eq!(other.run(1000), Some(1));
    assert_eq!(one.run(1000), Some(7));
}

fn changed_loop_code(
    code_bytes: &[u8],
    max_stack: u16,
    max_locals: u16,
) -> Result<IntProgram, PrepareError> {
    let mut class = parse_class(LOOP).unwrap();
    let code = class.methods[1].code.as_mut().unwrap();
    code.instructions = code_bytes;
    code.max_stack = max_stack;
    code.max_locals = max_locals;
    IntProgram::prepare(&class, b"evaluate")
}

#[test]
fn corrupt_branch_offsets_are_rejected_before_machine_creation() {
    let class = parse_class(LOOP).unwrap();
    let code = class.methods[1].code.as_ref().unwrap().instructions;
    // The original goto at pc=4 is +21, targeting pc=25.
    let mut inside_goto_operand = code.to_vec();
    inside_goto_operand[6] = 1; // target pc=5, an operand byte
    assert_eq!(
        changed_loop_code(&inside_goto_operand, 2, 3).unwrap_err(),
        PrepareError {
            pc: 4,
            kind: PrepareErrorKind::InvalidBranchTarget
        }
    );

    // The if_icmpne at pc=9 now jumps inside iinc's operands at pc=13.
    let mut inside_iinc_operand = code.to_vec();
    inside_iinc_operand[11] = 4;
    assert_eq!(
        changed_loop_code(&inside_iinc_operand, 2, 3)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidBranchTarget
    );

    let mut out_of_range = code.to_vec();
    out_of_range[5] = 0x7f;
    out_of_range[6] = 0xff;
    assert_eq!(
        changed_loop_code(&out_of_range, 2, 3).unwrap_err().kind,
        PrepareErrorKind::InvalidBranchTarget
    );
}

#[test]
fn uninitialized_locals_and_incompatible_control_flow_are_rejected() {
    // Method is (I)I: argument occupies local 0, local 1 is unassigned.
    assert_eq!(
        changed_loop_code(&[0x1b, 0xac], 1, 2).unwrap_err().kind,
        PrepareErrorKind::UninitializedLocal
    );
    assert_eq!(
        changed_loop_code(&[0x84, 0x01, 0x01, 0x1a, 0xac], 1, 2)
            .unwrap_err()
            .kind,
        PrepareErrorKind::UninitializedLocal
    );
    assert_eq!(
        changed_loop_code(&[0x1b, 0xac], 1, 1).unwrap_err().kind,
        PrepareErrorKind::InvalidLocal
    );

    // At pc=9, the taken edge carries zero stack entries, but the
    // fallthrough edge carries one; neither may be executed.
    let inconsistent = [
        0x03, 0x03, 0x9f, 0x00, 0x07, 0x04, 0xa7, 0x00, 0x03, 0x03, 0xac,
    ];
    assert_eq!(
        changed_loop_code(&inconsistent, 2, 1).unwrap_err().kind,
        PrepareErrorKind::InconsistentStackJoin
    );

    // One predecessor initializes local 1; the other does not.
    let not_definitely_assigned = [
        0x1a, 0x03, 0x9f, 0x00, 0x08, 0x04, 0x3c, 0xa7, 0x00, 0x03, 0x1b, 0xac,
    ];
    assert_eq!(
        changed_loop_code(&not_definitely_assigned, 2, 2)
            .unwrap_err()
            .kind,
        PrepareErrorKind::UninitializedLocal
    );
    assert_eq!(
        changed_loop_code(&[0xa7, 0], 1, 1).unwrap_err().kind,
        PrepareErrorKind::TruncatedOperand
    );
    assert_eq!(
        changed_loop_code(&[0x03, 0x3c, 0x1b, 0xac], 0, 2)
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackOverflow
    );
}

#[test]
fn iinc_wraps_java_signed_int_instead_of_panicking() {
    // iinc #0, +1; iload_0; ireturn
    let program = changed_loop_code(&[0x84, 0x00, 0x01, 0x1a, 0xac], 1, 1).unwrap();
    let mut vm = IntMachine::with_int_arg(program, i32::MAX);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 3 });
    assert_eq!(vm.locals(), &[Some(Value::Int(i32::MIN))]);
    assert_eq!(vm.run(2), Some(i32::MIN));
}

#[test]
fn all_signed_int_comparisons_take_only_their_defined_edge() {
    // iload_0; iconst_0; if_icmp<cond> +5; iconst_0; ireturn;
    // iconst_1; ireturn. Both paths have valid terminal states.
    for (opcode, truthy, falsy) in [
        (0x9f, 0, -1), // eq
        (0xa0, -1, 0), // ne
        (0xa1, -1, 0), // lt
        (0xa2, 0, -1), // ge
        (0xa3, 1, 0),  // gt
        (0xa4, -1, 1), // le
    ] {
        let bytes = [0x1a, 0x03, opcode, 0x00, 0x05, 0x03, 0xac, 0x04, 0xac];
        let program = changed_loop_code(&bytes, 2, 1).unwrap();
        let mut taken = IntMachine::with_int_arg(program.clone(), truthy);
        assert_eq!(taken.run(2), None);
        assert_eq!(taken.step(), Step::Advanced { next_pc: 7 });
        assert_eq!(taken.run(2), Some(1));

        let mut not_taken = IntMachine::with_int_arg(program, falsy);
        assert_eq!(not_taken.run(2), None);
        assert_eq!(not_taken.step(), Step::Advanced { next_pc: 5 });
        assert_eq!(not_taken.run(2), Some(0));
    }
}

#[test]
fn a_branch_fallthrough_cannot_escape_the_method() {
    // The taken edge loops to pc=0; the other edge would fall beyond code.
    assert_eq!(
        changed_loop_code(&[0x03, 0x03, 0x9f, 0xff, 0xfe], 2, 1)
            .unwrap_err()
            .kind,
        PrepareErrorKind::MissingReturn
    );
}

#[test]
fn closed_bundle_accepts_and_resumes_a_method_without_a_reachable_exit() {
    let (start, length) = method_code_offset(CLASS, b"answer");
    let mut bytes = CLASS.to_vec();
    bytes[start..start + length].copy_from_slice(&[0xa7, 0x00, 0x00]); // goto pc=0
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[&bytes], b"MinimalClass", b"answer", b"()I")
            .unwrap();
    let mut vm = IntMachine::new(program.clone());
    assert_eq!(vm.run(100), None);
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.pc(), 0);
    let mut detached = vm.fork_detached();
    assert_eq!(detached.step(), Step::Advanced { next_pc: 0 });

    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = vm.checkpoint().unwrap();
        let mut restored = IntMachine::new(program);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.step(), Step::Advanced { next_pc: 0 });
        assert_eq!(restored.checkpoint().unwrap(), image);
    }
}

#[test]
fn large_host_budget_does_not_spin_forever_on_guest_back_edge() {
    // If input == 0, return 1; otherwise execute goto pc=5 forever.
    // The verifier accepts the reachable return while run enforces a cap.
    let bytes = [0x1a, 0x03, 0x9f, 0x00, 0x06, 0xa7, 0x00, 0x00, 0x04, 0xac];
    let program = changed_loop_code(&bytes, 2, 1).unwrap();
    let mut looping = IntMachine::with_int_arg(program.clone(), 1);
    assert_eq!(looping.run(usize::MAX), None);
    assert_eq!(looping.pc(), 5);
    assert_eq!(looping.operand_stack(), &[]);
    assert_eq!(looping.run(1), None);
    assert_eq!(looping.pc(), 5);

    let mut terminating = IntMachine::with_int_arg(program, 0);
    assert_eq!(terminating.run(usize::MAX), Some(1));
}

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

#[test]
fn original_throwable_identity_preserves_aliases_and_null_through_helpers() {
    let class = parse_class(THROWABLE_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.object_count(), 0);
    assert_eq!(vm.run(256), Some(0));
    assert_eq!(vm.object_count(), 2);
    assert_eq!(vm.result(), Some(0));
}

#[test]
fn original_exception_identity_catches_local_and_rethrown_objects() {
    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    assert_eq!(vm.run(200), Some(0));
    assert_eq!(vm.result(), Some(0));
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.uncaught_exception(), None);
}

#[test]
fn object_typed_rethrow_helper_is_rejected_before_machine_creation() {
    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let object_descriptor_index = class.constant_pool.len() as u16;
    class
        .constant_pool
        .push(Constant::Utf8(b"(Ljava/lang/Object;)V"));

    let rethrow_member_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"rethrow"))
        .unwrap();
    class.methods[rethrow_member_index].descriptor_index = object_descriptor_index;

    let rethrow_name_and_type_index = class
        .constant_pool
        .iter()
        .find_map(|constant| {
            let Constant::Methodref {
                class_index,
                name_and_type_index,
            } = constant
            else {
                return None;
            };
            let Constant::Class { name_index } = class.constant_pool.get(*class_index as usize)?
            else {
                return None;
            };
            let Constant::NameAndType {
                name_index: method_name,
                ..
            } = class.constant_pool.get(*name_and_type_index as usize)?
            else {
                return None;
            };
            (class.utf8_bytes(*name_index) == Some(b"ExceptionIdentity")
                && class.utf8_bytes(*method_name) == Some(b"rethrow"))
            .then_some(*name_and_type_index)
        })
        .unwrap();
    let rethrow_name_index = match &class.constant_pool[rethrow_name_and_type_index as usize] {
        Constant::NameAndType { name_index, .. } => *name_index,
        _ => unreachable!("rethrow reference uses a name-and-type constant"),
    };
    class.constant_pool[rethrow_name_and_type_index as usize] = Constant::NameAndType {
        name_index: rethrow_name_index,
        descriptor_index: object_descriptor_index,
    };

    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 1,
            kind: PrepareErrorKind::TypeMismatch,
        }
    );
}

#[test]
fn exception_handler_keeps_object_identity_and_creation_trace_across_call_frames() {
    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(9) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(9));
    let Value::Object(thrown) = vm.frames()[0].locals()[0].unwrap() else {
        panic!("expected Throwable local before its first throw");
    };
    let creation_trace = vm.throwable_trace(thrown).unwrap().to_vec();
    assert_eq!(vm.step(), Step::Advanced { next_pc: 10 });
    assert_eq!(vm.operand_stack(), &[Value::Object(thrown)]);
    assert_eq!(vm.frames()[0].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(19) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(19));
    assert!(matches!(vm.step(), Step::Advanced { .. }));
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.frame_pc(0), Some(22));
    assert_eq!(vm.frame_pc(1), Some(0));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(vm.frames()[1].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 24 });
    assert_eq!(vm.frames().len(), 1);
    assert_eq!(vm.frame_pc(0), Some(24));
    assert_eq!(vm.operand_stack(), &[Value::Object(thrown)]);
    assert_eq!(vm.frames()[0].locals()[0], Some(Value::Object(thrown)));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));

    assert_eq!(vm.run(100), Some(0));
    assert_eq!(vm.throwable_trace(thrown), Some(creation_trace.as_slice()));
}

#[test]
fn exception_table_order_and_pc_range_boundaries_are_honored() {
    let catch_all = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, 0);
    let class = parse_class(&catch_all).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    let inclusive_start = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 0, 9);
    let class = parse_class(&inclusive_start).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    let exclusive_end = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 1, 9);
    let class = parse_class(&exclusive_end).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(100), None);
    assert!(vm.uncaught_exception().is_some());

    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let code_len = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap()
        .code
        .as_ref()
        .unwrap()
        .instructions
        .len() as u16;
    let end_at_code_length = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 1, code_len);
    let class = parse_class(&end_at_code_length).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));

    // Give the second row the first row's range and an alternate result handler.
    let duplicate = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 0, 8);
    let duplicate = replace_handler_field(&duplicate, b"evaluate", 1, 1, 10);
    let duplicate = replace_handler_field(&duplicate, b"evaluate", 1, 2, 24);
    let duplicate = replace_code_byte(&duplicate, b"evaluate", 13, 0xa6);
    let class = parse_class(&duplicate).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(1));

    let reversed = swap_exception_handlers(&duplicate, b"evaluate", 0, 1);
    let class = parse_class(&reversed).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(program).run(200), Some(0));
}

#[test]
fn exception_table_rejects_invalid_boundaries_types_and_excess_entries() {
    // The end lies in the invokestatic operand bytes rather than at an opcode.
    let invalid_end = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 1, 1, 21);
    let class = parse_class(&invalid_end).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 21,
            kind: PrepareErrorKind::InvalidExceptionHandler,
        }
    );

    let invalid_target = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 2, 21);
    let class = parse_class(&invalid_target).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 21,
            kind: PrepareErrorKind::InvalidExceptionHandler,
        }
    );

    let integer_throw = replace_code_byte(EXCEPTION_IDENTITY, b"evaluate", 8, 0x04);
    let class = parse_class(&integer_throw).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap_err(),
        PrepareError {
            pc: 9,
            kind: PrepareErrorKind::TypeMismatch,
        }
    );

    let class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let object_index = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"java/lang/Object")
            }
            _ => false,
        })
        .unwrap() as u16;
    let object_catch = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, object_index);
    let class = parse_class(&object_catch).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidExceptionHandler
    );

    let guest_class_index = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"ExceptionIdentity")
            }
            _ => false,
        })
        .unwrap() as u16;
    let unsupported_catch =
        replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, guest_class_index);
    let class = parse_class(&unsupported_catch).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedExceptionHandler(
            "catch class outside the supported hierarchy"
        )
    );

    let evaluate_name_index = class
        .constant_pool
        .iter()
        .position(|constant| matches!(constant, Constant::Utf8(name) if *name == b"evaluate"))
        .unwrap() as u16;
    let wrong_catch_kind =
        replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 3, evaluate_name_index);
    assert!(matches!(
        parse_class(&wrong_catch_kind).unwrap_err().kind,
        ParseErrorKind::InvalidReference {
            expected: "Class catch type",
            ..
        }
    ));

    // A handler covering an incomplete constructor whose uninitialized local is
    // live at handler entry is rejected by data-flow verification.
    let protected_constructor = replace_handler_field(EXCEPTION_IDENTITY, b"evaluate", 0, 0, 4);
    let protected_constructor = replace_handler_field(&protected_constructor, b"evaluate", 0, 1, 7);
    let class = parse_class(&protected_constructor).unwrap();
    assert!(IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").is_err());

    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let entry_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    let template = class.methods[entry_index].code.as_ref().unwrap().exceptions[0].clone();
    {
        let handlers = &mut class.methods[entry_index].code.as_mut().unwrap().exceptions;
        while handlers.len() < 32 {
            handlers.push(template.clone());
        }
    }
    assert!(IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").is_ok());
    class.methods[entry_index]
        .code
        .as_mut()
        .unwrap()
        .exceptions
        .push(template);
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedExceptionHandler("handler count limit")
    );
}

#[test]
fn null_athrow_dispatches_a_guest_npe_to_the_existing_handler() {
    let null_throw = replace_code_byte(EXCEPTION_IDENTITY, b"evaluate", 8, 0x01);
    let class = parse_class(&null_throw).unwrap();
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(9) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(9));
    assert_eq!(vm.operand_stack(), &[Value::Null]);
    let object_count_before = vm.object_count();

    assert_eq!(vm.step(), Step::Advanced { next_pc: 10 });
    let [Value::Object(exception)] = vm.operand_stack() else {
        panic!("the matching handler receives the synthesized NPE");
    };
    assert_eq!(
        vm.exception_class_name(*exception),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(vm.object_count(), object_count_before + 1);
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.result(), None);
    assert_eq!(vm.uncaught_exception(), None);
}

#[test]
fn uncaught_throw_retains_the_same_completed_throwable_identity() {
    let mut class = parse_class(EXCEPTION_IDENTITY).unwrap();
    let entry_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    let handlers = &mut class.methods[entry_index].code.as_mut().unwrap().exceptions;
    handlers[1].start_pc = 18;
    handlers[1].end_pc = 19;
    let program = IntProgram::prepare_reference_program(&class, b"evaluate", b"()I").unwrap();
    let mut vm = IntMachine::new(program);

    for _ in 0..100 {
        if vm.frame_pc(0) == Some(19) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(19));
    let Value::Object(id) = vm.frames()[0].locals()[0].unwrap() else {
        panic!("expected the allocated Throwable identity")
    };
    let trace = vm.throwable_trace(id).unwrap().to_vec();

    assert!(matches!(vm.step(), Step::Advanced { .. })); // enter rethrow helper
    assert_eq!(vm.frames().len(), 2);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // aload_0
    assert_eq!(vm.step(), Step::Uncaught(id));
    assert!(vm.frames().is_empty());
    assert_eq!(vm.result(), None);
    assert_eq!(vm.failure(), None);
    assert_eq!(vm.uncaught_exception(), Some(id));
    assert_eq!(vm.throwable_trace(id), Some(trace.as_slice()));
    assert_eq!(vm.step(), Step::AlreadyUncaught(id));
}

#[test]
fn indexed_call_lookup_preserves_target_ambiguity_and_ignores_unused_duplicates() {
    let class = parse_class(NESTED).unwrap();
    let entry = class
        .methods
        .iter()
        .find(|member| class.utf8_bytes(member.name_index) == Some(b"evaluate".as_slice()))
        .unwrap()
        .clone();
    let callee = class
        .methods
        .iter()
        .find(|member| {
            class.utf8_bytes(member.name_index) == Some(b"adjust".as_slice())
                && class.utf8_bytes(member.descriptor_index) == Some(b"(I)I".as_slice())
        })
        .unwrap()
        .clone();
    let unused = class
        .methods
        .iter()
        .find(|member| class.utf8_bytes(member.name_index) == Some(b"<init>".as_slice()))
        .unwrap()
        .clone();

    let mut duplicate_entry = class.clone();
    duplicate_entry.methods.push(entry);
    assert_eq!(
        IntProgram::prepare_with_calls(&duplicate_entry, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::AmbiguousMethod
    );

    let mut duplicate_callee = class.clone();
    duplicate_callee.methods.extend([callee.clone(), callee]);
    let error =
        IntProgram::prepare_with_calls(&duplicate_callee, b"evaluate", b"(I)I").unwrap_err();
    assert_eq!(error.kind, PrepareErrorKind::AmbiguousMethod);
    assert_eq!(error.pc, 1); // First invokestatic, rather than the entry PC.

    // Whole-class duplicate validation is outside this closed execution proof.
    // Indexing unused declarations must not silently broaden its admission rules.
    let mut unused_duplicates = class;
    unused_duplicates.methods.extend([unused.clone(), unused]);
    let program = IntProgram::prepare_with_calls(&unused_duplicates, b"evaluate", b"(I)I").unwrap();
    assert_eq!(IntMachine::with_int_arg(program, 4).run(200), Some(15));
}

#[test]
fn recursive_frames_budget_and_call_depth_are_vm_owned() {
    let class = parse_class(RECURSIVE).unwrap();
    let program = IntProgram::prepare_with_calls(&class, b"evaluate", b"(I)I").unwrap();
    for (input, expected) in [(-3, 0), (0, 0), (1, 1), (4, 4), (8, 8)] {
        let mut vm = IntMachine::with_int_arg(program.clone(), input);
        assert_eq!(vm.run(1), None);
        assert_eq!(vm.run(0), None);
        assert_eq!(vm.run(500), Some(expected));
    }
    let mut exact = IntMachine::with_int_arg(program.clone(), 511);
    assert_eq!(exact.run(10_000), Some(511)); // maximum 512 simultaneous frames
    let mut too_deep = IntMachine::with_int_arg(program, 512);
    loop {
        let frames_before_call = too_deep.frames().to_vec();
        match too_deep.step() {
            Step::GarbageCollected { .. } => continue,
            Step::Failed(ExecutionError::CallDepthExceeded) => {
                assert_eq!(too_deep.frames(), frames_before_call);
                break;
            }
            Step::Advanced { .. } => {}
            other => panic!("unexpected recursive execution result: {other:?}"),
        }
    }
    assert_eq!(too_deep.run(1000), None);
    assert_eq!(too_deep.failure(), Some(ExecutionError::CallDepthExceeded));
    assert_eq!(too_deep.frames().len(), 512);
    let pcs: Vec<_> = (0..too_deep.frames().len())
        .map(|i| too_deep.frame_pc(i))
        .collect();
    assert_eq!(
        too_deep.step(),
        Step::AlreadyFailed(ExecutionError::CallDepthExceeded)
    );
    assert_eq!(
        (0..too_deep.frames().len())
            .map(|i| too_deep.frame_pc(i))
            .collect::<Vec<_>>(),
        pcs
    );
}

#[test]
fn executable_class_admission_rejects_invalid_kind_and_class_flags() {
    let mut invalid_class = parse_class(NESTED).unwrap();
    // ACC_FINAL | ACC_ABSTRACT is not a legal ordinary class combination.
    invalid_class.access_flags = 0x0431;
    assert_eq!(
        IntProgram::prepare_with_calls(&invalid_class, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassAccessFlags
    );
    assert_eq!(
        IntProgram::prepare(&invalid_class, b"evaluate")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassAccessFlags
    );

    // Even a structurally parseable interface cannot enter this class-only
    // static-invocation proof (class-file 48.0).
    let mut interface = parse_class(NESTED).unwrap();
    interface.access_flags = 0x0601; // ACC_PUBLIC | ACC_INTERFACE | ACC_ABSTRACT
    assert_eq!(
        IntProgram::prepare_with_calls(&interface, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("interface class unsupported")
    );
}

#[test]
fn method_visibility_exclusion_applies_to_entry_and_reachable_callees() {
    // Reproduce an invalid public|private|static entry from the original
    // W6 48.0 fixture, without copying or committing a mutated class binary.
    let mut entry = parse_class(NESTED).unwrap();
    let method = entry
        .methods
        .iter_mut()
        .find(|m| m.name_index == 10)
        .expect("original evaluate(I)I");
    method.access_flags = 0x000b;
    assert_eq!(
        IntProgram::prepare_with_calls(&entry, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );
    assert_eq!(
        IntProgram::prepare(&entry, b"evaluate").unwrap_err().kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    // The invalid method need not be the entry: the reachable private static
    // adjust(I)I method with ACC_PROTECTED added must also fail admission.
    let mut callee = parse_class(NESTED).unwrap();
    let method = callee
        .methods
        .iter_mut()
        .find(|m| m.name_index == 14 && m.descriptor_index == 11)
        .expect("original adjust(I)I");
    method.access_flags |= 0x0004;
    assert_eq!(
        IntProgram::prepare_with_calls(&callee, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    // Private static, final, strictfp and reserved flags must not be
    // blanket-rejected by the narrow admission checks.
    let mut allowed = parse_class(NESTED).unwrap();
    allowed.access_flags |= 0x8000;
    let adjust = allowed
        .methods
        .iter_mut()
        .find(|m| m.name_index == 14 && m.descriptor_index == 11)
        .expect("original private static adjust(I)I");
    adjust.access_flags |= 0x8000 | 0x0010 | 0x0800;
    let program = IntProgram::prepare_with_calls(&allowed, b"evaluate", b"(I)I").unwrap();
    assert_eq!(IntMachine::with_int_arg(program, 4).run(200), Some(15));
}

#[test]
fn special_method_entry_is_rejected_before_building_a_machine() {
    // G1 accepts structural class data; it does not perform the complete
    // JVMS class/member-name verification. Do not execute a malformed
    // static int-return method masquerading as a constructor.
    {
        let special_name = b"<init>".as_slice();
        let mut class = parse_class(NESTED).unwrap();
        class.constant_pool[10] = Constant::Utf8(special_name);
        assert_eq!(
            IntProgram::prepare_with_calls(&class, special_name, b"(I)I")
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnsupportedMethod("special method entry unsupported")
        );
    }
    let mut invalid_name = parse_class(NESTED).unwrap();
    invalid_name.constant_pool[10] = Constant::Utf8(b"<invalid>");
    assert_eq!(
        IntProgram::prepare_with_calls(&invalid_name, b"<invalid>", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodName
    );

    // The transitive Methodref target must also be an ordinary method.
    // CP #20 is both increment(I)I's method name and its Methodref name.
    let mut invalid_callee = parse_class(NESTED).unwrap();
    invalid_callee.constant_pool[20] = Constant::Utf8(b"<invalid>");
    assert_eq!(
        IntProgram::prepare_with_calls(&invalid_callee, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodName
    );

    // A user-supplied special name must never select a normal method.
    let class = parse_class(NESTED).unwrap();
    assert_eq!(
        IntProgram::prepare_with_calls(&class, b"<init>", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("special method entry unsupported")
    );
}

#[test]
fn malformed_reachable_callee_cfg_fails_before_execution() {
    let mut class = parse_class(NESTED).unwrap();
    // The entry calls adjust(I)I, which calls increment(I)I. A goto target
    // inside its own operand is invalid even though the entry Code is valid.
    let invalid_code = [0xa7, 0x00, 0x01, 0x03, 0xac];
    let callee = class
        .methods
        .iter_mut()
        .find(|method| method.name_index == 20 && method.descriptor_index == 11)
        .expect("increment(I)I in original W6 fixture");
    callee.code.as_mut().expect("Code").instructions = &invalid_code;
    assert_eq!(
        IntProgram::prepare_with_calls(&class, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidBranchTarget
    );
}

#[test]
fn invalid_method_references_and_callee_stack_are_rejected_during_preparation() {
    let mut invalid_zero = parse_class(NESTED).unwrap();
    let invalid_code = [0x1a, 0xb8, 0x00, 0x00, 0xac];
    let member = invalid_zero
        .methods
        .iter_mut()
        .find(|m| m.name_index == 10)
        .expect("entry method");
    member.code.as_mut().expect("Code").instructions = &invalid_code;
    assert_eq!(
        IntProgram::prepare_with_calls(&invalid_zero, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodReference
    );

    let mut invalid_kind = parse_class(NESTED).unwrap();
    invalid_kind.constant_pool[12] = Constant::Integer(0);
    assert_eq!(
        IntProgram::prepare_with_calls(&invalid_kind, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodReference
    );

    let mut external = parse_class(NESTED).unwrap();
    external.constant_pool[12] = Constant::Methodref {
        class_index: 3,
        name_and_type_index: 13,
    };
    assert_eq!(
        IntProgram::prepare_with_calls(&external, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("cross-class invocation unsupported")
    );

    let mut unresolved = parse_class(NESTED).unwrap();
    unresolved.constant_pool[13] = Constant::NameAndType {
        name_index: 2,
        descriptor_index: 11,
    };
    assert_eq!(
        IntProgram::prepare_with_calls(&unresolved, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnresolvedMethod
    );

    // A statically typed callee needs one int argument, but none is on stack.
    let mut missing_arg = parse_class(NESTED).unwrap();
    let no_argument = [0xb8, 0x00, 0x12, 0xac]; // adjust(I)I -> increment(I)I
    let callee = missing_arg
        .methods
        .iter_mut()
        .find(|m| m.name_index == 14 && m.descriptor_index == 11)
        .unwrap();
    callee.code.as_mut().unwrap().instructions = &no_argument;
    assert_eq!(
        IntProgram::prepare_with_calls(&missing_arg, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackUnderflow
    );

    // A non-static target cannot be admitted for invokestatic.
    let mut initializer = parse_class(NESTED).unwrap();
    initializer.constant_pool[14] = Constant::Utf8(b"<clinit>");
    assert_eq!(
        IntProgram::prepare_with_calls(&initializer, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("class initialization unsupported")
    );

    let mut nonstatic = parse_class(NESTED).unwrap();
    let target = nonstatic
        .methods
        .iter_mut()
        .find(|m| m.name_index == 14 && m.descriptor_index == 11)
        .unwrap();
    target.access_flags &= !0x0008;
    assert_eq!(
        IntProgram::prepare_with_calls(&nonstatic, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("requires static unsynchronized concrete method")
    );

    let mut truncated = parse_class(NESTED).unwrap();
    let code = truncated
        .methods
        .iter_mut()
        .find(|m| m.code.is_some() && m.name_index == 10)
        .unwrap()
        .code
        .as_mut()
        .unwrap();
    code.instructions = &[0xb8, 0x00];
    assert_eq!(
        IntProgram::prepare_with_calls(&truncated, b"evaluate", b"(I)I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::TruncatedOperand
    );
}
