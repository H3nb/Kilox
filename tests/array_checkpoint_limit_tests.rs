// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::execution::{CheckpointError, IntMachine, IntProgram, Step, Value};

const JAR: &[u8] = include_bytes!("fixtures/primitive-arrays-45_3.jar");

fn machine() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(
            JAR,
            b"PrimitiveArrayProof",
            b"maximumArray",
            b"()I",
        )
        .unwrap(),
    )
}

#[test]
fn maximum_array_checkpoint_exceeds_legacy_cap_and_restores_without_losing_contents() {
    let mut source = machine();
    let array = (0..1_000)
        .find_map(|_| {
            if let Some(Value::Object(id)) = source.static_field(b"savedInts", b"[I") {
                return Some(id);
            }
            assert!(matches!(source.step(), Step::Advanced { .. }));
            None
        })
        .expect("publish the maximum array within the instruction bound");
    let image = source.checkpoint().unwrap();
    assert!(image.len() > 4 * 1024 * 1024);
    assert!(image.len() < 8 * 1024 * 1024);
    assert_eq!(&image[8..12], &[0, 8, 0, 8]);
    let mut target = machine();
    let before = target.checkpoint().unwrap();
    let mut downgraded = image.clone();
    downgraded[8..10].copy_from_slice(&7u16.to_be_bytes());
    assert_eq!(
        target.restore_checkpoint(&downgraded),
        Err(CheckpointError::UnsupportedFormatVersion)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    target.restore_checkpoint(&image).unwrap();
    assert_eq!(target.checkpoint().unwrap(), image);
    let values = target.int_array(array).unwrap();
    assert_eq!(values.len(), 1_048_576);
    assert!(values.iter().all(|value| *value == 0));
    assert_eq!(target.run(100), Some(1_048_576));
}
