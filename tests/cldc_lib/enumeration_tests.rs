// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};

fn machine() -> IntMachine {
    let classes = [include_bytes!("../fixtures/compiled/EnumerationProof.class").as_slice()];
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &classes,
        b"EnumerationProof",
        b"answer",
        b"()I",
    )
    .unwrap();
    IntMachine::new(program)
}

fn finish(vm: &mut IntMachine) {
    let Some(Value::Object(id)) =
        vm.static_field(b"exhausted", b"Ljava/util/NoSuchElementException;")
    else {
        panic!("missing caught exhaustion exception");
    };
    assert_eq!(
        vm.exception_class_name(id),
        Some("java.util.NoSuchElementException")
    );
    assert_eq!(vm.throwable_trace(id).unwrap().len(), 2);
    assert_eq!(vm.run(2_000), Some(42));
}

fn pending_exhaustion() -> IntMachine {
    let mut vm = machine();
    const CHECKPOINT_METHOD: (&[u8], &[u8]) = (b"afterCheckpoint", b"()I");
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == Some(CHECKPOINT_METHOD) {
            break;
        }
        let step = vm.step();
        assert!(
            matches!(step, Step::Advanced { .. } | Step::GarbageCollected { .. }),
            "{step:?}"
        );
    }
    assert_eq!(vm.frame_method_signature(1), Some(CHECKPOINT_METHOD));
    vm
}

#[test]
fn enumeration_dispatch_and_exhaustion_resume() {
    let mut vm = pending_exhaustion();
    finish(&mut vm);
}
