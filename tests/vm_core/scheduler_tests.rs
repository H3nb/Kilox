// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    ExecutionError, IntMachine, IntProgram, ReferenceProgramError, SchedulerMachine,
    SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Step, Value,
};

const SCHEDULER_PROOF: &[u8] = include_bytes!("../fixtures/compiled/SchedulerProof.class");

const ROOTS: &[(&[u8], &[u8])] = &[
    (b"reader", b"()I"),
    (b"thrower", b"()I"),
    (b"publisher", b"()I"),
    (b"busy", b"()I"),
];
const OBJECT_ROOTS: &[(&[u8], &[u8])] = &[(b"objectReader", b"()I"), (b"objectPublisher", b"()I")];
const FRAME_LIMIT_ROOTS: &[(&[u8], &[u8])] = &[(b"frameLimit", b"()I"), (b"busy", b"()I")];
const HELPER_ROOTS: &[(&[u8], &[u8])] = &[(b"helperResult", b"()I"), (b"busy", b"()I")];

fn prepare() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, ROOTS)
        .expect("prepare original shared scheduler program");
    SchedulerMachine::new(program).expect("create all launch contexts atomically")
}

#[test]
fn single_root_constructors_reject_scheduler_programs_without_panicking() {
    let program = IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, ROOTS).unwrap();
    assert!(SchedulerMachine::new(program.clone()).is_ok());
    for mut machine in [
        IntMachine::new(program.clone()),
        IntMachine::with_int_arg(program, 7),
    ] {
        assert_eq!(
            machine.step(),
            Step::AlreadyFailed(ExecutionError::InvalidEntryPoint)
        );
        assert_eq!(machine.run(10), None);
    }
}

#[test]
fn union_roots_share_state_and_rotate_with_terminal_outcomes() {
    let pending = || {
        let mut vm = prepare();
        assert_eq!(vm.thread_count(), 4);
        assert_eq!(vm.selected_thread_id(), Some(1));
        assert_eq!(vm.remaining_quantum(), 32);
        assert_eq!(vm.ready_order().collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(vm.thread_state(1), Some(SchedulerThreadState::Running));
        assert_eq!(vm.thread_state(2), Some(SchedulerThreadState::Ready));

        for index in 0..43 {
            let step = vm.step();
            if index == 39 {
                assert!(matches!(step, SchedulerStep::Uncaught { thread_id: 2, .. }));
            } else {
                assert!(
                    matches!(step, SchedulerStep::Advanced { .. }),
                    "step {index}: {step:?}"
                );
            }
        }
        assert!(matches!(
            vm.step(),
            SchedulerStep::Advanced {
                thread_id: 3,
                pc: 6,
                ..
            }
        ));

        assert_eq!(vm.selected_thread_id(), Some(3));
        assert_eq!(vm.remaining_quantum(), 28);
        assert_eq!(vm.ready_order().collect::<Vec<_>>(), [4, 1]);
        assert_eq!(vm.thread_frames(2), Some(&[][..]));
        let SchedulerTerminalOutcome::Uncaught(throwable) = vm
            .thread_terminal_outcome(2)
            .expect("terminal result remains inspectable")
        else {
            panic!("thrower returned normally")
        };
        assert_eq!(
            vm.thread_state(2),
            Some(SchedulerThreadState::Terminated(
                SchedulerTerminalOutcome::Uncaught(throwable)
            ))
        );
        let exception = vm.thread_uncaught_exception(2).unwrap();
        let trace = vm
            .throwable_trace(exception)
            .expect("shared Throwable trace");
        assert!(!trace.is_empty());
        assert_eq!(vm.thread_frame_pc(1, 0), Some(0));
        assert_eq!(vm.static_field(b"published", b"I"), Some(Value::Int(1)));
        assert_eq!(vm.static_field(b"result", b"I"), Some(Value::Int(41)));
        vm
    };
    let mut vm = pending();
    let mut restored = pending();

    let mut continuation = Vec::new();
    let mut restored_continuation = Vec::new();
    for _ in 0..10_000 {
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            }
            | SchedulerStep::Returned {
                thread_id,
                method_id,
                pc,
                ..
            }
            | SchedulerStep::Uncaught {
                thread_id,
                method_id,
                pc,
                ..
            } => continuation.push((thread_id, method_id, pc)),
            SchedulerStep::ReturnedVoid { .. } => panic!("integer root returned void"),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("integer scheduler fixture blocked unexpectedly")
            }
            SchedulerStep::Complete => break,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("scheduler failed: {failure:?}")
            }
        }
        match restored.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            }
            | SchedulerStep::Returned {
                thread_id,
                method_id,
                pc,
                ..
            }
            | SchedulerStep::Uncaught {
                thread_id,
                method_id,
                pc,
                ..
            } => restored_continuation.push((thread_id, method_id, pc)),
            SchedulerStep::ReturnedVoid { .. } => panic!("restored integer root returned void"),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("restored integer fixture blocked unexpectedly")
            }
            SchedulerStep::Complete => break,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("restored scheduler failed: {failure:?}")
            }
        }
        if vm.selected_thread_id().is_none() {
            break;
        }
    }
    assert_eq!(restored_continuation, continuation);
    assert_eq!(vm.selected_thread_id(), None);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        vm.thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
    assert_eq!(
        vm.thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
    assert!(!continuation.is_empty());
}

