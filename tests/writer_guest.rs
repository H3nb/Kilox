// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{fs, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const CHECKPOINT_ENV: &str = "KILOX_WRITER_CHECKPOINT";
// ECJ places this fixture's monitorenter at PC 55; the frame PC advances after entry.
const FIXTURE_PC_AFTER_LOCK_ENTRY: usize = 56;

fn machine() -> SchedulerMachine {
    let jar = include_bytes!("fixtures/writer-45_3.jar");
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"WriterProof", b"run", b"()I"),
            (b"WriterProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

#[test]
fn writer_convenience_methods_copy_utf16_and_dispatch_to_subclass() {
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

fn inside_locked_guest_write() -> SchedulerMachine {
    let mut vm = machine();
    for _ in 0..2_000 {
        let step = vm.step();
        if matches!(step, SchedulerStep::Complete) {
            panic!(
                "completed before the inherited write frame: outcome={:?}, uncaught={:?}, failure={:?}",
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

        for depth in 0..8 {
            let inherited_string_range = vm.thread_frame_owner_name(1, depth)
                == Some(b"java/io/Writer")
                && vm.thread_frame_method_signature(1, depth)
                    == Some((b"write", b"(Ljava/lang/String;II)V"));
            let subclass_frame = (0..8).find(|&candidate| {
                vm.thread_frame_owner_name(1, candidate) == Some(b"FixtureWriter")
                    && vm.thread_frame_method_signature(1, candidate)
                        == Some((b"write", b"([CII)V"))
            });
            let holding_configured_lock = subclass_frame
                .and_then(|candidate| vm.thread_frame_pc(1, candidate))
                .is_some_and(|pc| pc >= FIXTURE_PC_AFTER_LOCK_ENTRY);
            if inherited_string_range && holding_configured_lock {
                return vm;
            }
        }
    }
    panic!("did not reach Writer.write(String,int,int) and its locked guest override");
}

fn assert_write_finishes(restored: &mut SchedulerMachine) {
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
fn inherited_string_write_finishes_after_guest_monitor_entry() {
    assert_write_finishes(&mut inside_locked_guest_write());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn checkpoint_inside_inherited_string_write_restores_in_a_new_process() {
    if let Some(path) = std::env::var_os(CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_write_finishes(&mut restored);
        return;
    }
    let vm = inside_locked_guest_write();
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-writer-{}-{time}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "checkpoint_inside_inherited_string_write_restores_in_a_new_process",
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
