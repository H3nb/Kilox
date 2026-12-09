// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome};

const PROOF: &[u8] = include_bytes!("../fixtures/compiled/VectorProof.class");
const SUBCLASS: &[u8] = include_bytes!("../fixtures/compiled/InspectableVector.class");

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