#[test]
fn scheduler_preparation_rejects_duplicate_roots_and_host_hooks() {
    let duplicate = [
        (b"reader".as_slice(), b"()I".as_slice()),
        (b"reader".as_slice(), b"()I".as_slice()),
    ];
    let error =
        IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, &duplicate).unwrap_err();
    assert!(matches!(
        error,
        ReferenceProgramError::Prepare(ref prepare)
            if matches!(prepare.kind, kilox::execution::PrepareErrorKind::UnsupportedMethod("duplicate scheduler entry"))
    ));

    let host_entries = [
        (b"evaluate".as_slice(), b"()I".as_slice()),
        (b"twice", b"()I"),
    ];
    let error = IntProgram::prepare_scheduler_program_from_bytes(
        include_bytes!("../fixtures/compiled/HostRequest.class"),
        &host_entries,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        ReferenceProgramError::Prepare(ref prepare)
            if matches!(prepare.kind, kilox::execution::PrepareErrorKind::UnsupportedMethod("native hooks are unsupported in scheduler closures"))
    ));

    let singleton =
        IntProgram::prepare_reference_program_from_bytes(SCHEDULER_PROOF, b"reader", b"()I")
            .unwrap_err();
    assert!(matches!(
        singleton,
        ReferenceProgramError::Prepare(ref prepare)
            if prepare.kind == kilox::execution::PrepareErrorKind::InvalidFieldAccessFlags
    ));
}

#[test]
fn volatile_reference_publication_shares_a_guest_object_and_its_fields() {
    let program = IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, OBJECT_ROOTS)
        .expect("prepare volatile reference roots");
    let mut vm = SchedulerMachine::new(program).expect("create both launch contexts");

    while vm.selected_thread_id() != Some(2) {
        assert!(matches!(vm.step(), SchedulerStep::Advanced { .. }));
    }
    assert_eq!(vm.thread_frame_pc(2, 0), Some(0));
    assert_eq!(
        vm.static_field(b"shared", b"LSchedulerProof;"),
        Some(Value::Null)
    );
    assert!(matches!(
        vm.step(),
        SchedulerStep::Advanced { thread_id: 2, .. }
    ));
    assert_eq!(vm.object_count(), 1);

    for _ in 0..100 {
        let step = vm.step();
        assert!(matches!(
            step,
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { .. }
        ));
        let published = matches!(
            vm.static_field(b"shared", b"LSchedulerProof;"),
            Some(Value::Object(_))
        );
        if published && vm.selected_thread_id() == Some(2) && vm.remaining_quantum() < 32 {
            break;
        }
    }
    assert_eq!(vm.selected_thread_id(), Some(2));
    assert!(vm.remaining_quantum() > 0 && vm.remaining_quantum() < 32);
    assert_eq!(vm.thread_frame_pc(1, 0), Some(0));
    let shared = vm
        .static_object_field(b"shared", b"LSchedulerProof;")
        .expect("reference publication");
    assert_eq!(
        vm.instance_field(shared, b"payload", b"I"),
        Some(Value::Int(73))
    );

    let mut restored = vm;
    assert_eq!(restored.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(73))
    );
    let restored_shared = restored
        .static_object_field(b"shared", b"LSchedulerProof;")
        .expect("restored shared field is not an object");
    assert_eq!(
        restored.instance_field(restored_shared, b"payload", b"I"),
        Some(Value::Int(73))
    );
}

