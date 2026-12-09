// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step};

const CLASSES: &[&[u8]] = &[
    include_bytes!("../fixtures/compiled/ObjectStringProof.class"),
    include_bytes!("../fixtures/compiled/ObjectStringKey.class"),
    include_bytes!("../fixtures/compiled/ObjectStringOverride.class"),
];
const OWNER: &[u8] = b"ObjectStringProof";

fn inside_guest_hash() -> IntMachine {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(CLASSES, OWNER, b"answer", b"()I").unwrap();
    let mut machine = IntMachine::new(program);
    for _ in 0..2_000 {
        let step = machine.step();
        assert!(
            matches!(step, Step::Advanced { .. } | Step::GarbageCollected { .. }),
            "{step:?}"
        );
        if machine.frame_method_signature(2) != Some((b"hashCode", b"()I")) {
            continue;
        }
        return machine;
    }
    panic!("fixture did not reach the guest hash override");
}

#[test]
fn object_description_dispatches_virtual_hash() {
    let mut machine = inside_guest_hash();
    assert_eq!(machine.run(2_000), Some(42));
}

#[test]
fn vector_inherits_default_object_description() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        CLASSES,
        OWNER,
        b"unboundVectorDescription",
        b"()I",
    )
    .expect("Vector.toString() should resolve via Object.toString()");
    let mut vm = IntMachine::new(program);
    assert!(vm.run(10_000).is_some());
}
