// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};

const VERIFY: (&[u8], &[u8]) = (b"verify", b"()I");

fn machine() -> IntMachine {
    let class = include_bytes!("../fixtures/compiled/MathProof.class");
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[class], b"MathProof", b"answer", b"()I")
            .unwrap(),
    )
}

fn assert_operands(vm: &IntMachine) {
    assert_eq!(vm.frame_method_signature(1), Some(VERIFY));
    assert_eq!(
        vm.static_field(b"intMinimum", b"I"),
        Some(Value::Int(i32::MIN))
    );
    assert_eq!(
        vm.static_field(b"longMinimum", b"J"),
        Some(Value::Long(i64::MIN))
    );
    assert_eq!(
        vm.static_field(b"floatNegativeZero", b"F"),
        Some(Value::Float((-0.0_f32).to_bits()))
    );
    assert_eq!(
        vm.static_field(b"doublePositiveZero", b"D"),
        Some(Value::Double(0))
    );
}

fn before_numeric_verification() -> IntMachine {
    let mut vm = machine();
    for _ in 0..100 {
        if vm.frame_method_signature(1) == Some(VERIFY) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_operands(&vm);
    vm
}

#[test]
fn guest_math_preserves_cldc_numeric_operands() {
    let mut vm = before_numeric_verification();
    assert_eq!(vm.run(1_000), Some(42));
}
