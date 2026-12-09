// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome, Step,
    Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/TypedReferenceArrayProof.class");
const COMPANION: &[u8] = include_bytes!("../fixtures/compiled/MinimalClass.class");
const ENTRY: (&[u8], &[u8], &[u8]) = (b"TypedReferenceArrayProof", b"answer", b"()I");
const CHECKPOINT_CALL_PC: usize = 93;

#[test]
fn typed_reference_arrays_preserve_components_and_copy_prefix() {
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
    let thread = scheduled.thread_id_at(0).unwrap();

    for _ in 0..1_000 {
        if single.frame_pc(0) == Some(CHECKPOINT_CALL_PC) {
            break;
        }
        assert!(matches!(single.step(), Step::Advanced { .. }));
    }
    assert_eq!(single.frame_pc(0), Some(CHECKPOINT_CALL_PC));
    for _ in 0..2_000 {
        if scheduled.thread_frame_pc(thread, 0) == Some(CHECKPOINT_CALL_PC) {
            break;
        }
        scheduled.step();
    }
    assert_eq!(
        scheduled.thread_frame_pc(thread, 0),
        Some(CHECKPOINT_CALL_PC)
    );

    let Some(Value::Object(strings)) =
        single.static_field(b"staticStrings", b"[Ljava/lang/String;")
    else {
        panic!("static String array must be live");
    };
    assert_eq!(
        single.object_class_name(strings),
        Some(b"[Ljava/lang/String;".as_slice())
    );
    assert_eq!(single.run(2_000), Some(42));
    assert_eq!(scheduled.run(3_000), SchedulerRunStop::Complete);
    assert_eq!(
        scheduled.thread_terminal_outcome(thread),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}
