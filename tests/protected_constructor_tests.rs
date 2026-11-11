// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    execution::{
        CheckpointError, IntProgram, PackageProgramError, PrepareError, PrepareErrorKind,
        ReferenceProgramError, SchedulerRunStop, Value,
    },
    session::{CallbackEntry, HeadlessSession, SessionError},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/protected-constructors.jar");
const CLASS: &[u8] = b"ProtectedConstructorProof";

fn open() -> HeadlessSession<'static> {
    let callback = CallbackEntry {
        receiver_class: CLASS,
        name: b"tick",
        descriptor: b"()V",
    };
    HeadlessSession::new_for_class(JAR, CLASS, &[callback], Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn values(session: &HeadlessSession<'_>) -> (Value, Value) {
    let receiver = session.scheduler().launch_receiver().unwrap();
    (
        session
            .scheduler()
            .instance_field(receiver, b"baseValue", b"I")
            .unwrap(),
        session
            .scheduler()
            .instance_field(receiver, b"childValue", b"I")
            .unwrap(),
    )
}

#[test]
fn protected_superclass_constructor_completes_once_before_callback_restore() {
    let mut source = open();
    assert_eq!(source.run(1), SchedulerRunStop::BudgetExhausted);
    for _ in 0..100 {
        assert_eq!(source.scheduler().launch_receiver(), None);
        assert_eq!(
            source.checkpoint(),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::UnsupportedState
            ))
        );
        match source.run(1) {
            SchedulerRunStop::BudgetExhausted => {}
            SchedulerRunStop::Complete => break,
            stop => panic!("unexpected constructor stop {stop:?}"),
        }
    }
    assert_eq!(values(&source), (Value::Int(7), Value::Int(9)));
    let receiver = source.scheduler().launch_receiver().unwrap();
    assert_eq!(source.activate_callback(0, receiver, b"tick", None), Ok(2));
    assert_eq!(source.run(3), SchedulerRunStop::BudgetExhausted);
    let image = source.checkpoint().unwrap();
    let mut target = open();
    target.restore_checkpoint(&image).unwrap();
    for session in [&mut source, &mut target] {
        assert_eq!(session.run(100), SchedulerRunStop::Complete);
        assert_eq!(values(session), (Value::Int(7), Value::Int(16)));
        assert_eq!(session.scheduler().object_count(), 1);
    }
    assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
}

#[test]
fn protected_constructor_cannot_be_a_host_launch_or_a_peer_allocation() {
    assert!(matches!(
        HeadlessSession::new_for_class(
            JAR,
            b"ProtectedConstructorBase",
            &[],
            Surface::new(1, 1, 0).unwrap(),
        ),
        Err(SessionError::Program(PackageProgramError::Program(
            ReferenceProgramError::Prepare(PrepareError {
                kind: PrepareErrorKind::UnsupportedMethod(
                    "launch method has unsupported access flags"
                ),
                ..
            })
        )))
    ));
    let peer = HeadlessSession::new_for_class(
        JAR,
        b"ProtectedConstructorPeer",
        &[],
        Surface::new(1, 1, 0).unwrap(),
    )
    .err();
    let ordinary = IntProgram::prepare_class_bundle_from_jar(
        JAR,
        b"ProtectedConstructorBase",
        b"create",
        b"()I",
    )
    .err();
    for error in [peer, ordinary.map(SessionError::Program)] {
        assert!(matches!(
            error,
            Some(SessionError::Program(PackageProgramError::Program(
                ReferenceProgramError::Prepare(PrepareError {
                    kind: PrepareErrorKind::UnsupportedMethod(
                        "protected constructor requires superclass initialization"
                    ),
                    ..
                })
            )))
        ));
    }
}
