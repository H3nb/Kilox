// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/BinaryInputProof.class");
const NAME: &[u8] = b"BinaryInputProof";

fn scheduler() -> SchedulerMachine {
    let roots: &[(&[u8], &[u8], &[u8])] = &[(NAME, b"answer", b"()I"), (NAME, b"observer", b"()I")];
    SchedulerMachine::new(IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], roots).unwrap())
        .unwrap()
}

fn reading_int(vm: &SchedulerMachine) -> bool {
    vm.static_object_field(b"retained", b"Ljava/io/DataInput;")
        .is_some()
        && vm.thread_frame_method_signature(1, 1)
            == Some((b"readInt".as_slice(), b"()I".as_slice()))
        && vm.thread_frame_pc(1, 1) == Some(5)
}

fn finish(vm: &mut SchedulerMachine) {
    assert_eq!(
        vm.run(8_000),
        SchedulerRunStop::Complete,
        "{:?}",
        vm.failure()
    );
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

fn during_int_read() -> SchedulerMachine {
    let mut vm = scheduler();
    for _ in 0..2_000 {
        if reading_int(&vm) {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert!(reading_int(&vm));
    vm
}

#[test]
fn data_input_completes_a_partial_primitive_read() {
    let mut vm = during_int_read();
    finish(&mut vm);
}
