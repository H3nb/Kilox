// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome,
};

const PROOF: &[u8] = include_bytes!("../fixtures/compiled/WeakReferenceProof.class");
const NODE: &[u8] = include_bytes!("../fixtures/compiled/WeakNode.class");
const SUBCLASS: &[u8] = include_bytes!("../fixtures/compiled/RetainedWeakReference.class");
const CLASS_NAME: &[u8] = b"WeakReferenceProof";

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

#[test]
fn cleared_weak_reference_remains_cleared_after_collection() {
    assert_weak_processing_finishes(b"clearedCheckpoint", b"clearedReady");
}
