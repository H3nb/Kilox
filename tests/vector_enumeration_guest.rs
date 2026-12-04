// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[include_bytes!(
            "fixtures/compiled/VectorEnumerationProof.class"
        )],
        &[
            (b"VectorEnumerationProof", b"answer", b"()I"),
            (b"VectorEnumerationProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn finish(mut machine: SchedulerMachine) {
    assert_eq!(machine.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

fn pending_enumeration_read() -> SchedulerMachine {
    let mut machine = machine();
    let mut next_calls = 0;
    for _ in 0..3_000 {
        machine.step();
        if machine.thread_frame_owner_name(1, 1) == Some(b"org/kilox/internal/VectorEnumeration")
            && machine.thread_frame_method_signature(1, 1)
                == Some((b"nextElement", b"()Ljava/lang/Object;"))
            && machine.thread_frame_pc(1, 1) == Some(0)
        {
            next_calls += 1;
            if next_calls != 3 {
                continue;
            }
            return machine;
        }
    }
    panic!("the two enumerations did not reach a pending read after collection");
}

#[test]
fn vector_enumerations_keep_independent_live_cursors() {
    let machine = pending_enumeration_read();
    finish(machine);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn vector_enumerations_keep_independent_live_cursors_across_restore() {
    const TRANSFER: &str = "KILOX_VECTOR_ENUMERATION_RESTORE";
    let mut machine = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        finish(machine);
        return;
    }

    let machine = pending_enumeration_read();
    let image = machine.checkpoint().unwrap();
    finish(machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "vector_enumerations_keep_independent_live_cursors_across_restore",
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
        String::from_utf8_lossy(&output.stderr),
    );
}
