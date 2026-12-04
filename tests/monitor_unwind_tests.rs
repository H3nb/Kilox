// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    classfile::parse_class,
    execution::{
        IntProgram, PrepareError, PrepareErrorKind, ReferenceProgramError, SchedulerMachine,
        SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Value,
    },
};

const FIXTURE: &[u8] = include_bytes!("fixtures/compiled/MonitorUnwindProof.class");

fn machine(entries: &[&[u8]]) -> SchedulerMachine {
    let roots: Vec<_> = entries
        .iter()
        .map(|&entry| (b"MonitorUnwindProof".as_slice(), entry, b"()I".as_slice()))
        .collect();
    SchedulerMachine::new(
        IntProgram::prepare_scheduler_bundle_from_bytes(&[FIXTURE], &roots).unwrap(),
    )
    .unwrap()
}

#[test]
fn verifier_rejects_a_primitive_operand_at_either_monitor_instruction() {
    let class = parse_class(FIXTURE).unwrap();
    let instructions = class
        .methods
        .iter()
        .find(|member| class.utf8_bytes(member.name_index) == Some(b"hold"))
        .unwrap()
        .code
        .as_ref()
        .unwrap()
        .instructions;
    let offset = instructions.as_ptr() as usize - FIXTURE.as_ptr() as usize;
    for (opcode, preceding) in [(0xc2, 0x4b), (0xc3, 0x2a)] {
        let pc = instructions
            .iter()
            .position(|&byte| byte == opcode)
            .unwrap();
        assert_eq!(instructions[pc - 1], preceding);
        let mut input = FIXTURE.to_vec();
        // Isolate the operand type check even when replacing astore adds a word.
        input[offset - 8..offset - 6].copy_from_slice(&3u16.to_be_bytes());
        input[offset + pc - 1] = 0x03; // iconst_0
        assert_eq!(
            IntProgram::prepare_scheduler_bundle_from_bytes(
                &[&input],
                &[
                    (b"MonitorUnwindProof", b"holder", b"()I"),
                    (b"MonitorUnwindProof", b"contender", b"()I")
                ],
            )
            .unwrap_err(),
            ReferenceProgramError::Prepare(PrepareError {
                pc,
                kind: PrepareErrorKind::TypeMismatch
            })
        );
    }
}

#[test]
fn static_method_shares_the_class_monitor_and_unwinds_only_exited_claims() {
    let mut vm = machine(&[b"holder", b"contender"]);
    let mut contended = false;
    for _ in 0..2_000 {
        if let SchedulerStep::MonitorBlocked { thread_id: 2, .. } = vm.step() {
            contended = true;
            break;
        }
    }
    assert!(
        contended,
        "the static method must contend on the class mirror"
    );
    let mirror = vm
        .static_object_field(b"mirror", b"Ljava/lang/Object;")
        .unwrap();
    assert_eq!(vm.monitor_owner(mirror), Some(1));
    assert_eq!(vm.monitor_reentry_count(mirror), Some(2)); // static method + block
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = vm.checkpoint().unwrap();
        let mut restored = machine(&[b"holder", b"contender"]);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
    }
    let mut restored = vm;
    let mirror = restored
        .static_object_field(b"mirror", b"Ljava/lang/Object;")
        .unwrap();
    for _ in 0..2_000 {
        if restored.static_field(b"caught", b"I") == Some(Value::Int(1)) {
            break;
        }
        restored.step();
    }
    assert_eq!(restored.static_field(b"caught", b"I"), Some(Value::Int(1)));
    // The scheduler-owned notify() fault unwound two nested static calls.
    assert_eq!(restored.monitor_owner(mirror), Some(1));
    assert_eq!(restored.monitor_reentry_count(mirror), Some(2));
    assert!(matches!(
        restored.thread_state(2),
        Some(SchedulerThreadState::BlockedOnMonitor(_))
    ));
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    let exception = restored.thread_uncaught_exception(1).unwrap();
    assert_eq!(
        restored.exception_class_name(exception),
        Some("java.lang.IllegalMonitorStateException")
    );
    assert_eq!(
        restored.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(restored.monitor_owner(mirror), None);
}

#[test]
fn notify_then_notify_all_restore_reentrant_claims_one_waiter_at_a_time() {
    let mut vm = machine(&[b"waitOne", b"waitTwo", b"notifier"]);
    let mut observed_resumption = false;
    for _ in 0..3_000 {
        let step = vm.step();
        if vm.static_field(b"resumed", b"I") == Some(Value::Int(1)) {
            let lock = vm
                .static_object_field(b"WAIT", b"LMonitorUnwindProof;")
                .unwrap();
            assert!(matches!(vm.monitor_owner(lock), Some(1 | 2)));
            assert_eq!(vm.monitor_reentry_count(lock), Some(2));
            observed_resumption = true;
            break;
        }
        assert!(!matches!(
            step,
            SchedulerStep::ExecutionFailed(_) | SchedulerStep::Complete
        ));
    }
    assert!(observed_resumption);
    assert_eq!(vm.run(3_000), SchedulerRunStop::Complete);
    for (thread, value) in [(1, 43), (2, 44), (3, 45)] {
        assert_eq!(
            vm.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(value))
        );
    }
    assert_eq!(vm.static_field(b"resumed", b"I"), Some(Value::Int(2)));
}
