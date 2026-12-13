// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::execution::vm::{ExceptionHandlerProgram, IntProgram, Step};

fn machine(strings: bool) -> IntMachine {
    let mut program = IntProgram::prepare_class_bundle_from_jar(
        include_bytes!("../../../../../../tests/fixtures/cldc-char-array-45_3.jar"),
        b"CharArrayProof",
        b"overlappingCopy",
        b"()I",
    )
    .unwrap();
    if strings {
        // These tests exercise private heap/codec state, without executing this frame.
        program.string_literals.push(JavaString::empty());
        program.methods[program.entry].instructions[0].op = Op::StringLiteral(0);
    }
    IntMachine::new(program)
}

#[test]
fn canonical_roots_survive_collection_without_reusing_identity() {
    let mut vm = machine(true);
    let dead = vm
        .allocate_string(JavaString::from_units(&[65]).unwrap(), false)
        .unwrap();
    let canonical = vm
        .allocate_string(
            JavaString::from_units(&[0, 0xd800, 65, 0xdc00]).unwrap(),
            true,
        )
        .unwrap();
    let next = vm.next_object_id;
    let plan = vm.plan_collection(&[], &[]).unwrap();
    assert_eq!(plan.reclaimed, 1);
    vm.apply_collection(plan, &mut [], None);
    assert!(heap_object(&vm.objects, dead).is_none());
    assert_eq!(
        vm.canonical_string(&[0, 0xd800, 65, 0xdc00]),
        Some(canonical)
    );
    assert_eq!(vm.next_object_id, next);
    let new = vm.allocate_string(JavaString::empty(), false).unwrap();
    assert_eq!(new.0, next);
}

#[test]
fn aggregate_string_budget_fails_without_installing_another_record() {
    let mut vm = machine(true);
    let units = vec![0xd800; MAX_STRING_BYTES / 2];
    vm.allocate_string(JavaString::from_units(&units).unwrap(), false)
        .unwrap();
    let next = vm.next_object_id;
    assert!(matches!(
        vm.allocate_string(JavaString::from_units(&[65]).unwrap(), false),
        Err(StringFault::Host(ExecutionError::StringLimitExceeded))
    ));
    assert_eq!(vm.objects.len(), 1);
    assert_eq!(vm.next_object_id, next);
}

#[test]
fn protected_string_construction_still_rejects_uninitialized_local_aliases() {
    let vm = machine(true);
    let mut methods = vm.program.methods.clone();
    let target = methods.len();
    methods.push(StringConstructor::Copy.method(b"(Ljava/lang/String;)V"));
    let mut method = methods[vm.program.entry].clone();
    method.instructions = [
        Op::AllocateObject(ClassId::String),
        Op::Duplicate,
        Op::StoreReference(0),
        Op::PushNull,
        Op::Call(target),
        Op::Push(42),
        Op::ReturnInt,
        Op::Pop,
        Op::LoadReference(0),
        Op::Pop,
        Op::Push(42),
        Op::ReturnInt,
    ]
    .into_iter()
    .enumerate()
    .map(|(pc, op)| Instruction { pc, op })
    .collect();
    method.max_locals = 1;
    method.max_stack = 2;
    method.code_len = 12;
    method.exception_handlers = vec![ExceptionHandlerProgram {
        start_pc: 4,
        end_pc: 5,
        handler_index: 7,
        catch_class: Some(ClassId::NullPointerException),
    }];
    assert_eq!(
        method
            .validate_with_environment(
                &methods,
                &vm.program.fields,
                &vm.program.class_environment,
                &[],
                &[]
            )
            .expect_err("reading uninitialized constructor alias in handler must be rejected")
            .kind,
        PrepareErrorKind::UninitializedLocal
    );
}

#[test]
fn incomplete_scan_finds_new_objects_after_collection() {
    let mut vm = machine(true);
    vm.allocate_string(JavaString::empty(), false).unwrap();
    assert!(!gc::incomplete_cleanup(&mut vm, &[]));
    assert_eq!(vm.incomplete_scan_from, vm.next_object_id);

    let first = vm.allocate_object(ClassId::String).unwrap();
    vm.allocate_string(JavaString::empty(), false).unwrap();
    assert!(gc::incomplete_cleanup(&mut vm, &[]));
    assert_eq!(vm.incomplete_scan_from, first.0);
    let plan = vm.plan_collection(&[], &[]).unwrap();
    vm.apply_collection(plan, &mut [], None);
    assert!(!gc::incomplete_cleanup(&mut vm, &[]));

    let second = vm.allocate_object(ClassId::String).unwrap();
    assert!(gc::incomplete_cleanup(&mut vm, &[]));
    assert_eq!(vm.incomplete_scan_from, second.0);
}

#[test]
fn incomplete_cleanup_keeps_live_uninitialized_aliases_and_reclaims_only_orphans() {
    let mut vm = machine(true);
    let live = vm.allocate_object(ClassId::String).unwrap();
    let orphan = vm.allocate_object(ClassId::String).unwrap();
    let top = vm.frames.len() - 1;
    vm.thread_stack
        .push_value(&mut vm.frames[top], Value::UninitializedObject(live))
        .unwrap();
    assert!(gc::incomplete_cleanup(&mut vm, &[]));
    let pc = vm.pc();
    assert_eq!(vm.step(), Step::GarbageCollected { objects: 1 });
    assert_eq!(vm.pc(), pc);
    assert!(heap_object(&vm.objects, orphan).is_none());
    assert!(
        !heap_object(&vm.objects, live)
            .unwrap()
            .construction_complete
    );
    assert_eq!(
        vm.operand_stack().last(),
        Some(&Value::UninitializedObject(live))
    );
}
