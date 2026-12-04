// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{fs, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const CHECKPOINT_ENV: &str = "KILOX_READER_CHECKPOINT";
#[cfg(feature = "legacy-checkpoint")]
const SKIP_CHECKPOINT_ENV: &str = "KILOX_READER_SKIP_CHECKPOINT";

fn machine() -> SchedulerMachine {
    let jar = include_bytes!("fixtures/reader-45_3.jar");
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"ReaderProof", b"run", b"()I"),
            (b"ReaderProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn single_thread_machine() -> IntMachine {
    let jar = include_bytes!("fixtures/reader-45_3.jar");
    let program =
        IntProgram::prepare_class_bundle_from_jar(jar, b"ReaderProof", b"run", b"()I").unwrap();
    IntMachine::new(program)
}

#[test]
fn guest_reader_overloads_dispatch_to_subclass_with_the_correct_lock() {
    assert_eq!(single_thread_machine().run(10_000), Some(1));
    let mut vm = machine();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
}

#[test]
fn inherited_read_finishes_using_the_guest_lock() {
    #[cfg(feature = "legacy-checkpoint")]
    if let Some(path) = std::env::var_os(CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_eq!(restored.run(10_000), SchedulerRunStop::Complete);
        assert_eq!(
            restored.thread_terminal_outcome(1),
            Some(SchedulerTerminalOutcome::Returned(1))
        );
        return;
    }

    let mut vm = machine();
    for _ in 0..1_000 {
        let step = vm.step();
        assert!(
            matches!(
                step,
                SchedulerStep::Advanced { .. }
                    | SchedulerStep::Returned { .. }
                    | SchedulerStep::GarbageCollected { .. }
            ),
            "step: {step:?}"
        );
        if vm.thread_frame_owner_name(1, 1) == Some(b"java/io/Reader")
            && vm.thread_frame_method_signature(1, 1) == Some((b"read", b"()I"))
            && vm.thread_frame_owner_name(1, 2) == Some(b"FixtureReader")
        {
            #[cfg(feature = "legacy-checkpoint")]
            {
                let time = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let path = std::env::temp_dir()
                    .join(format!("kilox-reader-{}-{time}", std::process::id()));
                fs::write(&path, vm.checkpoint().unwrap()).unwrap();
                let result = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "inherited_read_finishes_using_the_guest_lock"])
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
            assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
            assert_eq!(
                vm.thread_terminal_outcome(1),
                Some(SchedulerTerminalOutcome::Returned(1))
            );
            return;
        }
    }
    panic!("did not reach the guest override from Reader.read()");
}

#[test]
fn reader_skip_finishes_using_the_guest_lock() {
    #[cfg(feature = "legacy-checkpoint")]
    if let Some(path) = std::env::var_os(SKIP_CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_eq!(restored.run(10_000), SchedulerRunStop::Complete);
        assert_eq!(
            restored.thread_terminal_outcome(1),
            Some(SchedulerTerminalOutcome::Returned(1))
        );
        return;
    }

    let mut vm = machine();
    for _ in 0..2_000 {
        let step = vm.step();
        assert!(
            matches!(
                step,
                SchedulerStep::Advanced { .. }
                    | SchedulerStep::Returned { .. }
                    | SchedulerStep::GarbageCollected { .. }
            ),
            "step: {step:?}"
        );
        if vm.thread_frame_owner_name(1, 2) == Some(b"java/io/Reader")
            && vm.thread_frame_method_signature(1, 2) == Some((b"skip", b"(J)J"))
            && vm.thread_frame_owner_name(1, 3) == Some(b"FixtureReader")
        {
            #[cfg(feature = "legacy-checkpoint")]
            {
                let time = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let path = std::env::temp_dir()
                    .join(format!("kilox-reader-skip-{}-{time}", std::process::id()));
                fs::write(&path, vm.checkpoint().unwrap()).unwrap();
                let result = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "reader_skip_finishes_using_the_guest_lock"])
                    .env(SKIP_CHECKPOINT_ENV, &path)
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
            assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
            assert_eq!(
                vm.thread_terminal_outcome(1),
                Some(SchedulerTerminalOutcome::Returned(1))
            );
            return;
        }
    }
    panic!("did not reach the virtual read from Reader.skip()");
}
