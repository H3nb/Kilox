// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{fs, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const CHECKPOINT_ENV: &str = "KILOX_SYNCHRONIZED_METHODS_CHECKPOINT";

fn machine() -> SchedulerMachine {
    let jar = include_bytes!("fixtures/synchronized-methods-45_3.jar");
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"SynchronizedMethodProof", b"owner", b"()I"),
            (b"SynchronizedMethodProof", b"contender", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn assert_completion(vm: &mut SchedulerMachine) {
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41)),
        "uncaught={:?}, failure={:?}",
        vm.thread_uncaught_exception(1)
            .and_then(|exception| vm.exception_class_name(exception)),
        vm.failure()
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(17)),
        "uncaught={:?}, failure={:?}",
        vm.thread_uncaught_exception(2)
            .and_then(|exception| vm.exception_class_name(exception)),
        vm.failure()
    );
}

fn when_contender_is_blocked() -> SchedulerMachine {
    let mut vm = machine();
    loop {
        match vm.step() {
            SchedulerStep::MonitorBlocked {
                thread_id: 2, pc, ..
            } => {
                assert_eq!(vm.thread_frames(2).unwrap().len(), 1);
                assert_eq!(
                    vm.thread_frame_method_signature(2, 0),
                    Some((&b"contender"[..], &b"()I"[..]))
                );
                assert_eq!(vm.thread_frame_pc(2, 0), Some(pc));
                let stack = vm.thread_frames(2).unwrap()[0].operand_stack();
                assert_eq!(stack.len(), 1);
                assert!(matches!(stack[0], Value::Object(_)));
                return vm;
            }
            SchedulerStep::Complete => panic!("finished before synchronized contention"),
            SchedulerStep::Quiescent => panic!("scheduler became quiescent before release"),
            SchedulerStep::ExecutionFailed(failure) => panic!("scheduler failed: {failure:?}"),
            _ => {}
        }
    }
}

#[test]
fn synchronized_contention_releases_both_threads() {
    assert_completion(&mut when_contender_is_blocked());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn synchronized_contention_restores_and_releases_in_a_new_process() {
    if let Some(path) = std::env::var_os(CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_completion(&mut restored);
        return;
    }

    let checkpoint = when_contender_is_blocked().checkpoint().unwrap();

    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-synchronized-methods-{}-{time}",
        std::process::id()
    ));
    fs::write(&path, checkpoint).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "synchronized_contention_restores_and_releases_in_a_new_process",
        ])
        .env(CHECKPOINT_ENV, &path)
        .output();
    fs::remove_file(path).unwrap();
    let result = result.unwrap();
    assert!(
        result.status.success(),
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
}
