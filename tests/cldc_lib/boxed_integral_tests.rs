// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};

fn assert_constants(vm: &IntMachine, class: &[u8], descriptor: &[u8], bounds: [Value; 2]) {
    for (name, value) in [b"MIN_VALUE", b"MAX_VALUE"].into_iter().zip(bounds) {
        assert_eq!(
            vm.static_field_for_class(class, name, descriptor),
            Some(value)
        );
    }
}

fn open(fixture: &str, entry: &[u8]) -> IntMachine {
    let bytes = match fixture {
        "BoxedByteProof" => include_bytes!("../fixtures/compiled/BoxedByteProof.class").as_slice(),
        "BoxedLongProof" => include_bytes!("../fixtures/compiled/BoxedLongProof.class").as_slice(),
        "BoxedIntegerProof" => {
            include_bytes!("../fixtures/compiled/BoxedIntegerProof.class").as_slice()
        }
        _ => panic!("unknown fixture {fixture}"),
    };
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], fixture.as_bytes(), entry, b"()I")
            .unwrap();
    let vm = IntMachine::new(program);
    match fixture {
        "BoxedByteProof" => assert_constants(
            &vm,
            b"java/lang/Byte",
            b"B",
            [Value::Int(-128), Value::Int(127)],
        ),
        "BoxedLongProof" => assert_constants(
            &vm,
            b"java/lang/Long",
            b"J",
            [Value::Long(i64::MIN), Value::Long(i64::MAX)],
        ),
        "BoxedIntegerProof" => assert_constants(
            &vm,
            b"java/lang/Integer",
            b"I",
            [Value::Int(i32::MIN), Value::Int(i32::MAX)],
        ),
        _ => panic!("unknown fixture {fixture}"),
    }
    vm
}

fn assert_fault(vm: &IntMachine) {
    let Some(Value::Object(id)) = vm.static_field(b"fault", b"Ljava/lang/NumberFormatException;")
    else {
        panic!("the last parse fault was not retained");
    };
    assert_eq!(
        vm.exception_class_name(id),
        Some("java.lang.NumberFormatException")
    );
    let trace = vm.throwable_trace(id).unwrap();
    assert!(!trace.is_empty());
}

fn advance_to(vm: &mut IntMachine, depth: usize, method: &[u8]) {
    for _ in 0..2_000 {
        if vm.frame_method_signature(depth) == Some((method, b"()I")) {
            return;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("missing checkpoint method {method:?}");
}

#[test]
fn boxed_values_and_parse_faults_preserve_guest_identity() {
    for fixture in ["BoxedLongProof", "BoxedIntegerProof", "BoxedByteProof"] {
        let mut vm = open(fixture, b"answer");
        advance_to(&mut vm, 1, b"verify");
        assert_fault(&vm);
        advance_to(&mut vm, 2, b"completed");
        assert_eq!(vm.run(2_000), Some(42));
    }
}

#[test]
fn integral_parse_fault_executes_without_floating_point() {
    let mut vm = open("BoxedLongProof", b"parseOnly");
    advance_to(&mut vm, 1, b"completed");
    assert_fault(&vm);
    let mut restored = vm.fork_detached();
    assert_fault(&restored);
    assert_eq!(restored.run(2_000), Some(42));
}
