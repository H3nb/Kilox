// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value,
};

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/BinaryOutputProof.class");
const NAME: &[u8] = b"BinaryOutputProof";

fn scheduler() -> SchedulerMachine {
    let roots: &[(&[u8], &[u8], &[u8])] = &[(NAME, b"answer", b"()I"), (NAME, b"observer", b"()I")];
    SchedulerMachine::new(IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], roots).unwrap())
        .unwrap()
}

fn writing_int(vm: &SchedulerMachine) -> bool {
    let Some(sink) = vm.static_object_field(b"retained", b"Ljava/io/ByteArrayOutputStream;") else {
        return false;
    };
    vm.thread_frame_method_signature(1, 1) == Some((b"writeInt".as_slice(), b"(I)V".as_slice()))
        && vm.instance_field(sink, b"count", b"I") == Some(Value::Int(8))
}

fn finish(vm: &mut SchedulerMachine) {
    // The fixture verifies rejection of a 32 Ki-unit string. Java counts its
    // encoded length under the scheduler before issuing any output writes.
    // Run in slices so the fast hot-loop executes instead of 900k single-steps.
    for _ in 0..128 {
        if vm.static_field(b"didClose", b"I") == Some(Value::Int(1)) {
            break;
        }
        let stop = vm.run(8_000);
        if stop == SchedulerRunStop::Complete {
            break;
        }
        assert_eq!(
            stop,
            SchedulerRunStop::BudgetExhausted,
            "{:?}",
            vm.failure()
        );
    }
    assert_eq!(vm.static_field(b"didClose", b"I"), Some(Value::Int(1)));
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

fn during_int_write() -> SchedulerMachine {
    let mut vm = scheduler();
    for _ in 0..2_000 {
        if writing_int(&vm) {
            break;
        }
        assert!(
            !matches!(vm.step(), SchedulerStep::Complete),
            "{:?}",
            vm.failure()
        );
    }
    assert!(writing_int(&vm));
    vm
}

#[test]
fn data_output_completes_a_partial_primitive_write_once() {
    let mut vm = during_int_write();
    finish(&mut vm);
}
