// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
};

use kilox::execution::{IntMachine, IntProgram, Step};

const CLASSES: &[&[u8]] = &[
    include_bytes!("fixtures/compiled/ObjectStringProof.class"),
    include_bytes!("fixtures/compiled/ObjectStringKey.class"),
    include_bytes!("fixtures/compiled/ObjectStringOverride.class"),
];
const OWNER: &[u8] = b"ObjectStringProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_OBJECT_STRING_CHECKPOINT";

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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn object_description_dispatch_restores_virtual_hash() {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(CLASSES, OWNER, b"answer", b"()I").unwrap();
    let mut machine = IntMachine::new(program);
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        machine.restore_checkpoint(&image).unwrap();
        assert_eq!(machine.checkpoint().unwrap(), image);
        assert_eq!(machine.run(2_000), Some(42));
        return;
    }

    let mut machine = inside_guest_hash();
    let image = machine.checkpoint().unwrap();
    assert_eq!(machine.run(2_000), Some(42));

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "object_description_dispatch_restores_virtual_hash",
        ])
        .env(TRANSFER, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&image).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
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
