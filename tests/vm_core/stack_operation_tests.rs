// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};

fn machine() -> IntMachine {
    let bytes = include_bytes!("../fixtures/compiled/StackOpsProof.class");
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], b"StackOpsProof", b"answer", b"()I")
            .unwrap();
    IntMachine::new(program)
}

fn after_long_array_permutation(vm: &IntMachine) -> bool {
    matches!(
        vm.operand_stack()[..],
        [
            ..,
            Value::Long(15),
            Value::Object(_),
            Value::Int(0),
            Value::Long(15)
        ]
    )
}

fn after_long_array_assignment() -> IntMachine {
    let mut vm = machine();
    for _ in 0..512 {
        if after_long_array_permutation(&vm) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert!(after_long_array_permutation(&vm));
    vm
}

#[test]
fn guest_assignment_permutations_preserve_the_operand_stack() {
    let mut vm = after_long_array_assignment();
    assert_eq!(vm.run(512), Some(42));
}