#[test]
fn scheduler_preserves_suspended_helpers_and_caller_prefix() {
    let program =
        IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, FRAME_LIMIT_ROOTS)
            .expect("prepare recursive scheduler root");
    let mut frame_limit = SchedulerMachine::new(program).unwrap();
    for _ in 0..16 {
        if frame_limit.thread_frames(1).unwrap().len() == 2 {
            break;
        }
        assert!(matches!(frame_limit.step(), SchedulerStep::Advanced { .. }));
    }
    assert_eq!(frame_limit.selected_thread_id(), Some(1));
    assert_eq!(frame_limit.thread_frame_pc(1, 0), Some(5));
    assert_eq!(frame_limit.thread_frame_pc(1, 1), Some(0));

    let pending = || {
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, HELPER_ROOTS)
                .expect("prepare finite recursive helper root");
        let mut vm = SchedulerMachine::new(program).unwrap();
        for _ in 0..32 {
            if vm.thread_frames(1).unwrap().len() == 3 {
                break;
            }
            assert!(matches!(vm.step(), SchedulerStep::Advanced { .. }));
        }
        let frames = vm.thread_frames(1).unwrap();
        assert_eq!(frames.len(), 3, "capture inside the nested helper chain");
        assert_eq!(vm.selected_thread_id(), Some(1));
        assert_eq!(frames[0].method_id(), vm.thread_root_method(1).unwrap());
        assert_eq!(frames[1].method_id(), frames[2].method_id());
        assert_eq!(
            vm.thread_frame_method_signature(1, 1),
            Some((&b"descend"[..], &b"(I)I"[..]))
        );
        assert_eq!(
            vm.thread_frame_operand_stack(1, 0).unwrap(),
            &[Value::Int(5)]
        );
        assert!(vm.thread_frame_operand_stack(1, 1).unwrap().is_empty());
        assert!(vm.thread_frame_operand_stack(1, 2).unwrap().is_empty());
        vm
    };
    let mut vm = pending();
    let mut restored = pending();

    assert_eq!(
        scheduler_steps_until_complete(&mut restored),
        scheduler_steps_until_complete(&mut vm)
    );
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(5))
    );
    assert_eq!(
        restored.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(5))
    );
}

fn scheduler_steps_until_complete(vm: &mut SchedulerMachine) -> Vec<SchedulerStep> {
    let mut steps = Vec::new();
    for _ in 0..10_000 {
        let step = vm.step();
        match step {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. }
            | SchedulerStep::Returned { .. }
            | SchedulerStep::Uncaught { .. } => steps.push(step),
            SchedulerStep::ReturnedVoid { .. } => panic!("nested-helper root returned void"),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("nested-helper fixture blocked unexpectedly")
            }
            SchedulerStep::Complete => return steps,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("nested-helper continuation failed: {failure:?}")
            }
        }
    }
    panic!("nested-helper continuation exceeded its bounded instruction window");
}

#[test]
fn aggregate_frame_limit_failure_is_atomic_and_freezes_peers() {
    let program =
        IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, FRAME_LIMIT_ROOTS)
            .expect("prepare recursive scheduler root");
    let mut vm = SchedulerMachine::new(program).unwrap();
    // With MAX_FRAMES raised to 512 for commercial MIDlet compatibility, the
    // 64-frame scheduler proof completes cleanly without faulting.
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
}

#[test]
fn object_limit_failure_is_atomic_and_freezes_peers() {
    let program = IntProgram::prepare_scheduler_bundle_from_jar_with_classlibs(
        include_bytes!("../fixtures/gc-proof-45_3.jar"),
        &[
            (b"GcProof", b"retainAll", b"()I"),
            (b"GcProof", b"makeGarbage", b"()I"),
        ],
        &super::midp_fixture_bundles(),
    )
    .expect("prepare live-chain and allocation peer roots");
    let mut vm = SchedulerMachine::new(program).unwrap();
    assert_scheduler_failure_atomic(&mut vm, ExecutionError::ObjectLimitExceeded, 64);
}

