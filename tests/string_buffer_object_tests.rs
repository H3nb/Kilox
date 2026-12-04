// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

const CLASS: &[u8] = b"StringBufferObjectProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"answer", b"()I"), (CLASS, b"observer", b"()I")];
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_STRING_BUFFER_OBJECT_CHECKPOINT";

fn machine() -> SchedulerMachine {
    let class = include_bytes!("fixtures/compiled/StringBufferObjectProof.class");
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&[class], ROOTS).unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn assert_completion(machine: &mut SchedulerMachine) {
    assert_eq!(machine.run(5_000), SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "failure={:?}",
        machine.failure()
    );
    let buffer = machine
        .static_object_field(b"buffer", b"Ljava/lang/StringBuffer;")
        .unwrap();
    assert_eq!(machine.monitor_owner(buffer), None);
}

fn inside_append_conversion() -> SchedulerMachine {
    let mut machine = machine();
    for _ in 0..5_000 {
        let step = machine.step();
        assert!(
            matches!(
                step,
                SchedulerStep::Advanced { .. }
                    | SchedulerStep::GarbageCollected { .. }
                    | SchedulerStep::Returned { thread_id: 2, .. }
            ),
            "{step:?}"
        );
        if machine.thread_frame_owner_name(1, 2) != Some(CLASS)
            || machine.thread_frame_method_signature(1, 2)
                != Some((b"toString", b"()Ljava/lang/String;"))
        {
            continue;
        }
        let buffer = machine
            .static_object_field(b"buffer", b"Ljava/lang/StringBuffer;")
            .unwrap();
        assert_eq!(machine.monitor_owner(buffer), Some(1));
        assert_eq!(machine.monitor_reentry_count(buffer), Some(1));
        return machine;
    }
    panic!("guest StringBuffer conversion was not reached");
}

#[test]
fn object_append_releases_the_monitor_after_virtual_conversion() {
    let mut machine = inside_append_conversion();
    assert_completion(&mut machine);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn object_append_restores_while_virtual_conversion_owns_the_monitor() {
    let mut machine = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut checkpoint = Vec::new();
        io::stdin().read_to_end(&mut checkpoint).unwrap();
        machine.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), checkpoint);
        assert_completion(&mut machine);
        return;
    }

    let mut machine = inside_append_conversion();
    let checkpoint = machine.checkpoint().unwrap();
    assert_completion(&mut machine);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "object_append_restores_while_virtual_conversion_owns_the_monitor",
        ])
        .env(TRANSFER, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&checkpoint).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
