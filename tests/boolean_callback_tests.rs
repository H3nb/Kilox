// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    execution::{SchedulerActivationError, SchedulerRunStop, Value},
    session::{CallbackArgument, CallbackEntry, HeadlessSession},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/boolean-callbacks.jar");
const CLASS: &[u8] = b"BooleanCallbackProof";

fn open() -> HeadlessSession<'static> {
    let callbacks = [b"(I)V".as_slice(), b"(Z)V"].map(|descriptor| CallbackEntry {
        receiver_class: CLASS,
        name: b"select",
        descriptor,
    });
    HeadlessSession::new_for_class(JAR, CLASS, &callbacks, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn trace(session: &HeadlessSession<'_>) -> i32 {
    let receiver = session.scheduler().launch_receiver().unwrap();
    let Some(Value::Int(value)) = session.scheduler().instance_field(receiver, b"trace", b"I")
    else {
        panic!("missing boolean callback trace");
    };
    value
}

#[test]
fn boolean_callbacks_preserve_arguments_and_select_exact_overloads_after_restore() {
    for enabled in [false, true] {
        let mut source = open();
        assert_eq!(source.run(100), SchedulerRunStop::Complete);
        let receiver = source.scheduler().launch_receiver().unwrap();
        source.pause();
        let before = source.checkpoint().unwrap();
        assert_eq!(
            source.activate_typed_callback(
                0,
                receiver,
                b"select",
                CallbackArgument::Boolean(enabled),
            ),
            Err(SchedulerActivationError::Paused)
        );
        assert_eq!(
            source.spawn_typed_callback(receiver, b"select", CallbackArgument::Boolean(enabled),),
            Err(SchedulerActivationError::Paused)
        );
        assert_eq!(source.checkpoint().unwrap(), before);
        source.resume();
        assert_eq!(
            source.activate_callback(0, receiver, b"select", None),
            Err(SchedulerActivationError::UnpreparedCallback)
        );
        assert_eq!(
            source.activate_typed_callback(
                0,
                receiver,
                b"select",
                CallbackArgument::Boolean(enabled),
            ),
            Ok(2)
        );
        assert_eq!(source.run(100), SchedulerRunStop::Quiescent);
        let image = source.checkpoint().unwrap();
        let mut target = open();
        target.restore_checkpoint(&image).unwrap();
        let receiver = target.scheduler().launch_receiver().unwrap();
        for session in [&mut source, &mut target] {
            session.advance_time(5).unwrap();
            assert_eq!(session.run(100), SchedulerRunStop::Complete);
            assert_eq!(trace(session), if enabled { 1 } else { 2 });
        }
        assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());

        assert_eq!(
            target.activate_callback(0, receiver, b"select", Some(7)),
            Ok(3)
        );
        assert_eq!(target.run(100), SchedulerRunStop::Complete);
        assert_eq!(trace(&target), if enabled { 13 } else { 23 });
        assert_eq!(
            target.spawn_typed_callback(receiver, b"select", CallbackArgument::Boolean(!enabled),),
            Ok(4)
        );
        assert_eq!(target.run(100), SchedulerRunStop::Quiescent);
        let mut restored = open();
        restored
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        for session in [&mut target, &mut restored] {
            session.advance_time(5).unwrap();
            assert_eq!(session.run(100), SchedulerRunStop::Complete);
            assert_eq!(trace(session), if enabled { 132 } else { 231 });
            session.retire_callback(4).unwrap();
        }
        assert_eq!(target.checkpoint().unwrap(), restored.checkpoint().unwrap());
    }
}
