// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{
        ExecutionError, IntMachine, IntProgram, SchedulerRunStop, SchedulerTerminalOutcome,
    },
    session::HeadlessSession,
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command};

const CLASS: &[u8] = b"CurrentThreadProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"main", b"()I"), (CLASS, b"gate", b"()I")];
const FIRST_WAKE: u64 = 1_000_000_000;
const GATE_WAKE: u64 = 2_000_000_000;
#[cfg(feature = "legacy-checkpoint")]
const MODE_ENV: &str = "KILOX_CURRENT_THREAD_MODE";
#[cfg(feature = "legacy-checkpoint")]
const IMAGE_ENV: &str = "KILOX_CURRENT_THREAD_IMAGE";

fn session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("fixtures/current-thread-45_3.jar"),
        ROOTS,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn reach_started_thread(vm: &mut HeadlessSession) {
    assert_eq!(vm.run(10_000), SchedulerRunStop::Quiescent);
    assert_eq!(vm.scheduler().thread_count(), 3);
    assert_eq!(vm.scheduler().thread_terminal_outcome(1), None);
    assert_eq!(vm.scheduler().thread_terminal_outcome(2), None);
    assert_eq!(vm.scheduler().next_timer_deadline(), Some(FIRST_WAKE));
}

fn assert_return(vm: &HeadlessSession, thread_id: u64, value: i32) {
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(thread_id),
        Some(SchedulerTerminalOutcome::Returned(value))
    );
}

fn finish(vm: &mut HeadlessSession) {
    vm.advance_time(FIRST_WAKE).unwrap();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Quiescent);
    assert_return(vm, 1, 42);
    assert_eq!(vm.scheduler().thread_terminal_outcome(2), None);
    assert_eq!(vm.scheduler().next_timer_deadline(), Some(GATE_WAKE));

    vm.advance_time(GATE_WAKE - FIRST_WAKE).unwrap();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_return(vm, 2, 43);
}

#[test]
fn current_thread_identity_and_started_thread_association() {
    let mut vm = session();
    reach_started_thread(&mut vm);
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn current_thread_checkpoint_worker() {
    let Ok(mode) = std::env::var(MODE_ENV) else {
        return;
    };
    let path = PathBuf::from(std::env::var_os(IMAGE_ENV).unwrap());
    let mut vm = session();
    if mode == "produce" {
        fs::write(&path, {
            reach_started_thread(&mut vm);
            vm.checkpoint().unwrap()
        })
        .unwrap();
        finish(&mut vm);
        fs::write(path.with_extension("expected"), vm.checkpoint().unwrap()).unwrap();
    } else {
        assert_eq!(mode, "restore");
        let image = fs::read(&path).unwrap();
        vm.restore_checkpoint(&image).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        finish(&mut vm);
        assert_eq!(
            vm.checkpoint().unwrap(),
            fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[test]
fn current_thread_requires_a_scheduler_context() {
    let jar = include_bytes!("fixtures/current-thread-45_3.jar");
    let program = IntProgram::prepare_class_bundle_from_jar(jar, CLASS, b"main", b"()I").unwrap();
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(100), None);
    assert_eq!(
        machine.failure(),
        Some(ExecutionError::SchedulerContextRequired)
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn current_thread_identity_and_started_thread_association_restore_in_a_fresh_process() {
    let path = std::env::temp_dir().join(format!(
        "kilox-current-thread-{}-{}.image",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for mode in ["produce", "restore"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "current_thread_checkpoint_worker", "--nocapture"])
            .env(MODE_ENV, mode)
            .env(IMAGE_ENV, &path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_file(path.with_extension("expected")).unwrap();
    fs::remove_file(path).unwrap();
}
