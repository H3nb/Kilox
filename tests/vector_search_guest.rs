// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[
            include_bytes!("fixtures/compiled/VectorSearchProof.class"),
            include_bytes!("fixtures/compiled/SearchKey.class"),
        ],
        &[
            (b"VectorSearchProof", b"answer", b"()I"),
            (b"VectorSearchProof", b"checkMonitorAfterThrow", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn finish(mut machine: SchedulerMachine) {
    let stop = machine.run(20_000);
    let outcome = machine.thread_terminal_outcome(1);
    assert_eq!(
        outcome,
        Some(SchedulerTerminalOutcome::Returned(42)),
        "stop={stop:?}, uncaught={:?}, failure={:?}",
        machine
            .thread_uncaught_exception(1)
            .and_then(|exception| machine.exception_class_name(exception)),
        machine.failure()
    );
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(2))
    );
}

fn inside_guest_equality() -> SchedulerMachine {
    let mut machine = machine();
    for _ in 0..3_000 {
        machine.step();
        if machine.thread_frame_method_signature(1, 1)
            == Some((b"contains", b"(Ljava/lang/Object;)Z"))
            && machine.thread_frame_owner_name(1, 2) == Some(b"SearchKey")
            && machine.thread_frame_method_signature(1, 2)
                == Some((b"equals", b"(Ljava/lang/Object;)Z"))
        {
            return machine;
        }
    }
    panic!("fixture did not reach its equality override");
}

#[test]
fn guest_vector_equality_releases_the_monitor() {
    let machine = inside_guest_equality();
    finish(machine);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_vector_equality_dispatch_resumes_and_releases_the_monitor() {
    const TRANSFER: &str = "KILOX_VECTOR_SEARCH_RESTORE";
    let mut machine = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        finish(machine);
        return;
    }

    let machine = inside_guest_equality();
    let image = machine.checkpoint().unwrap();
    finish(machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "guest_vector_equality_dispatch_resumes_and_releases_the_monitor",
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
