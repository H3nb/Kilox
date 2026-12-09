// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Value,
};

const BUFFER: &[u8] = include_bytes!("../fixtures/compiled/ByteInputProof.class");
const DEFAULT: &[u8] = include_bytes!("../fixtures/compiled/DefaultInputProof.class");

fn scheduler() -> SchedulerMachine {
    let roots = [
        (
            b"ByteInputProof".as_slice(),
            b"answer".as_slice(),
            b"()I".as_slice(),
        ),
        (
            b"ByteInputProof".as_slice(),
            b"observer".as_slice(),
            b"()I".as_slice(),
        ),
    ];
    SchedulerMachine::new(
        IntProgram::prepare_scheduler_bundle_from_bytes(&[BUFFER], &roots).unwrap(),
    )
    .unwrap()
}

fn finish(vm: &mut SchedulerMachine) {
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

fn with_retained_input() -> SchedulerMachine {
    let mut vm = scheduler();
    for _ in 0..2_000 {
        if matches!(
            vm.static_field(b"retained", b"Ljava/io/InputStream;"),
            Some(Value::Object(_))
        ) {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert!(vm
        .static_object_field(b"retained", b"Ljava/io/InputStream;")
        .is_some());
    vm
}

#[test]
fn byte_array_alias_and_mark_survive_until_read_completion() {
    let mut vm = with_retained_input();
    finish(&mut vm);
}

#[test]
fn input_stream_dispatches_byte_reads_and_preserves_partial_transfers() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[DEFAULT],
        b"DefaultInputProof",
        b"answer",
        b"()I",
    )
    .unwrap();
    let mut vm = IntMachine::new(program);
    let read_range = Some((b"read".as_slice(), b"([BII)I".as_slice()));
    for _ in 0..2_000 {
        if vm.frame_method_signature(2) == read_range {
            break;
        }
        assert!(matches!(vm.step(), kilox::execution::Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_method_signature(2), read_range);
    let mut recovered = vm.fork_detached();
    assert_eq!(recovered.run(20_000), Some(42), "{:?}", recovered.failure());
}
