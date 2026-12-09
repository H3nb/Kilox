// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/NumberFormatConstructorProof.class");
const CLASS_NAME: &[u8] = b"NumberFormatConstructorProof";
const RETAINED: &[u8] = b"Ljava/lang/NumberFormatException;";

fn program() -> IntProgram {
    IntProgram::prepare_class_bundle_from_bytes(&[CLASS], CLASS_NAME, b"answer", b"()I")
        .expect("prepare original no-double constructor fixture")
}

fn retained(machine: &IntMachine) -> Option<kilox::execution::ObjectId> {
    match machine.static_field(b"retained", RETAINED) {
        Some(Value::Object(id)) => Some(id),
        _ => None,
    }
}

fn advance_to_retained(machine: &mut IntMachine) {
    for _ in 0..2_000 {
        if retained(machine).is_some() {
            return;
        }
        assert!(matches!(
            machine.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("fixture did not retain its NumberFormatException");
}

fn assert_retained_exception(machine: &IntMachine) {
    let object = retained(machine).expect("retained exception");
    assert_eq!(
        machine.exception_class_name(object),
        Some("java.lang.NumberFormatException")
    );
    assert!(!machine.throwable_trace(object).unwrap().is_empty());
    assert_eq!(
        machine.frame_method_signature(0),
        Some((b"answer".as_slice(), b"()I".as_slice()))
    );
}

#[test]
fn no_double_number_format_constructor_throws_and_catches_in_the_scheduler() {
    assert_eq!(&CLASS[6..8], &[0, 48]);
    assert!(!CLASS
        .windows(b"java/lang/Double".len())
        .any(|part| part == b"java/lang/Double"));

    let program = program();
    let mut source = IntMachine::new(program.clone());
    advance_to_retained(&mut source);
    assert_retained_exception(&source);
    assert_eq!(source.fork_detached().run(2_000), Some(42));
}

#[test]
fn no_double_number_format_constructor_preserves_scheduler_trace() {
    let roots = [
        (CLASS_NAME, b"answer".as_slice(), b"()I".as_slice()),
        (CLASS_NAME, b"observer".as_slice(), b"()I".as_slice()),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], &roots).unwrap();
    let mut source = SchedulerMachine::new(program.clone()).unwrap();
    for _ in 0..2_000 {
        if source.static_object_field(b"retained", RETAINED).is_some() {
            break;
        }
        assert!(!matches!(source.step(), SchedulerStep::Complete));
    }
    let object = source
        .static_object_field(b"retained", RETAINED)
        .expect("scheduler retained exception");
    assert_eq!(
        source.exception_class_name(object),
        Some("java.lang.NumberFormatException")
    );
    let trace = source.throwable_trace(object).unwrap().to_vec();
    assert!(!trace.is_empty());
    let mut restored = source;
    let restored_object = restored
        .static_object_field(b"retained", RETAINED)
        .expect("restored scheduler exception");
    assert_eq!(
        restored.throwable_trace(restored_object),
        Some(trace.as_slice())
    );
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    for (index, expected) in [(0, 42), (1, 17)] {
        let thread = restored.thread_id_at(index).unwrap();
        assert_eq!(
            restored.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(expected))
        );
    }
}
