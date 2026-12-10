// SPDX-License-Identifier: GPL-3.0-only
//! WP02: original Java 1.4 class -> checked integer subset -> VM-owned frame.
//! Not CLDC verification: fixtures have no legacy StackMap preverification.

use kilox::classfile::{parse_class, Constant};
use kilox::execution::{
    ExecutionError, IntMachine, IntProgram, PrepareError, PrepareErrorKind, Step, Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/MinimalClass.class");
const LOCALS: &[u8] = include_bytes!("../fixtures/compiled/LocalArithmetic.class");
const LOOP: &[u8] = include_bytes!("../fixtures/compiled/BranchLoop.class");
const REFERENCE_IDENTITY: &[u8] = include_bytes!("../fixtures/compiled/ReferenceIdentity.class");

pub(super) fn method_code_offset(input: &[u8], name: &[u8]) -> (usize, usize) {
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

pub(super) fn replace_code_byte(input: &[u8], method: &[u8], pc: usize, value: u8) -> Vec<u8> {
    let (code_offset, code_len) = method_code_offset(input, method);
    assert!(pc < code_len);
    let mut bytes = input.to_vec();
    bytes[code_offset + pc] = value;
    bytes
}

pub(super) fn replace_handler_field(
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

pub(super) fn swap_exception_handlers(
    input: &[u8],
    method: &[u8],
    left: usize,
    right: usize,
) -> Vec<u8> {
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
fn single_root_constructors_reject_the_wrong_argument_shape() {
    let class = parse_class(LOCALS).unwrap();
    let mut missing_argument = IntMachine::new(IntProgram::prepare(&class, b"evaluate").unwrap());
    assert_eq!(
        missing_argument.step(),
        Step::AlreadyFailed(ExecutionError::InvalidEntryPoint)
    );

    let mut unexpected_argument = IntMachine::with_int_arg(
        IntProgram::prepare_reference_program_from_bytes(REFERENCE_IDENTITY, b"evaluate", b"()I")
            .unwrap(),
        7,
    );
    assert_eq!(
        unexpected_argument.step(),
        Step::AlreadyFailed(ExecutionError::InvalidEntryPoint)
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

pub(super) fn changed_loop_code(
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
