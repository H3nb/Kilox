// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const ENTRY: (&[u8], &[u8], &[u8]) = (b"ReflectiveNewProof", b"answer", b"()I");
const CLASSES: &[&[u8]] = &[
    include_bytes!("../fixtures/compiled/ReflectiveNewProof.class"),
    include_bytes!("../fixtures/compiled/ReflectiveProduct.class"),
    include_bytes!("../fixtures/compiled/ReflectiveNoDefault.class"),
    include_bytes!("../fixtures/compiled/ReflectivePrivate.class"),
    include_bytes!("../fixtures/compiled/ReflectiveThrowing.class"),
];
const INITIALIZER: (&[u8], &[u8]) = (b"<kilox-class-init>", b"()V");

fn machine() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(CLASSES, ENTRY.0, ENTRY.1, ENTRY.2).unwrap(),
    )
}

fn assert_initializing(vm: &IntMachine) {
    assert_eq!(vm.frame_method_signature(1), Some(INITIALIZER));
    assert_eq!(vm.static_field(b"initialized", b"I"), Some(Value::Int(0)));
    assert_eq!(
        vm.static_field(b"retained", b"LReflectiveProduct;"),
        Some(Value::Null)
    );
}

fn finish(vm: &mut IntMachine) {
    assert_eq!(vm.run(2_000), Some(42));
    assert_eq!(vm.static_field(b"initialized", b"I"), Some(Value::Int(1)));
}

#[test]
fn scheduler_completes_a_reflective_call_waiting_for_its_initializer() {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        CLASSES,
        &[ENTRY, (ENTRY.0, b"observer", b"()I")],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program).unwrap();
    for _ in 0..100 {
        if vm.thread_frame_method_signature(1, 1) == Some(INITIALIZER) {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert_eq!(vm.thread_frame_method_signature(1, 1), Some(INITIALIZER));
    let mut recovered = vm;
    assert_eq!(recovered.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        recovered.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

fn during_reflective_class_initialization() -> IntMachine {
    let mut vm = machine();
    for _ in 0..100 {
        if vm.frame_method_signature(1) == Some(INITIALIZER) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_initializing(&vm);

    vm
}

#[test]
fn reflective_constructor_runs_after_class_initialization() {
    let mut vm = during_reflective_class_initialization();
    finish(&mut vm);
}
