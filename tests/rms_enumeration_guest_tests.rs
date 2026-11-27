// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{ExecutionError, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value},
    session::HeadlessSession,
    surface::Surface,
};
use std::{fs, path::PathBuf, process::Command};

const CLASS: &[u8] = b"RmsEnumerationProof";
const CHECKPOINT_PATH: &str = "KILOX_RMS_ENUMERATION_CHECKPOINT";

fn session(entry: &[u8]) -> HeadlessSession<'static> {
    HeadlessSession::new(
        include_bytes!("fixtures/midp-rms-enumeration-45_3.jar"),
        &[(CLASS, entry, b"()I"), (CLASS, b"idle", b"()I")],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn assert_returned(vm: &mut HeadlessSession<'_>, entry: &[u8], value: i32) {
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(value)),
        "entry {}",
        String::from_utf8_lossy(entry)
    );
}

#[test]
fn enumeration_callbacks_and_cursor_contract() {
    for entry in [
        b"basic".as_slice(),
        b"reentrantMutation",
        b"callbackThrows",
        b"closedStore",
        b"destroyedAfterClose",
    ] {
        assert_returned(&mut session(entry), entry, 42);
    }
}

#[test]
fn keep_updated_true_is_explicitly_unsupported() {
    for entry in [b"keepUpdatedTrue".as_slice(), b"enumerateKeepUpdatedTrue"] {
        let mut vm = session(entry);
        assert!(matches!(
            vm.run(20_000),
            SchedulerRunStop::ExecutionFailed(_)
        ));
        assert_eq!(
            vm.scheduler().failure().map(|failure| failure.reason),
            Some(ExecutionError::UnsupportedClassOperation),
            "entry {}",
            String::from_utf8_lossy(entry)
        );
    }
}

#[test]
fn enumeration_callback_checkpoint_worker() {
    let Some(path) = std::env::var_os(CHECKPOINT_PATH).map(PathBuf::from) else {
        return;
    };
    let mut vm = session(b"checkpointInsideCallback");
    vm.restore_checkpoint(&fs::read(path).unwrap()).unwrap();
    assert_returned(&mut vm, b"checkpointInsideCallback", 2);
}

#[test]
fn checkpoint_inside_filter_callback_restores_in_a_fresh_process() {
    if std::env::var_os(CHECKPOINT_PATH).is_some() {
        return;
    }
    let mut vm = session(b"checkpointInsideCallback");
    let mut entered = false;
    for _ in 0..20_000 {
        if vm.scheduler().static_field(b"callbackEntered", b"I") == Some(Value::Int(1)) {
            entered = true;
            break;
        }
        let step = vm.step();
        assert!(
            matches!(
                step,
                SchedulerStep::Advanced { .. }
                    | SchedulerStep::GarbageCollected { .. }
                    | SchedulerStep::Returned { thread_id: 2, .. }
            ),
            "unexpected scheduler step before callback entry: {step:?}"
        );
    }
    assert!(entered, "guest filter callback was not entered");
    assert_eq!(
        vm.scheduler().static_field(b"callbackSpins", b"I"),
        Some(Value::Int(0)),
        "checkpoint seam is between callback entry and its remaining instructions"
    );

    let path = std::env::temp_dir().join(format!(
        "kilox-rms-enumeration-{}-{}.image",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "enumeration_callback_checkpoint_worker",
            "--nocapture",
        ])
        .env(CHECKPOINT_PATH, &path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