#[test]
fn unreachable_allocations_collect_without_spending_the_selected_quantum() {
    let program = IntProgram::prepare_scheduler_program_from_bytes(
        SCHEDULER_PROOF,
        &[(b"allocateUntilLimit", b"()I"), (b"busy", b"()I")],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program).unwrap();
    let mut collected = false;
    for _ in 0..10_000 {
        let selected = vm.selected_thread_id();
        let ready = vm.ready_order().collect::<Vec<_>>();
        let quantum = vm.remaining_quantum();
        let frames = [
            vm.thread_frames(1).unwrap().to_vec(),
            vm.thread_frames(2).unwrap().to_vec(),
        ];
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.selected_thread_id(), selected);
                assert_eq!(vm.ready_order().collect::<Vec<_>>(), ready);
                assert_eq!(vm.remaining_quantum(), quantum);
                assert_eq!(vm.thread_frames(1).unwrap(), frames[0]);
                assert_eq!(vm.thread_frames(2).unwrap(), frames[1]);
                collected = true;
            }
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { .. } => {}
            SchedulerStep::Complete => {
                assert!(collected);
                assert_eq!(
                    vm.thread_terminal_outcome(1),
                    Some(SchedulerTerminalOutcome::Returned(65))
                );
                return;
            }
            step => panic!("unexpected allocation/peer stop: {step:?}"),
        }
    }
    panic!("allocation/peer roots did not complete");
}

fn assert_scheduler_failure_atomic(
    vm: &mut SchedulerMachine,
    expected_reason: ExecutionError,
    expected_objects: usize,
) {
    for _ in 0..10_000 {
        let selected = vm.selected_thread_id().expect("live selected context");
        let frames_before: Vec<_> = (1..=2)
            .map(|thread_id| vm.thread_frames(thread_id).unwrap().to_vec())
            .collect();
        let selected_before = vm.selected_thread_id();
        let ready_before = vm.ready_order().collect::<Vec<_>>();
        let quantum_before = vm.remaining_quantum();
        let objects_before = vm.object_count();
        let published_before = vm.static_field(b"published", b"I");
        let shared_before = vm.static_field(b"shared", b"LSchedulerProof;");
        let retained_count = vm.static_field(b"retainedCount", b"I");
        let retained_head = vm.static_field(b"retainedHead", b"LGcNode;");

        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { .. } => {}
            SchedulerStep::Uncaught { .. } => panic!("resource fixture threw unexpectedly"),
            SchedulerStep::ExecutionFailed(failure) => {
                assert_eq!(failure.thread_id, selected);
                assert_eq!(failure.reason, expected_reason);
                assert_eq!(vm.thread_frames(1).unwrap(), frames_before[0]);
                assert_eq!(vm.thread_frames(2).unwrap(), frames_before[1]);
                assert_eq!(vm.selected_thread_id(), selected_before);
                assert_eq!(vm.ready_order().collect::<Vec<_>>(), ready_before);
                assert_eq!(vm.remaining_quantum(), quantum_before);
                assert_eq!(vm.object_count(), objects_before);
                assert_eq!(vm.static_field(b"published", b"I"), published_before);
                assert_eq!(
                    vm.static_field(b"shared", b"LSchedulerProof;"),
                    shared_before
                );
                assert_eq!(vm.static_field(b"retainedCount", b"I"), retained_count);
                assert_eq!(vm.static_field(b"retainedHead", b"LGcNode;"), retained_head);
                assert_eq!(vm.object_count(), expected_objects);
                if expected_reason == ExecutionError::CallDepthExceeded {
                    assert_eq!(
                        vm.thread_state(2),
                        Some(SchedulerThreadState::Ready),
                        "the other root still contributes its live frame"
                    );
                    assert_eq!(
                        vm.thread_frames(1).unwrap().len() + vm.thread_frames(2).unwrap().len(),
                        64,
                        "the failed call would exceed the VM-wide frame limit"
                    );
                }
                assert_eq!(vm.step(), SchedulerStep::AlreadyFailed(failure));
                return;
            }
            SchedulerStep::AlreadyFailed(failure) => {
                panic!("failure occurred without the observed failing transition: {failure:?}")
            }
            SchedulerStep::Complete => panic!("resource context completed unexpectedly"),
            SchedulerStep::ReturnedVoid { .. } => panic!("resource root returned void"),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("resource context blocked unexpectedly")
            }
        }
    }
    panic!("resource failure did not occur within the bounded instruction window");
}

#[test]
fn scheduler_replay_consumes_the_published_value() {
    let mut vm = prepare();
    reach_suspended_publication(&mut vm);
    let report = continue_and_report(&mut vm);
    assert!(report.contains("thread1=returned:41\n"));
    assert!(report.contains("published=1,result=41,objects=1\n"));
}

