// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::execution::{IntMachine, IntProgram, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

const CLASS: &[u8] = include_bytes!("fixtures/compiled/SwitchProof.class");
const JAR: &[u8] = include_bytes!("fixtures/switches-45_3.jar");
const CALLBACK_JAR: &[u8] = include_bytes!("fixtures/switch-callback-45_3.jar");

fn machine(entry: &[u8], bundle: bool) -> IntMachine {
    let program = if bundle {
        IntProgram::prepare_class_bundle_from_jar(JAR, b"SwitchProof", entry, b"()I").unwrap()
    } else {
        IntProgram::prepare_reference_program_from_bytes(CLASS, entry, b"()I").unwrap()
    };
    IntMachine::new(program)
}

#[test]
fn original_dense_sparse_fallthrough_and_nested_switches_execute() {
    for bundle in [false, true] {
        for entry in [
            b"denseRoot".as_slice(),
            b"sparseRoot",
            b"sharedFallthroughRoot",
            b"nestedLoopRoot",
        ] {
            assert_eq!(machine(entry, bundle).run(2_000), Some(0), "{entry:?}");
        }
    }
}

#[test]
fn frames_before_and_after_switches_fork_at_every_instruction() {
    for bundle in [false, true] {
        for entry in [b"denseRoot".as_slice(), b"sparseRoot"] {
            let mut source = machine(entry, bundle);
            let mut expected = source.fork_detached();
            assert_eq!(expected.run(2_000), Some(0));
            for _ in 0..2_000 {
                #[cfg(feature = "legacy-checkpoint")]
                {
                    let image = source.checkpoint().unwrap();
                    assert_eq!(&image[8..12], &[0, 7, 0, 7]);
                    let mut restored = machine(entry, bundle);
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                }
                let mut restored = source.fork_detached();
                assert_eq!(restored.run(2_000), Some(0));
                assert_eq!(restored, expected);
                match source.step() {
                    Step::GarbageCollected { .. } => continue,
                    Step::Advanced { .. } => {}
                    Step::Returned(0) => break,
                    step => panic!("unexpected switch stop: {step:?}"),
                }
            }
            assert_eq!(source, expected);
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let bytes = [&image[..16], &image[20..]].concat();
    image[16..20].copy_from_slice(&rawzip::crc32(&bytes).to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn switch_padding_and_payload_cannot_be_restored_as_instruction_pcs() {
    for bundle in [false, true] {
        let mut source = machine(b"denseRoot", bundle);
        for _ in 0..100 {
            if source.frames().len() == 2 && source.frame_pc(1) == Some(1) {
                break;
            }
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        assert_eq!(
            source.frame_method_signature(1),
            Some((b"denseValue".as_slice(), b"(I)I".as_slice()))
        );
        assert_eq!(source.frame_pc(1), Some(1));
        assert_eq!(source.operand_stack(), [Value::Int(-3)]);
        let image = source.checkpoint().unwrap();
        // This fixture's final frame has one int local and one int operand.
        let mut encoded_frame = Vec::from((source.frames()[1].method_id() as u16).to_be_bytes());
        encoded_frame.extend([0, 1, 1, 0, 2, 0, 0, 1, 1]);
        encoded_frame.extend((-3i32).to_be_bytes());
        encoded_frame.extend([0, 1, 1]);
        encoded_frame.extend((-3i32).to_be_bytes());
        assert!(image.ends_with(&encoded_frame));
        let pc_offset = image.len() - encoded_frame.len() + 2;
        let mut target = machine(b"denseRoot", bundle);
        let before = target.checkpoint().unwrap();
        for pc in [2u16, 4, 12, 20] {
            let mut bad = image.clone();
            bad[pc_offset..pc_offset + 2].copy_from_slice(&pc.to_be_bytes());
            rechecksum(&mut bad);
            assert_eq!(
                target.restore_checkpoint(&bad),
                Err(CheckpointError::InvalidFrame)
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.run(2_000), Some(0));
    }
}

fn callback_session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        CALLBACK_JAR,
        b"SwitchCallbackProof",
        &[CallbackEntry {
            receiver_class: b"SwitchCallbackProof",
            name: b"select",
            descriptor: b"(I)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn callback_field(session: &HeadlessSession, field: &[u8]) -> Value {
    let receiver = session.scheduler().launch_receiver().unwrap();
    session
        .scheduler()
        .instance_field(receiver, field, b"I")
        .unwrap()
}

#[test]
fn suspended_switch_callback_keeps_locals_in_fixed_and_independent_contexts() {
    for independent in [false, true] {
        for (key, seen, result) in [(1, 21, 26), (i32::MIN, -1, 99)] {
            let pending = || {
                let mut source = callback_session();
                assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
                let receiver = source.scheduler().launch_receiver().unwrap();
                if independent {
                    source
                        .spawn_callback(receiver, b"select", Some(key))
                        .unwrap();
                } else {
                    source
                        .activate_callback(0, receiver, b"select", Some(key))
                        .unwrap();
                }
                assert_eq!(source.run(1_000), SchedulerRunStop::Quiescent);
                assert_eq!(callback_field(&source, b"seen"), Value::Int(seen));
                assert_eq!(callback_field(&source, b"result"), Value::Int(0));
                source
            };
            let mut source = pending();
            #[cfg(feature = "legacy-checkpoint")]
            let mut restored = {
                let image = source.checkpoint().unwrap();
                assert_eq!(
                    &image[62..66],
                    &[0, 7, 0, if independent { 15 } else { 12 }]
                );
                let mut restored = callback_session();
                restored.pause();
                restored.set_speed_percent(200).unwrap();
                restored.restore_checkpoint(&image).unwrap();
                restored
            };
            #[cfg(not(feature = "legacy-checkpoint"))]
            let mut restored = {
                let mut vm = pending();
                vm.pause();
                vm.set_speed_percent(200).unwrap();
                vm
            };
            assert!(restored.is_paused());
            assert_eq!(restored.drive(100, 1_000), Ok(SchedulerRunStop::Paused));

            #[cfg(feature = "legacy-checkpoint")]
            assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
            restored.resume();
            assert_eq!(restored.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
            source.advance_time(10).unwrap();
            assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
            assert_eq!(callback_field(&restored, b"result"), Value::Int(result));
            #[cfg(feature = "legacy-checkpoint")]
            assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
        }
    }
}
