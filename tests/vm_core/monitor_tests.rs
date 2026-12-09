// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    HostObjectHandle, IntProgram, ObjectId, PrepareErrorKind, ReferenceProgramError,
    SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
    SchedulerThreadState, Value,
};

const MONITOR_PROOF: &[u8] = include_bytes!("../fixtures/compiled/MonitorProof.class");
const OWNER_ROOTS: &[(&[u8], &[u8])] = &[
    (b"owner", b"()I"),
    (b"contender", b"()I"),
    (b"busy", b"()I"),
];
const CLEANUP_ROOTS: &[(&[u8], &[u8])] = &[
    (b"cleanupOwner", b"()I"),
    (b"contender", b"()I"),
    (b"busy", b"()I"),
];
const NULL_ROOTS: &[(&[u8], &[u8])] = &[(b"nullEnter", b"()I"), (b"busy", b"()I")];
const DEADLOCK_ROOTS: &[(&[u8], &[u8])] =
    &[(b"deadlockFirst", b"()I"), (b"deadlockSecond", b"()I")];

fn prepare(roots: &[(&[u8], &[u8])]) -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, roots)
        .expect("prepare original monitor fixture");
    SchedulerMachine::new(program).expect("create shared monitor scheduler")
}

fn static_object_id(vm: &SchedulerMachine, name: &[u8]) -> ObjectId {
    let Some(Value::Object(object)) = vm.static_field(name, b"LMonitorProof;") else {
        panic!("{name:?} does not hold a guest object")
    };
    object
}

fn static_object(vm: &SchedulerMachine, name: &[u8]) -> HostObjectHandle {
    vm.static_object_field(name, b"LMonitorProof;")
        .unwrap_or_else(|| panic!("{name:?} does not hold a guest object"))
}

fn reach_reentrant_contender_block(vm: &mut SchedulerMachine) {
    for _ in 0..10_000 {
        let lock = vm.static_field(b"lock", b"LMonitorProof;");
        let lock_id = match lock {
            Some(Value::Object(object)) => Some(object),
            _ => None,
        };
        let lock_handle = lock_id.map(|_| static_object(vm, b"lock"));
        let witness = lock_handle.is_some_and(|handle| {
            vm.monitor_owner(handle) == Some(1)
                && vm.monitor_reentry_count(handle) == Some(2)
                && vm.monitor_entry_order(handle).as_deref() == Some(&[2][..])
        }) && vm.selected_thread_id() == Some(1)
            && (1..32).contains(&vm.remaining_quantum())
            && vm
                .thread_frame_method_signature(1, 1)
                .is_some_and(|(name, _)| name == b"nested")
            && vm.static_field(b"payload", b"I") == Some(Value::Int(41));
        if witness {
            assert_eq!(
                vm.thread_state(2),
                Some(SchedulerThreadState::BlockedOnMonitor(lock_id.unwrap()))
            );
            assert_eq!(vm.ready_order().collect::<Vec<_>>(), [3]);
            return;
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. }
            | SchedulerStep::Returned { .. }
            | SchedulerStep::Uncaught { .. }
            | SchedulerStep::MonitorBlocked { .. } => {}
            SchedulerStep::ReturnedVoid { .. } => panic!("monitor root returned void"),
            SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused => {
                panic!("monitor fixture invoked a session service")
            }
            SchedulerStep::Complete | SchedulerStep::Quiescent => {
                panic!("monitor witness stopped before the blocked checkpoint")
            }
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("monitor witness failed: {failure:?}")
            }
        }
    }
    panic!("monitor witness did not reach its reentrant contention boundary");
}

fn finish(vm: &mut SchedulerMachine) -> Vec<SchedulerStep> {
    let mut steps = Vec::new();
    for _ in 0..20_000 {
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Complete => return steps,
            SchedulerStep::Quiescent => panic!("unexpected blocked scheduler quiescence"),
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("scheduler failed: {failure:?}")
            }
            step => steps.push(step),
        }
    }
    panic!("scheduler exceeded its bounded instruction window");
}

