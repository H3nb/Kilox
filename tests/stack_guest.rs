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
            include_bytes!("fixtures/compiled/StackProof.class"),
            include_bytes!("fixtures/compiled/CountingStack.class"),
        ],
        &[
            (b"StackProof", b"answer", b"()I"),
            (b"StackProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn finish(mut machine: SchedulerMachine) {
    let stop = machine.run(10_000);
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "uncaught={:?}, failure={:?}",
        machine
            .thread_uncaught_exception(1)
            .and_then(|exception| machine.exception_class_name(exception)),
        machine.failure(),
    );
}

fn inside_stack_search() -> SchedulerMachine {
    let mut machine = machine();
    for _ in 0..3_000 {
        machine.step();
        if machine.thread_frame_owner_name(1, 1) == Some(b"java/util/Stack")
            && machine.thread_frame_method_signature(1, 1)
                == Some((b"search", b"(Ljava/lang/Object;)I"))
            && machine.thread_frame_owner_name(1, 3) == Some(b"java/lang/String")
        {
            return machine;
        }
    }
    panic!("probe did not reach the pending Stack search");
}

#[test]
fn stack_search_completes_through_the_nested_vector_monitor() {
    let machine = inside_stack_search();
    finish(machine);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn stack_search_restores_through_the_nested_vector_monitor() {
    const TRANSFER: &str = "KILOX_STACK_RESTORE";
    let mut machine = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        finish(machine);
        return;
    }

    let machine = inside_stack_search();
    let image = machine.checkpoint().unwrap();
    finish(machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stack_search_restores_through_the_nested_vector_monitor",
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
