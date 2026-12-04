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
            include_bytes!("fixtures/compiled/ObjectMethodsProof.class"),
            include_bytes!("fixtures/compiled/PlainKey.class"),
            include_bytes!("fixtures/compiled/ValueKey.class"),
        ],
        &[
            (b"ObjectMethodsProof", b"answer", b"()I"),
            (b"ObjectMethodsProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn finish(mut machine: SchedulerMachine) {
    assert_eq!(machine.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "uncaught={:?}, failure={:?}",
        machine
            .thread_uncaught_exception(1)
            .and_then(|exception| machine.exception_class_name(exception)),
        machine.failure()
    );
}

fn in_string_equality() -> SchedulerMachine {
    let mut machine = machine();
    for _ in 0..2_000 {
        machine.step();
        if machine.thread_frame_owner_name(1, 1) == Some(b"java/lang/String")
            && machine.thread_frame_method_signature(1, 1)
                == Some((b"equals", b"(Ljava/lang/Object;)Z"))
        {
            machine.step();
            machine.step();
            return machine;
        }
    }
    panic!("probe did not reach the virtual String.equals override");
}

#[test]
fn object_methods_dispatch_through_guest_string_equality() {
    let machine = in_string_equality();
    finish(machine);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn object_methods_dispatch_and_recover_in_a_new_process() {
    const TRANSFER: &str = "KILOX_OBJECT_METHODS_RESTORE";
    let mut machine = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        finish(machine);
        return;
    }

    let machine = in_string_equality();
    let image = machine.checkpoint().unwrap();
    finish(machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "object_methods_dispatch_and_recover_in_a_new_process",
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
