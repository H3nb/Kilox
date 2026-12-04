// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome,
};

const CLASSES: &[&[u8]] = &[
    include_bytes!("fixtures/compiled/HashtableGuestProof.class"),
    include_bytes!("fixtures/compiled/HashtableGuestKey.class"),
    include_bytes!("fixtures/compiled/CountingHashtable.class"),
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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn hashtable_restores_pending_equality_in_a_fresh_process() {
    const TRANSFER: &str = "KILOX_HASHTABLE_CHECKPOINT";
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        CLASSES,
        &[(OWNER, b"answer", b"()I"), (OWNER, b"idle", b"()I")],
    )
    .unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        finish(&mut machine);
        return;
    }

    let mut machine = pending_equality();
    let image = machine.checkpoint().unwrap();
    finish(&mut machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "hashtable_restores_pending_equality_in_a_fresh_process",
        ])
        .env(TRANSFER, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&image).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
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