#[test]
fn contended_reentrant_monitor_wakes_the_retrying_context() {
    let mut source = prepare(OWNER_ROOTS);
    reach_reentrant_contender_block(&mut source);
    let mut restored = {
        let mut vm = prepare(OWNER_ROOTS);
        reach_reentrant_contender_block(&mut vm);
        vm
    };

    let source_steps = finish(&mut source);
    let restored_steps = finish(&mut restored);
    assert_eq!(restored_steps, source_steps);
    for (thread_id, value) in [(1, 41), (2, 41), (3, 7)] {
        assert_eq!(
            source.thread_terminal_outcome(thread_id),
            Some(SchedulerTerminalOutcome::Returned(value))
        );
        assert_eq!(
            restored.thread_terminal_outcome(thread_id),
            Some(SchedulerTerminalOutcome::Returned(value))
        );
    }
    let lock = static_object(&source, b"lock");
    assert_eq!(source.monitor_owner(lock), None);
    assert_eq!(source.monitor_reentry_count(lock), Some(0));
    assert_eq!(source.monitor_entry_order(lock).as_deref(), Some(&[][..]));
}

#[test]
fn guest_cleanup_releases_lock_before_uncaught_exception_and_null_enter_dispatches_npe() {
    let mut cleanup = prepare(CLEANUP_ROOTS);
    assert_eq!(cleanup.run(20_000), SchedulerRunStop::Complete);
    let SchedulerTerminalOutcome::Uncaught(_) = cleanup
        .thread_terminal_outcome(1)
        .expect("cleanup owner terminated")
    else {
        panic!("cleanup owner did not throw")
    };
    let object = cleanup.thread_uncaught_exception(1).unwrap();
    assert_eq!(
        cleanup.exception_class_name(object),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        cleanup.monitor_owner(static_object(&cleanup, b"lock")),
        None
    );
    assert_eq!(
        cleanup.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
    assert_eq!(
        cleanup.thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(7))
    );

    let mut null_enter = prepare(NULL_ROOTS);
    assert_eq!(null_enter.run(1_000), SchedulerRunStop::Complete);
    assert_eq!(
        null_enter.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(31))
    );
    assert_eq!(null_enter.object_count(), 1);
    let restored = null_enter;
    let saved = restored
        .static_object_field(b"saved", b"Ljava/lang/NullPointerException;")
        .expect("caught monitor NPE was not preserved in the static field");
    assert_eq!(
        restored.exception_class_name(saved),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(restored.throwable_trace(saved).unwrap().len(), 1);
}

#[test]
fn all_contexts_blocked_on_monitors_report_quiescence() {
    let mut source = prepare(DEADLOCK_ROOTS);
    let mut blocked = Vec::new();
    for _ in 0..10_000 {
        match source.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::MonitorBlocked {
                thread_id, object, ..
            } => blocked.push((thread_id, object)),
            SchedulerStep::Quiescent => break,
            SchedulerStep::Advanced { .. } => {}
            SchedulerStep::Returned { .. }
            | SchedulerStep::ReturnedVoid { .. }
            | SchedulerStep::Uncaught { .. } => {
                panic!("deadlock witness terminated before both contexts blocked")
            }
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("deadlock witness failed: {failure:?}")
            }
            SchedulerStep::Complete => panic!("live deadlock witness reported completion"),
            SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused => {
                panic!("monitor fixture invoked a session service")
            }
        }
    }
    assert_eq!(blocked.len(), 2);
    assert_eq!(source.selected_thread_id(), None);
    let first_lock = static_object_id(&source, b"firstLock");
    let second_lock = static_object_id(&source, b"secondLock");
    assert_eq!(
        source.thread_state(1),
        Some(SchedulerThreadState::BlockedOnMonitor(second_lock))
    );
    assert_eq!(
        source.thread_state(2),
        Some(SchedulerThreadState::BlockedOnMonitor(first_lock))
    );
    assert_eq!(
        source.monitor_owner(static_object(&source, b"firstLock")),
        Some(1)
    );
    assert_eq!(
        source.monitor_owner(static_object(&source, b"secondLock")),
        Some(2)
    );
    assert_eq!(source.step(), SchedulerStep::Quiescent);
}

#[test]
fn singleton_preparation_rejects_monitor_opcodes_before_execution() {
    let result = IntProgram::prepare_reference_program_from_bytes(MONITOR_PROOF, b"owner", b"()I");
    let Err(ReferenceProgramError::Prepare(error)) = result else {
        panic!("singleton mode must reject monitor bytecode during preparation");
    };
    assert_eq!(error.pc, 15);
    assert_eq!(error.kind, PrepareErrorKind::UnsupportedOpcode(0xc2));
}
