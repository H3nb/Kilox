// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, SchedulerThreadState, Step, Value,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_WIDE_LOCALS_TRANSFER";
const CLASS: &[u8] = include_bytes!("fixtures/compiled/WideLocalProof.class");

fn open() -> IntMachine {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], b"WideLocalProof", b"answer", b"()I")
            .unwrap();
    IntMachine::new(program)
}

fn open_scheduler() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(
        CLASS,
        &[(b"answer", b"()I"), (b"other", b"()I")],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn check_continuation(vm: &mut IntMachine) {
    assert_eq!(vm.pc(), 12);
    assert_eq!(vm.locals().len(), 301);
    assert_eq!(vm.locals()[300], Some(Value::Int(32_809)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 18 });
    assert_eq!(vm.locals()[300], Some(Value::Int(41)));
    assert_eq!(vm.run(8), Some(42));
}

fn check_scheduler(scheduler: &mut SchedulerMachine) {
    let frames = scheduler.thread_frames(1).unwrap();
    assert_eq!(frames[0].locals()[300], Some(Value::Int(32_809)));
    assert_eq!(scheduler.run(16), SchedulerRunStop::Complete);
    assert_eq!(
        scheduler.thread_state(1),
        Some(SchedulerThreadState::Terminated(
            SchedulerTerminalOutcome::Returned(42)
        ))
    );
    assert_eq!(
        scheduler.thread_state(2),
        Some(SchedulerThreadState::Terminated(
            SchedulerTerminalOutcome::Returned(0)
        ))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn wide_local_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = open();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    check_continuation(&mut vm);
    let image = fs::read(path.with_extension("scheduler")).unwrap();
    let mut scheduler = open_scheduler();
    scheduler.restore_checkpoint(&image).unwrap();
    assert_eq!(scheduler.checkpoint().unwrap(), image);
    check_scheduler(&mut scheduler);
}

#[test]
fn high_index_and_signed_wide_increment_keep_expected_values() {
    let mut vm = open();
    for pc in [2, 6, 12] {
        assert_eq!(vm.step(), Step::Advanced { next_pc: pc });
    }
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    check_continuation(&mut vm);

    let mut scheduler = open_scheduler();
    for _ in 0..8 {
        let frames = scheduler.thread_frames(1).unwrap();
        if frames[0].locals()[300] == Some(Value::Int(32_809)) {
            break;
        }
        assert!(matches!(
            scheduler.step(),
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { thread_id: 2, .. }
        ));
    }
    #[cfg(feature = "legacy-checkpoint")]
    let scheduler_image = scheduler.checkpoint().unwrap();
    check_scheduler(&mut scheduler);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("kilox-wide-local-{}-{nanos}", std::process::id()));
        fs::write(&path, image).unwrap();
        fs::write(path.with_extension("scheduler"), scheduler_image).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "wide_local_restore_worker", "--nocapture"])
            .env(TRANSFER, &path)
            .output();
        fs::remove_file(&path).unwrap();
        fs::remove_file(path.with_extension("scheduler")).unwrap();
        let child = child.unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}
