// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome,
};

const PROOF: &[u8] = include_bytes!("fixtures/compiled/WeakReferenceProof.class");
const NODE: &[u8] = include_bytes!("fixtures/compiled/WeakNode.class");
const SUBCLASS: &[u8] = include_bytes!("fixtures/compiled/RetainedWeakReference.class");
const CLASS_NAME: &[u8] = b"WeakReferenceProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_WEAK_REFERENCE_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const MODE: &str = "KILOX_WEAK_REFERENCE_MODE";

fn class_files() -> [&'static [u8]; 3] {
    [PROOF, NODE, SUBCLASS]
}

fn scheduler(entry: &'static [u8]) -> SchedulerMachine {
    let roots = [
        (CLASS_NAME, entry, b"()I".as_slice()),
        (CLASS_NAME, b"answer".as_slice(), b"()I".as_slice()),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&class_files(), &roots)
        .expect("prepare original CLDC 1.1 weak-reference fixture");
    SchedulerMachine::new(program).expect("create weak-reference scheduler")
}

fn finish(vm: &mut SchedulerMachine) {
    assert_eq!(vm.run(4_000), SchedulerRunStop::Complete);
    for index in 0..2 {
        let thread = vm.thread_id_at(index).expect("root thread");
        assert_eq!(
            vm.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
}

fn at_weak_processing(entry: &'static [u8], ready: &'static [u8]) -> SchedulerMachine {
    let mut source = scheduler(entry);
    for _ in 0..4_000 {
        if source.static_field(ready, b"I") == Some(kilox::execution::Value::Int(1)) {
            break;
        }
        assert!(!matches!(source.step(), SchedulerStep::Complete));
    }
    assert_eq!(
        source.static_field(ready, b"I"),
        Some(kilox::execution::Value::Int(1))
    );
    source
}

fn assert_weak_processing_finishes(entry: &'static [u8], ready: &'static [u8]) {
    finish(&mut at_weak_processing(entry, ready));
}

#[cfg(feature = "legacy-checkpoint")]
fn ready_checkpoint(entry: &'static [u8], ready: &'static [u8], mode: &str) {
    let mut source = at_weak_processing(entry, ready);
    let pending = source
        .checkpoint()
        .expect("checkpoint after weak processing");
    finish(&mut source);
    let completed = source.checkpoint().expect("completed checkpoint");

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-weak-reference-{}-{mode}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&path).expect("create transfer directory");
    fs::write(path.join("pending"), pending).expect("write pending checkpoint");
    fs::write(path.join("completed"), completed).expect("write completed checkpoint");
    let child = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", "restore_weak_reference_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .env(MODE, mode)
        .output()
        .expect("start fresh-process restore worker");
    let _ = fs::remove_dir_all(&path);
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn guest_weak_references_keep_strong_roots_clear_weak_chains_and_trace_subclass_fields() {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&class_files(), CLASS_NAME, b"answer", b"()I")
            .expect("prepare guest GC proof");
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(4_000), Some(42), "next step: {:?}", vm.step());
}

#[test]
fn live_weak_reference_and_subclass_fields_remain_correct_after_collection() {
    assert_weak_processing_finishes(b"liveCheckpoint", b"liveReady");
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn live_weak_reference_and_subclass_fields_restore_in_a_new_process() {
    ready_checkpoint(b"liveCheckpoint", b"liveReady", "live");
}

#[test]
fn cleared_weak_reference_remains_cleared_after_collection() {
    assert_weak_processing_finishes(b"clearedCheckpoint", b"clearedReady");
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn cleared_weak_reference_restores_in_a_new_process() {
    ready_checkpoint(b"clearedCheckpoint", b"clearedReady", "cleared");
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_weak_reference_worker() {
    let (Some(path), Some(mode)) = (
        std::env::var_os(TRANSFER).map(PathBuf::from),
        std::env::var(MODE).ok(),
    ) else {
        return;
    };
    let (entry, ready) = match mode.as_str() {
        "live" => (b"liveCheckpoint".as_slice(), b"liveReady".as_slice()),
        "cleared" => (b"clearedCheckpoint".as_slice(), b"clearedReady".as_slice()),
        _ => panic!("unknown restore mode"),
    };
    let mut vm = scheduler(entry);
    let pending = fs::read(path.join("pending")).expect("read pending checkpoint");
    vm.restore_checkpoint(&pending)
        .expect("restore weak-reference state");
    assert_eq!(
        vm.static_field(ready, b"I"),
        Some(kilox::execution::Value::Int(1))
    );
    assert_eq!(vm.checkpoint().expect("round-trip checkpoint"), pending);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().expect("completed checkpoint"),
        fs::read(path.join("completed")).expect("read completed checkpoint")
    );
}
