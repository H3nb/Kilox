// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome},
    session::{HeadlessSession, KeyInput, RecordSlot, TimedInput},
    surface::Surface,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STORE: &str = "rms-proof";
const CLASS: &[u8] = b"RmsProof";

fn session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("../fixtures/midp-rms-45_3.jar"),
        &[(CLASS, b"prepare", b"()I"), (CLASS, b"finish", b"()I")],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn attach(vm: &mut HeadlessSession, directory: &Path) {
    vm.attach_record_slot(RecordSlot::open(directory).unwrap())
        .unwrap();
}

fn assert_prepared(vm: &HeadlessSession) {
    assert_eq!(vm.records().record_count(STORE), Ok(2));
    assert_eq!(vm.records().get(STORE, 1), Some(&[0x12, 0x23, 0x34][..]));
    assert_eq!(vm.records().get(STORE, 2), Some(&[][..]));
}

fn finish(vm: &mut HeadlessSession) {
    vm.enqueue_input(TimedInput {
        at_nanos: vm.timeline().now_nanos(),
        key: KeyInput::Pressed(0),
    })
    .unwrap();
    let id = vm.dispatch_ready_input(1).unwrap().unwrap().1;
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(id),
        Some(SchedulerTerminalOutcome::Returned(127))
    );
    assert!(vm.records().store_names().all(|name| name != STORE));
}

#[test]
fn rms_guest_handles_continue_and_durable_records_reopen() {
    let directory = test_directory("reopen");
    let mut vm = session();
    attach(&mut vm, &directory);
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(15))
    );
    assert_prepared(&vm);
    finish(&mut vm);
    drop(vm);
    let mut reopened = session();
    attach(&mut reopened, &directory);
    assert!(reopened.records().store_names().all(|name| name != STORE));
    drop(reopened);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn failed_store_commit_leaves_no_guest_store() {
    let directory = test_directory("failed-commit");
    let mut vm = session();
    attach(&mut vm, &directory);
    fs::create_dir(directory.join(".records.pending")).unwrap();

    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(-90))
    );
    assert!(vm.records().store_names().all(|name| name != STORE));
    drop(vm);
    fs::remove_dir(directory.join(".records.pending")).unwrap();

    let mut reopened = session();
    attach(&mut reopened, &directory);
    assert!(reopened.records().store_names().all(|name| name != STORE));
    drop(reopened);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn backing_records_can_be_removed_with_a_guest_handle_open() {
    let mut vm = session();
    assert_eq!(vm.run(5_000), SchedulerRunStop::Complete);
    assert_prepared(&vm);
    assert_eq!(vm.records_mut().delete_store(STORE), Ok(true));
    assert!(vm.records().store_names().all(|name| name != STORE));
}

fn test_directory(test: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "kilox-rms-{test}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    directory
}
