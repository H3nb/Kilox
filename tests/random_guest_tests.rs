// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value},
    session::HeadlessSession,
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const CLASS: &[u8] = b"RandomGuestProof";
const CLOCK_SEED: i64 = 0x123456789ab;
const CHECKPOINT_ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"randomWorker", b"()I"),
    (CLASS, b"randomReleaser", b"()I"),
];

fn session(roots: &[(&[u8], &[u8], &[u8])]) -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("fixtures/random-guest-48_0.jar"),
        roots,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn run_answer(method: &[u8], descriptor: &[u8]) -> i32 {
    let roots = [
        (CLASS, method, descriptor),
        (CLASS, b"observer".as_slice(), b"()I".as_slice()),
    ];
    let mut vm = session(&roots);
    vm.set_wall_clock_millis(CLOCK_SEED);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
    1
}

#[test]
fn guest_seeded_methods_match_the_cldc_sequence() {
    assert_eq!(run_answer(b"seededMethods", b"()I"), 1);
}

#[test]
fn guest_convenience_methods_dispatch_next_and_constructor_dispatches_set_seed() {
    assert_eq!(run_answer(b"virtualDispatch", b"()I"), 1);
}

#[test]
fn guest_default_constructor_uses_injected_wall_clock() {
    assert_eq!(run_answer(b"noArgUsesGuestClock", b"()I"), 1);
}

#[test]
fn guest_random_methods_wait_for_the_same_object_monitor() {
    let roots = [
        (CLASS, b"randomMonitorHolder".as_slice(), b"()I".as_slice()),
        (CLASS, b"randomMonitorCaller".as_slice(), b"()I".as_slice()),
    ];
    let mut vm = session(&roots);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
}

#[test]
fn guest_bounded_int_rejects_nonpositive_bounds() {
    assert_eq!(run_answer(b"boundContract", b"()I"), 1);
}

#[test]
fn random_reference_arrays_are_admitted_on_demand() {
    assert_eq!(run_answer(b"randomArrayType", b"()I"), 1);
}

fn with_pending_random_worker() -> HeadlessSession {
    let mut vm = session(CHECKPOINT_ROOTS);
    vm.set_wall_clock_millis(CLOCK_SEED);
    for _ in 0..100_000 {
        if vm.scheduler().static_field(b"ready", b"I") == Some(Value::Int(1)) {
            assert_eq!(
                vm.scheduler().static_field(b"release", b"I"),
                Some(Value::Int(0))
            );
            return vm;
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } | SchedulerStep::Advanced { .. } => {}
            step => panic!("checkpoint producer stopped early: {step:?}"),
        }
    }
    panic!("random worker did not reach its retained-state checkpoint");
}

fn finish_random_worker(vm: &mut HeadlessSession) {
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(-723955400))
    );
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
}

#[test]
fn seeded_random_state_survives_guest_thread_contention() {
    finish_random_worker(&mut with_pending_random_worker());
}

#[cfg(feature = "legacy-checkpoint")]
fn checkpoint_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "kilox-random-guest-{}-{}.image",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[cfg(feature = "legacy-checkpoint")]
fn checkpoint_worker(mode: &str, path: &Path) {
    match mode {
        "produce" => {
            let vm = with_pending_random_worker();
            fs::write(path, vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            let mut vm = session(CHECKPOINT_ROOTS);
            vm.set_wall_clock_millis(CLOCK_SEED);
            let image = fs::read(path).unwrap();
            vm.restore_checkpoint(&image).unwrap();
            finish_random_worker(&mut vm);
        }
        _ => panic!("unknown checkpoint worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn checkpoint_restores_random_state_across_processes() {
    const MODE_KEY: &str = "KILOX_RANDOM_GUEST_CHECKPOINT_MODE";
    const PATH_KEY: &str = "KILOX_RANDOM_GUEST_CHECKPOINT_PATH";
    if let Ok(mode) = std::env::var(MODE_KEY) {
        checkpoint_worker(&mode, Path::new(&std::env::var(PATH_KEY).unwrap()));
        return;
    }

    let path = checkpoint_path();
    for mode in ["produce", "restore"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "checkpoint_restores_random_state_across_processes",
                "--nocapture",
            ])
            .env(MODE_KEY, mode)
            .env(PATH_KEY, &path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_file(path).unwrap();
}
