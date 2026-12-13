// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome, Step,
    Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/FloatExecutionProof.class");
const COMPANION: &[u8] = include_bytes!("../fixtures/compiled/MinimalClass.class");
const ENTRY: (&[u8], &[u8], &[u8]) = (b"FloatExecutionProof", b"answer", b"()I");
const FLOAT_CALL_PC: usize = 67;

fn assert_paused_float_values(locals: &[Option<Value>], stack: &[Value]) {
    let quotient = Value::Float(4.25f32.to_bits());
    assert_eq!(locals[6], Some(quotient));
    assert_eq!(stack.last(), Some(&quotient));
}

#[test]
fn scalar_float_values_survive_frames_and_scheduling() {
    let mut single = IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], ENTRY.0, ENTRY.1, ENTRY.2).unwrap(),
    );
    let mut scheduled = SchedulerMachine::new(
        IntProgram::prepare_scheduler_bundle_from_bytes(
            &[CLASS, COMPANION],
            &[ENTRY, (b"MinimalClass", b"answer", b"()I")],
        )
        .unwrap(),
    )
    .unwrap();
    let first_thread = scheduled.thread_id_at(0).unwrap();
    let second_thread = scheduled.thread_id_at(1).unwrap();

    for _ in 0..600 {
        if single.frame_pc(0) == Some(FLOAT_CALL_PC) {
            break;
        }
        assert!(matches!(single.step(), Step::Advanced { .. }));
    }
    assert_eq!(single.frame_pc(0), Some(FLOAT_CALL_PC));
    assert_paused_float_values(
        &single.frame_locals(0).unwrap(),
        &single.frame_operand_stack(0).unwrap(),
    );
    assert_eq!(
        single.static_field(b"staticValue", b"F"),
        Some(Value::Float(3.5f32.to_bits()))
    );

    for _ in 0..1_200 {
        if scheduled.thread_frame_pc(first_thread, 0) == Some(FLOAT_CALL_PC) {
            break;
        }
        scheduled.step();
    }
    assert_eq!(
        scheduled.thread_frame_pc(first_thread, 0),
        Some(FLOAT_CALL_PC)
    );
    assert_paused_float_values(
        &scheduled.thread_frame_locals(first_thread, 0).unwrap(),
        &scheduled
            .thread_frame_operand_stack(first_thread, 0)
            .unwrap(),
    );

    assert_eq!(single.run(600), Some(42));
    assert_eq!(scheduled.run(1_200), SchedulerRunStop::Complete);
    for thread in [first_thread, second_thread] {
        assert_eq!(
            scheduled.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
}
