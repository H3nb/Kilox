// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{fs, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const CHECKPOINT_ENV: &str = "KILOX_INPUT_STREAM_READER_CHECKPOINT";

fn machine() -> SchedulerMachine {
    let jar = include_bytes!("fixtures/input-stream-reader-45_3.jar");
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"InputStreamReaderProof", b"run", b"()I"),
            (b"InputStreamReaderProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

#[test]
fn default_reader_maps_bytes_and_dispatches_close_and_errors() {
    let mut vm = machine();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "uncaught={:?}, failure={:?}",
        vm.thread_uncaught_exception(1)
            .and_then(|exception| vm.exception_class_name(exception)),
        vm.failure()
    );
}

fn inside_virtual_read() -> SchedulerMachine {
    let mut vm = machine();
    for _ in 0..2_000 {
        let step = vm.step();
        if matches!(step, SchedulerStep::Complete) {
            panic!(
                "completed before the virtual read frame: outcome={:?}, uncaught={:?}, failure={:?}",
                vm.thread_terminal_outcome(1),
                vm.thread_uncaught_exception(1)
                    .and_then(|exception| vm.exception_class_name(exception)),
                vm.failure()
            );
        }
        assert!(
            matches!(
                step,
                SchedulerStep::Advanced { .. }
                    | SchedulerStep::Returned { .. }
                    | SchedulerStep::GarbageCollected { .. }
            ),
            "step: {step:?}"
        );
        if vm.thread_frame_owner_name(1, 2) == Some(b"java/io/InputStreamReader")
            && vm.thread_frame_method_signature(1, 2) == Some((b"read", b"([CII)I"))
            && vm.thread_frame_owner_name(1, 3) == Some(b"CountingInput")
            && vm.thread_frame_method_signature(1, 3) == Some((b"read", b"()I"))
        {
            return vm;
        }
    }
    panic!("did not reach the custom InputStream read frame");
}

fn assert_read_finishes(restored: &mut SchedulerMachine) {
    assert_eq!(restored.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "uncaught={:?}, failure={:?}",
        restored
            .thread_uncaught_exception(1)
            .and_then(|exception| restored.exception_class_name(exception)),
        restored.failure()
    );
}

#[test]
fn pending_virtual_input_read_dispatches_to_the_guest() {
    assert_read_finishes(&mut inside_virtual_read());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn pending_virtual_input_read_restores_in_a_new_process() {
    if let Some(path) = std::env::var_os(CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_read_finishes(&mut restored);
        return;
    }
    let vm = inside_virtual_read();
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-input-stream-reader-{}-{time}",
        std::process::id()
    ));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "pending_virtual_input_read_restores_in_a_new_process",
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
