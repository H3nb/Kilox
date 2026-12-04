// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::fs::{self, File};
#[cfg(feature = "legacy-checkpoint")]
use std::io::Write as _;
#[cfg(feature = "legacy-checkpoint")]
use std::path::{Path, PathBuf};
#[cfg(feature = "legacy-checkpoint")]
use std::process::{Command, Output};
#[cfg(feature = "legacy-checkpoint")]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::execution::{
    ExecutionError, IntProgram, ReferenceProgramError, SchedulerMachine, SchedulerRunStop,
    SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Value,
};

const SCHEDULER_PROOF: &[u8] = include_bytes!("fixtures/compiled/SchedulerProof.class");

const ROOTS: &[(&[u8], &[u8])] = &[
    (b"reader", b"()I"),
    (b"thrower", b"()I"),
    (b"publisher", b"()I"),
    (b"busy", b"()I"),
];
const OBJECT_ROOTS: &[(&[u8], &[u8])] = &[(b"objectReader", b"()I"), (b"objectPublisher", b"()I")];
const FRAME_LIMIT_ROOTS: &[(&[u8], &[u8])] = &[(b"frameLimit", b"()I"), (b"busy", b"()I")];
const HELPER_ROOTS: &[(&[u8], &[u8])] = &[(b"helperResult", b"()I"), (b"busy", b"()I")];

#[cfg(feature = "legacy-checkpoint")]
struct TempDir(PathBuf);

