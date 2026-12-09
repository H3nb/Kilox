// SPDX-License-Identifier: GPL-3.0-only
use kilox::classfile::{parse_class, Constant};
use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const GUEST_EXCEPTION: &[u8] = include_bytes!("../fixtures/compiled/GuestExceptionProof.class");

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(GUEST_EXCEPTION, entry, b"()I")
            .expect("prepare the original W19 fixture"),
    )
}

fn run_entry(entry: &[u8], expected: i32) {
    let mut machine = prepare(entry);
    assert_eq!(
        machine.run(20_000),
        Some(expected),
        "{}",
        String::from_utf8_lossy(entry)
    );
}

#[test]
fn exception_classes_constructors_catches_and_ancestor_joins() {
    let mut machine = prepare(b"constructorTrace");
    let mut saved_before_rethrow = None;
    for _ in 0..2_000 {
        if let Some(Value::Object(saved)) = machine.static_field(b"saved", b"Ljava/lang/Throwable;")
        {
            saved_before_rethrow = machine.throwable_trace(saved).map(|trace| trace.to_vec());
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    let saved_before_rethrow = saved_before_rethrow.expect("constructor stores a completed NPE");
    assert_eq!(machine.run(20_000), Some(48));
    let Value::Object(saved) = machine
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .expect("saved completed exception")
    else {
        panic!("expected saved exception object");
    };
    assert_eq!(
        machine.exception_class_name(saved),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(machine.throwable_message(saved), Some(Value::Null));
    let trace = machine
        .throwable_trace(saved)
        .expect("immutable creation trace");
    assert_eq!(
        trace.len(),
        2,
        "Guest constructor appears between the root and NPE constructor"
    );
    assert_ne!(trace[0].method_id(), trace[1].method_id());
    assert_eq!(
        machine.throwable_trace(saved),
        Some(saved_before_rethrow.as_slice())
    );

    run_entry(b"orderedCatch", 47);
    run_entry(b"baseCatch", 46);
    run_entry(b"ancestorJoin", 42);
    run_entry(b"handlerPass", 47);
}

#[test]
fn null_throw_and_both_null_field_forms_dispatch_guest_npe() {
    run_entry(b"nullThrowCatch", 43);
    run_entry(b"nullGetField", 51);
    run_entry(b"nullPutLongField", 61);

    let mut catch_all_class = parse_class(GUEST_EXCEPTION).unwrap();
    let catch_all_index = catch_all_class
        .methods
        .iter()
        .position(|method| catch_all_class.utf8_bytes(method.name_index) == Some(b"nullThrowCatch"))
        .expect("nullThrowCatch method");
    catch_all_class.methods[catch_all_index]
        .code
        .as_mut()
        .unwrap()
        .exceptions[0]
        .catch_type = 0;
    let catch_all_program =
        IntProgram::prepare_reference_program(&catch_all_class, b"nullThrowCatch", b"()I")
            .expect("prepare catch-all handler");
    assert_eq!(IntMachine::new(catch_all_program).run(1_000), Some(43));

    let mut uncaught = prepare(b"nullThrowUncaught");
    assert_eq!(uncaught.run(100), None);
    let id = uncaught.uncaught_exception().expect("uncaught guest NPE");
    assert_eq!(
        uncaught.exception_class_name(id),
        Some("java.lang.NullPointerException")
    );
    let trace = uncaught.throwable_trace(id).expect("fault-site trace");
    assert_eq!(trace.len(), 1);
    assert_eq!(uncaught.failure(), None);
}

#[test]
fn catch_type_controls_handler_verification() {
    let mut class = parse_class(GUEST_EXCEPTION).unwrap();
    let throwable_class = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"java/lang/Throwable")
            }
            _ => false,
        })
        .expect("Throwable class constant") as u16;
    let handler_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"handlerPass"))
        .expect("handlerPass method");
    let handler_method = &mut class.methods[handler_index];
    handler_method
        .code
        .as_mut()
        .expect("method Code")
        .exceptions[0]
        .catch_type = throwable_class;

    let error = IntProgram::prepare_reference_program(&class, b"handlerPass", b"()I")
        .expect_err("Throwable handler stack type must not pass as RuntimeException");
    assert_eq!(error.kind, kilox::execution::PrepareErrorKind::TypeMismatch);
}

