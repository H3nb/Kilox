// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[
            include_bytes!("../fixtures/compiled/VectorSearchProof.class"),
            include_bytes!("../fixtures/compiled/SearchKey.class"),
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
