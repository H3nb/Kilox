// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};

const CLASS: &[u8] = b"StringBufferObjectProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"answer", b"()I"), (CLASS, b"observer", b"()I")];

fn machine() -> SchedulerMachine {
    let class = include_bytes!("../fixtures/compiled/StringBufferObjectProof.class");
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
