// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[
            include_bytes!("../fixtures/compiled/ObjectMethodsProof.class"),
            include_bytes!("../fixtures/compiled/PlainKey.class"),
            include_bytes!("../fixtures/compiled/ValueKey.class"),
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