#[cfg(feature = "legacy-checkpoint")]
impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kilox-w17-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).expect("create unique test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "legacy-checkpoint")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn prepare() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, ROOTS)
        .expect("prepare original shared scheduler program");
    SchedulerMachine::new(program).expect("create all launch contexts atomically")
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = vm.checkpoint().expect("version-7 whole scheduler image");
        let mut restored = prepare();
        restored
            .restore_checkpoint(&image)
            .expect("validate and atomically restore scheduler image");
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
        include_bytes!("fixtures/compiled/HostRequest.class"),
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
fn volatile_reference_publication_shares_guest_heap_and_checkpoint_graph() {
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
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(
        vm.checkpoint(),
        Err(CheckpointError::UnsupportedState),
        "an uninitialized allocation cannot disappear into a checkpoint"
    );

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

    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = vm.checkpoint().expect("whole shared object graph encodes");
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, OBJECT_ROOTS)
                .expect("prepare equivalent restore target");
        let mut restored = SchedulerMachine::new(program).unwrap();
        let mut dangling_reference = image.clone();
        let static_offsets = scheduler_static_value_offsets(&dangling_reference);
        assert_eq!(dangling_reference[static_offsets[2]], 3);
        dangling_reference[static_offsets[2] + 1..static_offsets[2] + 3]
            .copy_from_slice(&u16::MAX.to_be_bytes());
        rechecksum(&mut dangling_reference);
        let mut before_invalid_restore = SchedulerMachine::new(
            IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, OBJECT_ROOTS)
                .unwrap(),
        )
        .unwrap();
        assert!(matches!(
            before_invalid_restore.run(3),
            SchedulerRunStop::BudgetExhausted
        ));
        let target_before = before_invalid_restore.checkpoint().unwrap();
        assert_eq!(
            before_invalid_restore.restore_checkpoint(&dangling_reference),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(before_invalid_restore.checkpoint().unwrap(), target_before);
        assert!(matches!(
            before_invalid_restore.step(),
            SchedulerStep::Advanced { .. }
        ));

        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
fn scheduler_checkpoint_restores_suspended_helpers_and_caller_prefix() {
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
    #[cfg(feature = "legacy-checkpoint")]
    frame_limit
        .checkpoint()
        .expect("the reported suspended call is a supported safepoint");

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
        assert_eq!(frames[0].operand_stack(), &[Value::Int(5)]);
        assert!(frames[1].operand_stack().is_empty());
        assert!(frames[2].operand_stack().is_empty());
        vm
    };
    let mut vm = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = vm.checkpoint().expect("suspended caller prefix is valid");
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(SCHEDULER_PROOF, HELPER_ROOTS)
                .expect("prepare equivalent nested-helper restore target");
        let mut restored = SchedulerMachine::new(program).unwrap();
        restored
            .restore_checkpoint(&image)
            .expect("validate nested suspended callers before restore");
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        include_bytes!("fixtures/gc-proof-45_3.jar"),
        &[
            (b"GcProof", b"retainAll", b"()I"),
            (b"GcProof", b"makeGarbage", b"()I"),
        ],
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
                #[cfg(feature = "legacy-checkpoint")]
                assert_eq!(vm.checkpoint(), Err(CheckpointError::UnsupportedState));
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
    stop_at_checkpoint_witness(&mut vm);
    let report = continue_and_report(&mut vm);
    assert!(report.contains("thread1=returned:41\n"));
    assert!(report.contains("published=1,result=41,objects=1\n"));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn scheduler_checkpoint_continues_in_fresh_process_and_consumes_saved_value() {
    let directory = TempDir::new();
    let image_path = directory.path().join("scheduler.bin");
    let alternate_path = directory.path().join("scheduler-altered.bin");
    let report_a = directory.path().join("a.txt");
    let report_b = directory.path().join("b.txt");
    let report_c = directory.path().join("c.txt");

    let a = run_worker("A", &image_path, &report_a);
    assert_success(&a, "scheduler producer A");
    let baseline = fs::read(&report_a).expect("A report after A exited");
    let mut alternate = fs::read(&image_path).expect("closed checkpoint after A exited");
    alter_saved_result_and_rechecksum(&mut alternate, 99);
    fs::write(&alternate_path, alternate).expect("write valid altered scheduler image");

    // A exits before this VM-free supervisor starts B.
    let b = run_worker("B", &image_path, &report_b);
    assert_success(&b, "scheduler restorer B");
    assert_eq!(
        fs::read(&report_b).expect("B report after B exited"),
        baseline,
        "restored global continuation must match uninterrupted A"
    );

    let c = run_worker("C", &alternate_path, &report_c);
    assert_success(&c, "altered-state restorer C");
    let changed = fs::read_to_string(&report_c).expect("C report after C exited");
    assert!(changed.contains("thread1=returned:99\n"));
    assert!(changed.contains("published=1,result=99,objects=1\n"));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn scheduler_process_worker() {
    let Ok(role) = std::env::var("KILOX_W17_ROLE") else {
        return;
    };
    let image_path = PathBuf::from(std::env::var_os("KILOX_W17_IMAGE").unwrap());
    let report_path = PathBuf::from(std::env::var_os("KILOX_W17_REPORT").unwrap());
    match role.as_str() {
        "A" => {
            let mut vm = prepare();
            stop_at_checkpoint_witness(&mut vm);
            let image = vm
                .checkpoint()
                .expect("encode eligible whole-scheduler image");
            let mut file = File::create(image_path).expect("create scheduler image");
            file.write_all(&image)
                .expect("write complete scheduler image");
            file.sync_all().expect("flush scheduler image before close");
            drop(file);
            fs::write(report_path, continue_and_report(&mut vm))
                .expect("write A continuation after closing image");
        }
        "B" => {
            let mut vm = prepare();
            vm.restore_checkpoint(&fs::read(image_path).expect("read A scheduler image"))
                .expect("restore exact A scheduler state in fresh process");
            fs::write(report_path, continue_and_report(&mut vm))
                .expect("write restored B continuation");
        }
        "C" => {
            let mut vm = prepare();
            vm.restore_checkpoint(&fs::read(image_path).expect("read altered scheduler image"))
                .expect("restore valid changed saved state in fresh process");
            fs::write(report_path, continue_and_report(&mut vm))
                .expect("write altered C continuation");
        }
        other => panic!("unknown scheduler worker role {other}"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn scheduler_restore_rejects_hostile_images_without_changing_target() {
    let mut source = prepare();
    stop_at_checkpoint_witness(&mut source);
    let valid = source.checkpoint().unwrap();
    let offsets = scheduler_offsets(&valid);

    let mut corrupt_checksum = valid.clone();
    corrupt_checksum[25] ^= 1;
    let mut truncated = valid.clone();
    truncated.pop();

    let mut invalid_pc = valid.clone();
    invalid_pc[offsets.publisher_pc..offsets.publisher_pc + 2]
        .copy_from_slice(&u16::MAX.to_be_bytes());
    rechecksum(&mut invalid_pc);

    let mut duplicate_ready = valid.clone();
    let first_ready = u64::from_be_bytes(
        duplicate_ready[offsets.ready_ids[0]..offsets.ready_ids[0] + 8]
            .try_into()
            .unwrap(),
    );
    duplicate_ready[offsets.ready_ids[1]..offsets.ready_ids[1] + 8]
        .copy_from_slice(&first_ready.to_be_bytes());
    rechecksum(&mut duplicate_ready);

    let mut missing_ready = valid.clone();
    missing_ready.drain(offsets.ready_ids[1]..offsets.ready_ids[1] + 8);
    let payload_len = missing_ready.len() - 20;
    missing_ready[12..16].copy_from_slice(&(payload_len as u32).to_be_bytes());
    missing_ready[offsets.ready_count..offsets.ready_count + 2]
        .copy_from_slice(&1u16.to_be_bytes());
    rechecksum(&mut missing_ready);

    let mut missing_selected = valid.clone();
    missing_selected[offsets.selected..offsets.selected + 8].copy_from_slice(&0u64.to_be_bytes());
    rechecksum(&mut missing_selected);

    let mut wrong_identity = valid.clone();
    wrong_identity[offsets.first_root_name] ^= 1;
    rechecksum(&mut wrong_identity);

    let mut dangling_throwable = valid.clone();
    dangling_throwable[offsets.uncaught_object..offsets.uncaught_object + 2]
        .copy_from_slice(&u16::MAX.to_be_bytes());
    rechecksum(&mut dangling_throwable);

    let mut too_many_threads = valid.clone();
    too_many_threads[offsets.context_count..offsets.context_count + 2]
        .copy_from_slice(&65u16.to_be_bytes());
    rechecksum(&mut too_many_threads);

    let mut too_many_frames = valid.clone();
    too_many_frames[offsets.publisher_frame_count..offsets.publisher_frame_count + 2]
        .copy_from_slice(&513u16.to_be_bytes());
    rechecksum(&mut too_many_frames);

    let mut old_format_v2 = valid.clone();
    old_format_v2[8..10].copy_from_slice(&2u16.to_be_bytes());
    rechecksum(&mut old_format_v2);
    let mut old_format_v3 = valid.clone();
    old_format_v3[8..10].copy_from_slice(&3u16.to_be_bytes());
    rechecksum(&mut old_format_v3);
    let mut old_format_v4 = valid.clone();
    old_format_v4[8..10].copy_from_slice(&4u16.to_be_bytes());
    rechecksum(&mut old_format_v4);
    let mut old_format_v5 = valid.clone();
    old_format_v5[8..10].copy_from_slice(&5u16.to_be_bytes());
    rechecksum(&mut old_format_v5);
    let mut old_runtime_v2 = valid.clone();
    old_runtime_v2[10..12].copy_from_slice(&2u16.to_be_bytes());
    rechecksum(&mut old_runtime_v2);
    let mut old_runtime_v3 = valid.clone();
    old_runtime_v3[10..12].copy_from_slice(&3u16.to_be_bytes());
    rechecksum(&mut old_runtime_v3);
    let mut old_runtime_v4 = valid.clone();
    old_runtime_v4[10..12].copy_from_slice(&4u16.to_be_bytes());
    rechecksum(&mut old_runtime_v4);
    let mut old_runtime_v5 = valid.clone();
    old_runtime_v5[10..12].copy_from_slice(&5u16.to_be_bytes());
    rechecksum(&mut old_runtime_v5);

    let cases = [
        (corrupt_checksum, CheckpointError::ChecksumMismatch),
        (truncated, CheckpointError::InvalidLength),
        (invalid_pc, CheckpointError::InvalidFrame),
        (duplicate_ready, CheckpointError::InvalidEncoding),
        (missing_ready, CheckpointError::InvalidEncoding),
        (missing_selected, CheckpointError::InvalidEncoding),
        (wrong_identity, CheckpointError::ProgramMismatch),
        (dangling_throwable, CheckpointError::InvalidObjectGraph),
        (too_many_threads, CheckpointError::InputTooLarge),
        (too_many_frames, CheckpointError::InputTooLarge),
        (old_format_v2, CheckpointError::UnsupportedFormatVersion),
        (old_format_v3, CheckpointError::UnsupportedFormatVersion),
        (old_format_v4, CheckpointError::UnsupportedFormatVersion),
        (old_format_v5, CheckpointError::UnsupportedFormatVersion),
        (old_runtime_v2, CheckpointError::UnsupportedRuntimeVersion),
        (old_runtime_v3, CheckpointError::UnsupportedRuntimeVersion),
        (old_runtime_v4, CheckpointError::UnsupportedRuntimeVersion),
        (old_runtime_v5, CheckpointError::UnsupportedRuntimeVersion),
    ];

    let mut target = prepare();
    assert!(matches!(
        target.run(7),
        kilox::execution::SchedulerRunStop::BudgetExhausted
    ));
    for (image, expected_error) in cases {
        let before = target
            .checkpoint()
            .expect("eligible target before rejection");
        assert_eq!(target.restore_checkpoint(&image), Err(expected_error));
        assert_eq!(target.checkpoint().unwrap(), before);
        assert!(matches!(target.step(), SchedulerStep::Advanced { .. }));
    }

    for runtime in [7u16, 8] {
        let mut legacy = valid.clone();
        legacy[10..12].copy_from_slice(&runtime.to_be_bytes());
        rechecksum(&mut legacy);
        let mut restored = prepare();
        restored.restore_checkpoint(&legacy).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), valid);
    }
}

fn stop_at_checkpoint_witness(vm: &mut SchedulerMachine) {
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

#[cfg(feature = "legacy-checkpoint")]
fn run_worker(role: &str, image_path: &Path, report_path: &Path) -> Output {
    Command::new(std::env::current_exe().expect("test executable path"))
        .arg("--exact")
        .arg("scheduler_process_worker")
        .arg("--nocapture")
        .env("KILOX_W17_ROLE", role)
        .env("KILOX_W17_IMAGE", image_path)
        .env("KILOX_W17_REPORT", report_path)
        .output()
        .expect("launch independent scheduler process")
}

#[cfg(feature = "legacy-checkpoint")]
fn assert_success(output: &Output, worker: &str) {
    assert!(
        output.status.success(),
        "{worker} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn alter_saved_result_and_rechecksum(image: &mut [u8], value: i32) {
    assert_eq!(image.get(8..10), Some(&7u16.to_be_bytes()[..]));
    let mut offset = 20usize;
    assert_eq!(image[offset], 2); // Scheduler preparation mode.
    offset += 1;
    offset = skip_identity_fields(image, offset);
    offset += 8 + 1 + 8; // selected ID, remaining quantum, next thread ID.
    let ready_count = u16::from_be_bytes(image[offset..offset + 2].try_into().unwrap()) as usize;
    offset += 2 + ready_count * 8;
    let static_count = u16::from_be_bytes(image[offset..offset + 2].try_into().unwrap()) as usize;
    assert_eq!(static_count, 3);
    offset += 2;
    assert_eq!(image[offset], 1); // published int.
    offset += 5;
    assert_eq!(image[offset], 1); // result int.
    image[offset + 1..offset + 5].copy_from_slice(&value.to_be_bytes());
    rechecksum(image);
}

#[cfg(feature = "legacy-checkpoint")]
fn scheduler_static_value_offsets(image: &[u8]) -> Vec<usize> {
    let mut offset = 20usize;
    offset += 1; // preparation mode.
    offset = skip_identity_fields(image, offset);
    offset += 8 + 1 + 8; // selected ID, remaining quantum, next thread ID.
    let ready_count = read_u16(image, offset);
    offset += 2 + ready_count * 8;
    let static_count = read_u16(image, offset);
    offset += 2;
    let mut values = Vec::new();
    for _ in 0..static_count {
        values.push(offset);
        offset = skip_value(image, offset);
    }
    values
}

#[cfg(feature = "legacy-checkpoint")]
struct SchedulerOffsets {
    first_root_name: usize,
    selected: usize,
    ready_count: usize,
    ready_ids: Vec<usize>,
    uncaught_object: usize,
    context_count: usize,
    publisher_frame_count: usize,
    publisher_pc: usize,
}

#[cfg(feature = "legacy-checkpoint")]
fn scheduler_offsets(image: &[u8]) -> SchedulerOffsets {
    let mut offset = 20usize;
    offset += 1; // preparation mode.
    let root_count = read_u16(image, offset);
    let first_root_name = offset + 2 + read_u16(image, offset + 2);
    offset = skip_identity_fields(image, offset);
    assert!(root_count > 0);
    let selected = offset;
    offset += 8 + 1 + 8;
    let ready_count = offset;
    let queue_len = read_u16(image, offset);
    offset += 2;
    let mut ready_ids = Vec::new();
    for _ in 0..queue_len {
        ready_ids.push(offset);
        offset += 8;
    }

    let static_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..static_count {
        offset = skip_value(image, offset);
    }
    let object_count = read_u16(image, offset);
    offset += 2;
    let mut uncaught_object = usize::MAX;
    for _ in 0..object_count {
        offset += 2 + 2 + 1;
        let field_count = read_u16(image, offset);
        offset += 2;
        for _ in 0..field_count {
            offset = skip_value(image, offset);
        }
        match image[offset] {
            0 => offset += 1,
            1 => {
                let trace_count = read_u16(image, offset + 1);
                offset += 3 + trace_count * 4;
            }
            _ => panic!("unknown Throwable trace encoding"),
        }
    }

    let monitor_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..monitor_count {
        offset += 2 + 8 + 4;
        let entry_count = read_u16(image, offset);
        offset += 2 + entry_count * 8;
    }

    let context_count = offset;
    let contexts = read_u16(image, offset);
    offset += 2;
    let mut publisher_frame_count = usize::MAX;
    let mut publisher_pc = usize::MAX;
    for _ in 0..contexts {
        let thread_id = read_u64(image, offset);
        offset += 8 + 2;
        let state = image[offset];
        offset += 1;
        if state == 1 {
            offset += 4;
        } else if state == 2 {
            if thread_id == 2 {
                uncaught_object = offset;
            }
            offset += 2;
        }
        match image[offset] {
            0 => offset += 1,
            1 => offset += 3,
            _ => panic!("unknown blocked-cause encoding"),
        }
        let frame_count = offset;
        let frames = read_u16(image, offset);
        offset += 2;
        if thread_id == 3 {
            publisher_frame_count = frame_count;
        }
        for _ in 0..frames {
            offset += 2;
            let pc = offset;
            offset += 2;
            if thread_id == 3 {
                publisher_pc = pc;
            }
            match image[offset] {
                0 => offset += 1,
                1 => offset += 3,
                _ => panic!("unknown call-site encoding"),
            }
            match image[offset] {
                0 => offset += 1,
                1 => offset += 3,
                _ => panic!("unknown invocation-receiver encoding"),
            }
            let locals = read_u16(image, offset);
            offset += 2;
            for _ in 0..locals {
                offset = skip_value(image, offset);
            }
            let stack = read_u16(image, offset);
            offset += 2;
            for _ in 0..stack {
                offset = skip_value(image, offset);
            }
        }
    }
    assert_ne!(uncaught_object, usize::MAX);
    assert_ne!(publisher_frame_count, usize::MAX);
    assert_ne!(publisher_pc, usize::MAX);
    SchedulerOffsets {
        first_root_name,
        selected,
        ready_count,
        ready_ids,
        uncaught_object,
        context_count,
        publisher_frame_count,
        publisher_pc,
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u16(bytes: &[u8], offset: usize) -> usize {
    u16::from_be_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_identity_fields(image: &[u8], mut offset: usize) -> usize {
    let root_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..root_count {
        for _ in 0..3 {
            let length = read_u16(image, offset);
            offset += 2 + length;
        }
    }
    let class_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..class_count {
        let length = read_u32(image, offset);
        offset += 4 + length;
    }
    offset
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_value(bytes: &[u8], offset: usize) -> usize {
    offset
        + match bytes[offset] {
            0 | 2 => 1,
            1 => 5,
            3 => 3,
            4 => 9,
            _ => panic!("unknown value encoding"),
        }
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let checksum = test_crc32(&image[..16], &image[20..]);
    image[16..20].copy_from_slice(&checksum.to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
fn test_crc32(first: &[u8], second: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in first.iter().chain(second) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
