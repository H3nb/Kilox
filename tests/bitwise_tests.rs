// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};

const JAR: &[u8] = include_bytes!("fixtures/bitwise-45_3.jar");
const CLASS: &[u8] = include_bytes!("fixtures/compiled/BitwiseProof.class");
const ENTRIES: &[(&[u8], i32)] = &[
    (b"intCheck", 42),
    (b"longCheck", 42),
    (b"checkpointRoot", 42),
];

fn prepare(entry: &[u8], bundle: bool) -> IntMachine {
    let program = if bundle {
        IntProgram::prepare_class_bundle_from_jar(JAR, b"BitwiseProof", entry, b"()I").unwrap()
    } else {
        IntProgram::prepare_reference_program_from_bytes(CLASS, entry, b"()I").unwrap()
    };
    IntMachine::new(program)
}

#[test]
fn original_int_and_long_bit_operations_execute_in_both_typed_paths() {
    for bundle in [false, true] {
        for &(entry, expected) in ENTRIES {
            let mut vm = prepare(entry, bundle);
            assert_eq!(vm.run(2_000), Some(expected), "{entry:?}, bundle={bundle}");
            if entry == b"checkpointRoot" {
                assert_eq!(
                    vm.static_field(b"checkpointLong", b"J"),
                    Some(Value::Long(0x1122_3344_5566_7788)),
                );
                assert_eq!(
                    vm.static_field(b"checkpointResult", b"J"),
                    Some(Value::Long(0x1122_3344_5566_778f)),
                );
                assert_eq!(
                    vm.static_field(b"checkpointState", b"I"),
                    Some(Value::Int(10))
                );
            }
        }
    }
}

#[test]
fn bitwise_frames_resume_at_each_instruction_without_changing_final_state() {
    for bundle in [false, true] {
        for &(entry, expected) in ENTRIES {
            let mut source = prepare(entry, bundle);
            let mut reference = source.fork_detached();
            assert_eq!(reference.run(2_000), Some(expected));
            for _ in 0..2_000 {
                #[cfg(feature = "legacy-checkpoint")]
                {
                    let image = source.checkpoint().unwrap();
                    let mut restored = prepare(entry, bundle);
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                }
                let mut detached = source.fork_detached();
                assert_eq!(detached.run(2_000), Some(expected));
                assert_eq!(detached, reference);
                match source.step() {
                    Step::GarbageCollected { .. } => continue,
                    Step::Advanced { .. } => {}
                    Step::Returned(result) => {
                        assert_eq!(result, expected);
                        break;
                    }
                    step => panic!("unexpected bitwise execution stop: {step:?}"),
                }
            }
            assert_eq!(
                source.result(),
                Some(expected),
                "fixture exceeded step bound"
            );
        }
    }
}
