// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{CallbackArgument, SchedulerActivationError, SchedulerRunStop},
    session::{CallbackEntry, HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::session::SessionError;

const JAR: &[u8] = include_bytes!("fixtures/callback-sequence.jar");
const CLASS: &[u8] = b"CallbackSequenceProof";
const CALLBACKS: &[CallbackEntry<'_>] = &[
    CallbackEntry {
        receiver_class: CLASS,
        name: b"enter",
        descriptor: b"()V",
    },
    CallbackEntry {
        receiver_class: CLASS,
        name: b"suspend",
        descriptor: b"()V",
    },
    CallbackEntry {
        receiver_class: CLASS,
        name: b"close",
        descriptor: b"()V",
    },
];

fn open() -> HeadlessSession {
    HeadlessSession::new_for_class(JAR, CLASS, CALLBACKS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

#[test]
fn equal_logical_ids_from_distinct_vms_cannot_activate_each_other() {
    let mut source = open();
    let mut target = open();
    assert_eq!(source.run(100), SchedulerRunStop::Complete);
    assert_eq!(target.run(100), SchedulerRunStop::Complete);
    let source_receiver = source.scheduler().launch_receiver().unwrap();
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(source_receiver.logical_id(), target_receiver.logical_id());
    assert_ne!(source_receiver, target_receiver);

    #[cfg(feature = "legacy-checkpoint")]
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.activate_callback(0, source_receiver, b"enter", None),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    assert_eq!(
        target.activate_typed_callback(0, source_receiver, b"enter", CallbackArgument::None),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    assert_eq!(
        target.spawn_callback(source_receiver, b"enter", None),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    assert_eq!(
        target.spawn_typed_callback(source_receiver, b"enter", CallbackArgument::None),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), before);

    let input = TimedInput {
        at_nanos: 0,
        key: KeyInput::Pressed(4),
    };
    target.enqueue_input(input).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let queued = target.checkpoint().unwrap();
    assert_eq!(
        target.dispatch_ready_input_to_callback(0, source_receiver, b"enter", b"close"),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    assert_eq!(target.timeline().ready_input(), Some(input));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), queued);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn failed_restore_preserves_current_handle_scope() {
    let mut session = open();
    assert_eq!(session.run(100), SchedulerRunStop::Complete);
    let receiver = session.scheduler().launch_receiver().unwrap();
    let mut invalid = session.checkpoint().unwrap();
    invalid[0] ^= 1;
    assert!(matches!(
        session.restore_checkpoint(&invalid),
        Err(SessionError::InvalidImage)
    ));

    assert_eq!(
        session.activate_callback(0, receiver, b"enter", None),
        Ok(2)
    );
    assert_eq!(session.run(100), SchedulerRunStop::Quiescent);
}
