// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{
        PackageProgramError, PrepareError, PrepareErrorKind, ReferenceProgramError,
        SchedulerActivationError, SchedulerRunStop, Value,
    },
    session::{CallbackArgument, HeadlessSession, SessionError},
    surface::Surface,
};
use std::io::Write;

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;

const JAR: &[u8] = include_bytes!("fixtures/midlet-launch.jar");
const CLASS: &[u8] = b"MidletLaunchProof";

fn open() -> HeadlessSession {
    HeadlessSession::new_for_midlet(JAR, CLASS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn trace(session: &HeadlessSession) -> i32 {
    let receiver = session.scheduler().launch_receiver().unwrap();
    let Some(Value::Int(value)) = session.scheduler().instance_field(receiver, b"trace", b"I")
    else {
        panic!("missing MIDlet trace");
    };
    value
}

#[test]
fn midlet_subclass_constructs_and_restores_a_lifecycle_hook() {
    for unconditional in [false, true] {
        let mut source = open();
        assert_eq!(source.run(100), SchedulerRunStop::Complete);
        assert_eq!(trace(&source), 0);
        #[cfg(feature = "legacy-checkpoint")]
        {
            let constructed = source.checkpoint().unwrap();
            let mut initially_restored = open();
            initially_restored.restore_checkpoint(&constructed).unwrap();
            assert_eq!(initially_restored.checkpoint().unwrap(), constructed);
        }
        let reach_callback = |source: &mut HeadlessSession| {
            let receiver = source.scheduler().launch_receiver().unwrap();
            assert_eq!(source.spawn_callback(receiver, b"startApp", None), Ok(2));
            assert_eq!(source.run(3), SchedulerRunStop::BudgetExhausted);
        };
        reach_callback(&mut source);
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            assert_eq!(&image[64..66], &16u16.to_be_bytes());
            let mut target = open();
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = {
            let mut vm = open();
            assert_eq!(vm.run(100), SchedulerRunStop::Complete);
            assert_eq!(trace(&vm), 0);
            reach_callback(&mut vm);
            vm
        };
        let receiver = target.scheduler().launch_receiver().unwrap();
        target.pause();
        target.set_speed_percent(200).unwrap();
        assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
        target.resume();
        for (session, elapsed, budget) in [(&mut source, 10, 100), (&mut target, 5, 50)] {
            assert_eq!(
                session.drive(elapsed, budget),
                Ok(SchedulerRunStop::Complete)
            );
            assert_eq!(trace(session), 1);
            session.retire_callback(2).unwrap();
        }
        #[cfg(feature = "legacy-checkpoint")]
        {
            assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
            let retired = target.checkpoint().unwrap();
            let mut restored_without_independent_context = open();
            restored_without_independent_context
                .restore_checkpoint(&retired)
                .unwrap();
            assert_eq!(
                restored_without_independent_context.checkpoint().unwrap(),
                retired
            );
        }
        target.pause();
        assert_eq!(
            target.activate_callback(0, receiver, b"pauseApp", None),
            Err(SchedulerActivationError::Paused)
        );
        assert_eq!(trace(&target), 1);
        target.resume();
        for (name, id) in [(b"pauseApp".as_slice(), 3), (b"startApp", 4)] {
            assert_eq!(target.activate_callback(0, receiver, name, None), Ok(id));
            assert_eq!(target.run(100), SchedulerRunStop::Complete);
        }
        assert_eq!(
            target.activate_typed_callback(
                0,
                receiver,
                b"destroyApp",
                CallbackArgument::Boolean(unconditional),
            ),
            Ok(5)
        );
        assert_eq!(target.run(100), SchedulerRunStop::Complete);
        assert_eq!(trace(&target), if unconditional { 1213 } else { 1214 });
        assert_eq!(
            target.scheduler().object_count(),
            2,
            "MIDlet and emergency OutOfMemoryError"
        );
    }
}

#[test]
fn midlet_mode_rejects_non_midlets_and_guest_midlet_creation() {
    for (jar, class, expected) in [
        (
            include_bytes!("fixtures/protected-constructors.jar").as_slice(),
            b"ProtectedConstructorProof".as_slice(),
            "launch requires a MIDlet subclass",
        ),
        (
            JAR,
            b"MidletCreationProof",
            "guest MIDlet creation unsupported",
        ),
    ] {
        let result =
            HeadlessSession::new_for_midlet(jar, class, Surface::new(1, 1, 0).unwrap()).err();
        assert!(matches!(
            result,
            Some(SessionError::Program(PackageProgramError::Program(
                ReferenceProgramError::Prepare(PrepareError {
                    kind: PrepareErrorKind::UnsupportedMethod(message),
                    ..
                })
            ))) if message == expected
        ));
    }
}

#[test]
fn application_cannot_define_platform_classes_in_midlet_mode() {
    let archive = PackageArchive::open(JAR).unwrap();
    let mut class = archive
        .read("MidletLaunchProof.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let parsed = parse_class(&class).unwrap();
    let name = parsed.class_name_bytes().unwrap();
    let offset = name.as_ptr() as usize - class.as_ptr() as usize;
    let length = name.len();
    for replacement in [b"java/ShadowObject".as_slice(), b"javax/ShadowClass"] {
        assert_eq!(replacement.len(), length);
        class[offset..offset + length].copy_from_slice(replacement);
        let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
        let path = format!("{}.class", std::str::from_utf8(replacement).unwrap());
        let (entry, config) = writer.new_file(&path).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(&class).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
        let jar = writer.finish().unwrap();
        assert!(matches!(
            HeadlessSession::new_for_midlet(&jar, replacement, Surface::new(1, 1, 0).unwrap()),
            Err(SessionError::Program(PackageProgramError::Program(
                ReferenceProgramError::Prepare(PrepareError {
                    kind: PrepareErrorKind::InvalidClassReference,
                    ..
                })
            )))
        ));
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn midlet_checkpoint_rejects_mode_and_runtime_downgrades_without_mutation() {
    let mut source = open();
    assert_eq!(source.run(100), SchedulerRunStop::Complete);
    let image = source.checkpoint().unwrap();
    let mut target = open();
    assert_eq!(target.run(100), SchedulerRunStop::Complete);
    let receiver = target.scheduler().launch_receiver().unwrap();
    target
        .activate_callback(0, receiver, b"startApp", None)
        .unwrap();
    assert_eq!(target.run(100), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();
    const CORE: usize = 54;
    for (runtime, preparation_mode) in [(15u16, 3), (16, 2)] {
        let mut invalid = image.clone();
        invalid[CORE + 10..CORE + 12].copy_from_slice(&runtime.to_be_bytes());
        invalid[CORE + 20] = preparation_mode;
        let length = u32::from_be_bytes(invalid[42..46].try_into().unwrap()) as usize;
        let end = CORE + length;
        let checksum =
            rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..end]].concat());
        invalid[CORE + 16..CORE + 20].copy_from_slice(&checksum.to_be_bytes());
        let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
        *checksum = rawzip::crc32(body).to_be_bytes();
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::ProgramMismatch
            ))
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}
