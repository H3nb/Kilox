// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, SchedulerThreadState, Step, Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/WideLocalProof.class");

fn open() -> IntMachine {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], b"WideLocalProof", b"answer", b"()I")
            .unwrap();
    IntMachine::new(program)
}

fn open_scheduler() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(
        CLASS,
        &[(b"answer", b"()I"), (b"other", b"()I")],
    )
    .unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn check_continuation(vm: &mut IntMachine) {
    assert_eq!(vm.pc(), 12);
    assert_eq!(vm.locals().len(), 301);
    assert_eq!(vm.locals()[300], Some(Value::Int(32_809)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 18 });
    assert_eq!(vm.locals()[300], Some(Value::Int(41)));
    assert_eq!(vm.run(8), Some(42));
}

fn check_scheduler(scheduler: &mut SchedulerMachine) {
    let frames = scheduler.thread_frames(1).unwrap();
    assert_eq!(frames[0].locals()[300], Some(Value::Int(32_809)));
    assert_eq!(scheduler.run(16), SchedulerRunStop::Complete);
    assert_eq!(
        scheduler.thread_state(1),
        Some(SchedulerThreadState::Terminated(
            SchedulerTerminalOutcome::Returned(42)
        ))
    );
    assert_eq!(
        scheduler.thread_state(2),
        Some(SchedulerThreadState::Terminated(
            SchedulerTerminalOutcome::Returned(0)
        ))
    );
}

#[test]
fn high_index_and_signed_wide_increment_keep_expected_values() {
    let mut vm = open();
    for pc in [2, 6, 12] {
        assert_eq!(vm.step(), Step::Advanced { next_pc: pc });
    }
    check_continuation(&mut vm);

    let mut scheduler = open_scheduler();
    for _ in 0..8 {
        let frames = scheduler.thread_frames(1).unwrap();
        if frames[0].locals()[300] == Some(Value::Int(32_809)) {
            break;
        }
        assert!(matches!(
            scheduler.step(),
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { thread_id: 2, .. }
        ));
    }
    check_scheduler(&mut scheduler);
}
