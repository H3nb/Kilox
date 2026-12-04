// SPDX-License-Identifier: GPL-3.0-only
use std::io::Write;

use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{
        IntMachine, IntProgram, PackageProgramError, PrepareError, PrepareErrorKind,
        ReferenceProgramError, SchedulerRunStop, Value,
    },
    session::{CallbackEntry, HeadlessSession, SessionError},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;

const JAR: &[u8] = include_bytes!("fixtures/protected-constructors.jar");
const CLASS: &[u8] = b"ProtectedConstructorProof";

fn open() -> HeadlessSession {
    let callback = CallbackEntry {
        receiver_class: CLASS,
        name: b"tick",
        descriptor: b"()V",
    };
    HeadlessSession::new_for_class(JAR, CLASS, &[callback], Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn values(session: &HeadlessSession) -> (Value, Value) {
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

fn ready_for_tick() -> HeadlessSession {
    let mut source = open();
    assert_eq!(source.run(1), SchedulerRunStop::BudgetExhausted);
    for _ in 0..100 {
        assert_eq!(source.scheduler().launch_receiver(), None);
        #[cfg(feature = "legacy-checkpoint")]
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
    source
}

#[test]
fn protected_superclass_constructor_completes_once_before_callback() {
    let mut source = ready_for_tick();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        let mut target = open();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = ready_for_tick();
    for session in [&mut source, &mut target] {
        assert_eq!(session.run(100), SchedulerRunStop::Complete);
        assert_eq!(values(session), (Value::Int(7), Value::Int(16)));
        assert_eq!(session.scheduler().object_count(), 1);
    }
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
}

#[test]
fn protected_constructor_admits_same_package_allocations_and_checks_cross_package_receivers() {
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
    let mut peer = HeadlessSession::new_for_class(
        JAR,
        b"ProtectedConstructorPeer",
        &[],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(peer.run(100), SchedulerRunStop::Complete);
    assert_eq!(peer.scheduler().object_count(), 2);
    let factory = IntProgram::prepare_class_bundle_from_jar(
        JAR,
        b"ProtectedConstructorBase",
        b"create",
        b"()I",
    )
    .unwrap();
    let mut factory = IntMachine::new(factory);
    assert_eq!(factory.run(100), Some(0));
    assert_eq!(factory.object_count(), 1);

    // Move the original peer into a different package. Its super call stays
    // legal there, but its separate allocation of the base class does not.
    let archive = PackageArchive::open(JAR).unwrap();
    let base = archive
        .read("ProtectedConstructorBase.class")
        .unwrap()
        .unwrap();
    let mut foreign = archive
        .read("ProtectedConstructorPeer.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let name = parse_class(&foreign).unwrap().class_name_bytes().unwrap();
    let start = name.as_ptr() as usize - foreign.as_ptr() as usize;
    const FOREIGN: &[u8] = b"outside/ProtectedPeerXXX";
    assert_eq!(name.len(), FOREIGN.len());
    foreign[start..start + FOREIGN.len()].copy_from_slice(FOREIGN);

    let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
    for (path, bytes) in [
        ("ProtectedConstructorBase.class", base.as_ref()),
        ("outside/ProtectedPeerXXX.class", foreign.as_slice()),
    ] {
        let (entry, config) = writer.new_file(path).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let foreign_jar = writer.finish().unwrap();
    assert!(matches!(
        HeadlessSession::new_for_class(&foreign_jar, FOREIGN, &[], Surface::new(1, 1, 0).unwrap()),
        Err(SessionError::Program(PackageProgramError::Program(
            ReferenceProgramError::Prepare(PrepareError {
                kind: PrepareErrorKind::UnsupportedMethod(
                    "protected constructor requires superclass initialization"
                ),
                ..
            })
        )))
    ));
}
