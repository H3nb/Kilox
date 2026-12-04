// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value},
    session::HeadlessSession,
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command};

const CLASS: &[u8] = b"RmsEnumerationProof";
#[cfg(feature = "legacy-checkpoint")]
const CHECKPOINT_PATH: &str = "KILOX_RMS_ENUMERATION_CHECKPOINT";

fn session(entry: &[u8]) -> HeadlessSession {
    session_with_entries(&[(CLASS, entry, b"()I"), (CLASS, b"idle", b"()I")])
}

fn session_with_entries(entries: &[(&[u8], &[u8], &[u8])]) -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("fixtures/midp-rms-enumeration-45_3.jar"),
        entries,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn assert_returned(vm: &mut HeadlessSession, entry: &[u8], value: i32) {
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
        b"liveUpdates",
        b"liveReentrantMutation",
        b"emptyRecord",
        b"manualRebuildCallbackThrowsKeepsUpdates",
        b"keepUpdatedTrue",
        b"enumerateKeepUpdatedTrue",
        b"closedStore",
        b"destroyedAfterClose",
    ] {
        assert_returned(&mut session(entry), entry, 42);
    }
}

#[test]
fn live_refreshes_share_revision_ownership_and_isolate_store_failures() {
    for roots in [
        [
            b"concurrentSameStoreRefresh".as_slice(),
            b"concurrentSameStoreMutation".as_slice(),
        ],
        [
            b"concurrentStoreFailureIsolation".as_slice(),
            b"concurrentIndependentStoreMutation".as_slice(),
        ],
    ] {
        let entries = [
            (CLASS, roots[0], b"()I".as_slice()),
            (CLASS, roots[1], b"()I".as_slice()),
        ];
        let mut vm = session_with_entries(&entries);
        assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
        for thread_id in [1, 2] {
            assert_eq!(
                vm.scheduler().thread_terminal_outcome(thread_id),
                Some(SchedulerTerminalOutcome::Returned(42)),
                "root {} / thread {thread_id}",
                String::from_utf8_lossy(roots[usize::try_from(thread_id - 1).unwrap()])
            );
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn enumeration_callback_checkpoint_worker() {
    let Some(path) = std::env::var_os(CHECKPOINT_PATH).map(PathBuf::from) else {
        return;
    };
    let mut vm = session(b"checkpointInsideCallback");
    vm.restore_checkpoint(&fs::read(path).unwrap()).unwrap();
    assert_returned(&mut vm, b"checkpointInsideCallback", 2);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn enumeration_live_update_checkpoint_worker() {
    let Some(path) = std::env::var_os(CHECKPOINT_PATH).map(PathBuf::from) else {
        return;
    };
    let mut vm = session(b"checkpointInsideLiveUpdate");
    vm.restore_checkpoint(&fs::read(path).unwrap()).unwrap();
    assert_returned(&mut vm, b"checkpointInsideLiveUpdate", 3);
}

#[test]
fn filter_callback_finishes_after_entry() {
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

    #[cfg(feature = "legacy-checkpoint")]
    {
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
    assert_returned(&mut vm, b"checkpointInsideCallback", 2);
}

#[test]
fn live_update_callback_finishes_after_entry() {
    let mut vm = session(b"checkpointInsideLiveUpdate");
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
            "unexpected scheduler step before live callback entry: {step:?}"
        );
    }
    assert!(
        entered,
        "live refresh did not enter the guest filter callback"
    );
    assert_eq!(
        vm.scheduler().static_field(b"callbackSpins", b"I"),
        Some(Value::Int(0)),
        "checkpoint seam is inside an automatic live index refresh"
    );

    #[cfg(feature = "legacy-checkpoint")]
    {
        let path = std::env::temp_dir().join(format!(
            "kilox-rms-live-enumeration-{}-{}.image",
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
                "enumeration_live_update_checkpoint_worker",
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
    assert_returned(&mut vm, b"checkpointInsideLiveUpdate", 3);
}
