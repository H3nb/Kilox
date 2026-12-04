// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

const PROOF: &[u8] = include_bytes!("fixtures/compiled/VectorProof.class");
const SUBCLASS: &[u8] = include_bytes!("fixtures/compiled/InspectableVector.class");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_VECTOR_RESTORE";

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[PROOF, SUBCLASS],
        &[
            (b"VectorProof", b"answer", b"()I"),
            (b"VectorProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn finish(mut vm: SchedulerMachine) {
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42)),
        "uncaught={:?}",
        vm.thread_uncaught_exception(1)
            .and_then(|exception| vm.exception_class_name(exception)),
    );
}

fn inside_vector_insertion() -> SchedulerMachine {
    let mut vm = machine();
    for _ in 0..2_000 {
        vm.step();
        if vm.thread_frame_owner_name(1, 1) == Some(b"java/util/Vector")
            && vm.thread_frame_method_signature(1, 1)
                == Some((b"insertElementAt", b"(Ljava/lang/Object;I)V"))
        {
            // Step through the receiver load and monitor entry before capturing.
            vm.step();
            vm.step();
            return vm;
        }
    }
    panic!("Vector probe did not reach insertElementAt");
}

#[test]
fn vector_growth_preserves_guest_fields() {
    let vm = inside_vector_insertion();
    finish(vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn vector_growth_and_guest_fields_resume_in_a_fresh_process() {
    let mut vm = machine();
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        vm.restore_checkpoint(&image).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        finish(vm);
        return;
    }

    let vm = inside_vector_insertion();
    let image = vm.checkpoint().unwrap();
    finish(vm);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "vector_growth_and_guest_fields_resume_in_a_fresh_process",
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
