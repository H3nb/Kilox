// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/DoubleTextProof.class");
const CLASS_NAME: &[u8] = b"DoubleTextProof";
const OBJECT: &[u8] = b"Ljava/lang/Object;";
const STRING: &[u8] = b"Ljava/lang/String;";

#[test]
fn guest_float_and_double_bit_conversions_preserve_contract_bits() {
    let program = IntProgram::prepare_reference_program_from_bytes(CLASS, b"bitAnswer", b"()I")
        .expect("prepare original CLDC 1.1 floating bit conversion fixture");
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(2_000), Some(42));
}

#[test]
fn singleton_double_text_binds_and_preserves_guest_faults() {
    let program = IntProgram::prepare_reference_program_from_bytes(CLASS, b"answer", b"()I")
        .expect("prepare original Double conversion fixture");
    let mut source = IntMachine::new(program);
    for _ in 0..2_000 {
        if matches!(
            source.static_field(b"parseFault", OBJECT),
            Some(Value::Object(_))
        ) {
            break;
        }
        assert!(matches!(
            source.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    let Some(Value::Object(fault)) = source.static_field(b"parseFault", OBJECT) else {
        panic!("missing caught parse failure");
    };
    assert_eq!(
        source.exception_class_name(fault),
        Some("java.lang.NumberFormatException")
    );
    let mut restored = source.fork_detached();
    assert_eq!(source.run(2_000), Some(42));
    assert_eq!(restored.run(2_000), Some(42));
}

fn scheduler() -> SchedulerMachine {
    let roots = [
        (CLASS_NAME, b"answer".as_slice(), b"()I".as_slice()),
        (CLASS_NAME, b"observer".as_slice(), b"()I".as_slice()),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], &roots).unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn assert_guest_objects(vm: &SchedulerMachine) {
    let formatted = vm.static_object_field(b"formatted", STRING).unwrap();
    assert_eq!(
        vm.object_class_name(formatted),
        Some(b"java/lang/String".as_slice())
    );
    let formatted_float = vm.static_object_field(b"formattedFloat", STRING).unwrap();
    assert_eq!(
        vm.object_class_name(formatted_float),
        Some(b"java/lang/String".as_slice())
    );
    let fault = vm.static_object_field(b"parseFault", OBJECT).unwrap();
    assert_eq!(
        vm.exception_class_name(fault),
        Some("java.lang.NumberFormatException")
    );
    assert_eq!(vm.throwable_trace(fault).unwrap().len(), 1);
}

fn finish(vm: &mut SchedulerMachine) {
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    for (index, value) in [(0, 42), (1, 17)] {
        let thread = vm.thread_id_at(index).unwrap();
        assert_eq!(
            vm.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(value))
        );
    }
}

#[test]
fn formatted_double_and_caught_parse_fault_complete() {
    let mut source = scheduler();
    for _ in 0..2_000 {
        if source.static_object_field(b"parseFault", OBJECT).is_some() {
            break;
        }
        assert!(!matches!(source.step(), SchedulerStep::Complete));
    }
    assert_guest_objects(&source);
    finish(&mut source);
}