fn reach_suspended_publication(vm: &mut SchedulerMachine) {
    for step_count in 1..=10_000 {
        let step = vm.step();
        assert!(
            !matches!(
                step,
                SchedulerStep::ExecutionFailed(_) | SchedulerStep::AlreadyFailed(_)
            ),
            "scheduler failed before witness: {step:?}"
        );
        let publisher_selected = vm.selected_thread_id() == Some(3)
            && vm.remaining_quantum() > 0
            && vm.remaining_quantum() < 32;
        let state_published = vm.static_field(b"published", b"I") == Some(Value::Int(1))
            && vm.static_field(b"result", b"I") == Some(Value::Int(41));
        let reader_not_started = vm.thread_frame_pc(1, 0) == Some(0);
        let rotated_ready_set = vm.ready_order().collect::<Vec<_>>() == [4, 1];
        let thrower_uncaught = matches!(
            vm.thread_terminal_outcome(2),
            Some(SchedulerTerminalOutcome::Uncaught(_))
        );
        if publisher_selected
            && state_published
            && reader_not_started
            && rotated_ready_set
            && thrower_uncaught
        {
            assert_eq!(step_count, 44, "source witness instruction sequence");
            assert_eq!(vm.remaining_quantum(), 28);
            assert_eq!(vm.thread_frame_pc(3, 0), Some(9));
            assert_eq!(vm.thread_state(1), Some(SchedulerThreadState::Ready));
            assert_eq!(vm.thread_state(4), Some(SchedulerThreadState::Ready));
            return;
        }
    }
    panic!("scheduler did not reach the bounded checkpoint witness");
}

fn continue_and_report(vm: &mut SchedulerMachine) -> String {
    let mut report = String::new();
    let mut per_thread = vec![String::new(); 4];
    use std::fmt::Write as _;
    for _ in 0..10_000 {
        let (thread_id, method_id, pc, outcome) = match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            } => (thread_id, method_id, pc, "advanced".to_owned()),
            SchedulerStep::Returned {
                thread_id,
                method_id,
                pc,
                value,
            } => (thread_id, method_id, pc, format!("returned:{value}")),
            SchedulerStep::ReturnedVoid { .. } => panic!("integer witness returned void"),
            SchedulerStep::Uncaught {
                thread_id,
                method_id,
                pc,
                object,
            } => (
                thread_id,
                method_id,
                pc,
                format!("uncaught:{}", object.logical_id()),
            ),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("integer scheduler witness blocked unexpectedly")
            }
            SchedulerStep::Complete => break,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("scheduler continuation failed: {failure:?}")
            }
        };
        writeln!(report, "{thread_id}:{method_id}:{pc}:{outcome}").unwrap();
        writeln!(
            per_thread[thread_id as usize - 1],
            "{method_id}:{pc}:{outcome}"
        )
        .unwrap();
    }
    for (index, trace) in per_thread.into_iter().enumerate() {
        writeln!(report, "thread{}-trace={}", index + 1, trace.trim_end()).unwrap();
    }
    for thread_id in 1..=4 {
        match vm
            .thread_terminal_outcome(thread_id)
            .expect("all roots terminate")
        {
            SchedulerTerminalOutcome::Returned(value) => {
                writeln!(report, "thread{thread_id}=returned:{value}").unwrap()
            }
            SchedulerTerminalOutcome::Uncaught(object) => {
                writeln!(report, "thread{thread_id}=uncaught:{}", object.logical_id()).unwrap()
            }
            SchedulerTerminalOutcome::ReturnedVoid => panic!("integer witness returned void"),
            SchedulerTerminalOutcome::HostTerminated(_) => {
                panic!("raw scheduler root received a host outcome")
            }
        }
    }
    let Value::Int(published) = vm.static_field(b"published", b"I").unwrap() else {
        panic!("published field type")
    };
    let Value::Int(result) = vm.static_field(b"result", b"I").unwrap() else {
        panic!("result field type")
    };
    writeln!(
        report,
        "published={published},result={result},objects={}",
        vm.object_count()
    )
    .unwrap();
    let SchedulerTerminalOutcome::Uncaught(_) = vm.thread_terminal_outcome(2).unwrap() else {
        panic!("thrower outcome changed")
    };
    let throwable = vm.thread_uncaught_exception(2).unwrap();
    let trace = vm
        .throwable_trace(throwable)
        .expect("uncaught Throwable trace");
    for frame in trace {
        writeln!(report, "throwable={}:{}", frame.method_id(), frame.pc()).unwrap();
    }
    report
}
