// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome,
};

const CLASSES: &[&[u8]] = &[
    include_bytes!("../fixtures/compiled/HashtableGuestProof.class"),
    include_bytes!("../fixtures/compiled/HashtableGuestKey.class"),
    include_bytes!("../fixtures/compiled/CountingHashtable.class"),
];
const OWNER: &[u8] = b"HashtableGuestProof";

#[test]
fn hashtable_dispatches_colliding_keys_and_rehash_overrides() {
    for entry in [
        b"answer".as_slice(),
        b"invalidArguments",
        b"reentrantLookup",
    ] {
        let program = IntProgram::prepare_class_bundle_from_bytes(CLASSES, OWNER, entry, b"()I")
            .unwrap_or_else(|error| panic!("{entry:?}: {error:?}"));
        let mut machine = IntMachine::new(program);
        assert_eq!(
            machine.run(10_000),
            Some(42),
            "{}",
            String::from_utf8_lossy(entry),
        );
    }
}

fn pending_equality() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        CLASSES,
        &[(OWNER, b"answer", b"()I"), (OWNER, b"idle", b"()I")],
    )
    .unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    for _ in 0..10_000 {
        machine.step();
        if machine.thread_frame_method_signature(1, 2)
            != Some((b"equals", b"(Ljava/lang/Object;)Z"))
        {
            continue;
        }
        return machine;
    }
    panic!("fixture did not reach guest equality");
}

#[test]
fn hashtable_completes_pending_guest_equality() {
    let mut machine = pending_equality();
    finish(&mut machine);
}

fn finish(machine: &mut SchedulerMachine) {
    let result = machine.run(10_000);
    assert_eq!(
        result,
        SchedulerRunStop::Complete,
        "{:?}",
        machine.failure()
    );
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}