#[test]
fn implicit_npe_keeps_its_class_and_trace() {
    let mut source = prepare(b"checkpointCaughtNpe");
    for _ in 0..2_000 {
        if source.static_field(b"ready", b"I") == Some(Value::Int(41)) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.static_field(b"ready", b"I"), Some(Value::Int(41)));
    let Value::Object(saved) = source
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .expect("saved caught NPE")
    else {
        panic!("expected saved exception object");
    };
    let trace = source.throwable_trace(saved).unwrap().to_vec();
    let before = source.frames().to_vec();
    let mut restored = source.fork_detached();
    assert_eq!(restored.frames(), before);
    let Value::Object(restored_id) = restored
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .unwrap()
    else {
        panic!("restored static does not contain exception");
    };
    assert_eq!(
        restored.exception_class_name(restored_id),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.throwable_trace(restored_id),
        Some(trace.as_slice())
    );
    assert_eq!(source.run(20_000), Some(41));
    assert_eq!(restored.run(20_000), Some(41));
}

#[test]
fn null_exception_allocation_reclaims_unreachable_objects_before_throwing() {
    let mut machine = prepare(b"objectLimitNull");
    let mut collected = false;
    for _ in 0..20_000 {
        let before = machine.frames().to_vec();
        match machine.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(machine.frames(), before);
                collected = true;
            }
            Step::Advanced { .. } => {}
            Step::Uncaught(id) => {
                assert!(collected);
                assert_eq!(
                    machine.exception_class_name(id),
                    Some("java.lang.NullPointerException")
                );
                assert!(machine.object_count() < 64);
                return;
            }
            step => panic!("unexpected null-throw stop: {step:?}"),
        }
    }
    panic!("null throw did not finish");
}

#[test]
fn scheduler_uncaught_npe_does_not_stop_peers_and_v7_keeps_shared_graph() {
    let roots: &[(&[u8], &[u8])] = &[
        (b"schedulerReader", b"()I"),
        (b"schedulerThrower", b"()I"),
        (b"schedulerPublisher", b"()I"),
        (b"schedulerBusy", b"()I"),
    ];
    let program = IntProgram::prepare_scheduler_program_from_bytes(GUEST_EXCEPTION, roots)
        .expect("prepare original scheduler roots");
    let pending = || {
        let mut source = SchedulerMachine::new(program.clone()).unwrap();
        for _ in 0..20_000 {
            let thrower_done = matches!(
                source.thread_terminal_outcome(2),
                Some(SchedulerTerminalOutcome::Uncaught(_))
            );
            let published = source.static_field(b"ready", b"I") == Some(Value::Int(41));
            if thrower_done && published {
                break;
            }
            assert!(!matches!(source.step(), SchedulerStep::ExecutionFailed(_)));
        }
        source
    };
    let mut source = pending();
    let SchedulerTerminalOutcome::Uncaught(uncaught) = source
        .thread_terminal_outcome(2)
        .expect("thrower terminated")
    else {
        panic!("thrower should have uncaught guest exception");
    };
    let published = source
        .static_object_field(b"published", b"Ljava/lang/Throwable;")
        .expect("publisher did not store exception object");
    let uncaught_handle = source.thread_uncaught_exception(2).unwrap();
    assert_eq!(
        source.exception_class_name(uncaught_handle),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        source.exception_class_name(published),
        Some("java.lang.NullPointerException")
    );
    assert_ne!(uncaught.logical_id(), published.logical_id());

    let mut restored = pending();
    let restored_uncaught = restored.thread_uncaught_exception(2).unwrap();
    let restored_published = restored
        .static_object_field(b"published", b"Ljava/lang/Throwable;")
        .unwrap();
    assert_eq!(
        restored.exception_class_name(restored_uncaught),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.exception_class_name(restored_published),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.throwable_trace(restored_published),
        source.throwable_trace(published)
    );

    assert_eq!(source.run(50_000), SchedulerRunStop::Complete);
    assert_eq!(restored.run(50_000), SchedulerRunStop::Complete);
    assert_eq!(
        source.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        source.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Uncaught(uncaught))
    );
    assert_eq!(
        source.thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        source.thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
    for id in 1..=4 {
        assert_eq!(
            restored.thread_terminal_outcome(id),
            source.thread_terminal_outcome(id)
        );
    }
}
