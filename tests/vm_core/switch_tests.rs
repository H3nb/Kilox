// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/SwitchProof.class");
const JAR: &[u8] = include_bytes!("../fixtures/switches-45_3.jar");
const CALLBACK_JAR: &[u8] = include_bytes!("../fixtures/switch-callback-45_3.jar");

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
            let mut restored = {
                let mut vm = pending();
                vm.pause();
                vm.set_speed_percent(200).unwrap();
                vm
            };
            assert!(restored.is_paused());
            assert_eq!(restored.drive(100, 1_000), Ok(SchedulerRunStop::Paused));

            restored.resume();
            assert_eq!(restored.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
            source.advance_time(10).unwrap();
            assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
            assert_eq!(callback_field(&restored, b"result"), Value::Int(result));
        }
    }
}
