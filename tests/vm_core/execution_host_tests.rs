// SPDX-License-Identifier: GPL-3.0-only
//! WP02: original Java 1.4 class -> checked integer subset -> VM-owned frame.
//! Not CLDC verification: fixtures have no legacy StackMap preverification.

use kilox::classfile::{parse_class, Constant};
use kilox::execution::{ExecutionError, IntMachine, IntProgram, PrepareErrorKind, Step};

const NESTED: &[u8] = include_bytes!("../fixtures/compiled/NestedStaticCalls.class");
const RECURSIVE: &[u8] = include_bytes!("../fixtures/compiled/RecursiveStaticCalls.class");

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
