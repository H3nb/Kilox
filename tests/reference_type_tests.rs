// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

const JAR: &[u8] = include_bytes!("fixtures/reference-types-45_3.jar");
const SESSION_JAR: &[u8] = include_bytes!("fixtures/reference-types-session-45_3.jar");
#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, session::SessionError};

const CLASS: &[u8] = b"ReferenceTypesProof";

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn saved_object(vm: &IntMachine, field: &[u8]) -> ObjectId {
    match vm.static_field_for_class(CLASS, field, b"Ljava/lang/Object;") {
        Some(Value::Object(id)) => id,
        value => panic!("missing retained object: {value:?}"),
    }
}

#[test]
fn original_reference_checks_preserve_identity_dispatch_and_exception_types() {
    for entry in [
        b"nullCast".as_slice(),
        b"nullInstanceof",
        b"classInstanceof",
        b"interfaceInstanceof",
        b"interfaceCastIdentity",
        b"subclassCastDispatch",
        b"intArrayCastIdentity",
        b"intArrayInstanceof",
        b"primitiveArrayCastFailure",
        b"mixedImageGraphicsCasts",
    ] {
        let mut vm = machine(entry);
        assert_eq!(vm.run(2_000), Some(0), "{entry:?}");
        if entry == b"mixedImageGraphicsCasts" {
            let image = saved_object(&vm, b"savedImage");
            let graphics = saved_object(&vm, b"savedGraphics");
            assert_eq!(vm.graphics_target(graphics), Some(image));
            assert_eq!(vm.image(image).unwrap().surface().pixels(), [0xff123456]);
        }
    }
    let mut rethrow = machine(b"caughtFailureRethrow");
    assert_eq!(rethrow.run(2_000), Some(0));
    let fault = saved_object(&rethrow, b"savedFailure");
    assert_eq!(fault, saved_object(&rethrow, b"savedFailureAlias"));
    assert_eq!(
        rethrow.exception_class_name(fault),
        Some("java.lang.ClassCastException")
    );
    let mut distinct = machine(b"distinctCastFailures");
    assert_eq!(distinct.run(2_000), Some(0));
    assert_ne!(
        saved_object(&distinct, b"firstFailure"),
        saved_object(&distinct, b"secondFailure")
    );
    let mut uncaught = machine(b"uncaughtCastFailure");
    assert_eq!(uncaught.run(2_000), None);
    assert_eq!(uncaught.failure(), None);
    let fault = uncaught.uncaught_exception().unwrap();
    assert_eq!(
        uncaught.exception_class_name(fault),
        Some("java.lang.ClassCastException")
    );
    assert_eq!(
        uncaught
            .throwable_trace(fault)
            .unwrap()
            .last()
            .unwrap()
            .pc(),
        10
    );
}

#[test]
fn narrowed_references_and_cast_faults_restore_with_array_and_image_profiles() {
    for (entry, _format) in [
        (b"caughtFailureRethrow".as_slice(), 7),
        (b"primitiveArrayCastFailure", 8),
        (b"mixedImageGraphicsCasts", 9),
    ] {
        let mut source = machine(entry);
        let mut expected = source.fork_detached();
        assert_eq!(expected.run(2_000), Some(0));
        let retained_field = if entry == b"mixedImageGraphicsCasts" {
            b"savedGraphics".as_slice()
        } else {
            b"savedFailure".as_slice()
        };
        let mut restored_retained_object = false;
        for _ in 0..2_000 {
            #[cfg(feature = "legacy-checkpoint")]
            match source.checkpoint() {
                Ok(image) => {
                    assert_eq!(&image[8..12], &[0, _format, 0, 13]);
                    let mut restored = machine(entry);
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                    assert_eq!(restored.run(2_000), Some(0));
                    assert_eq!(restored, expected);
                    restored_retained_object |= matches!(
                        source.static_field_for_class(CLASS, retained_field, b"Ljava/lang/Object;"),
                        Some(Value::Object(_))
                    );
                }
                Err(CheckpointError::UnsupportedState) => {}
                error => panic!("unexpected checkpoint result: {error:?}"),
            }
            let mut detached = source.fork_detached();
            assert_eq!(detached.run(2_000), Some(0));
            assert_eq!(detached, expected);
            restored_retained_object |= matches!(
                source.static_field_for_class(CLASS, retained_field, b"Ljava/lang/Object;"),
                Some(Value::Object(_))
            );
            match source.step() {
                Step::GarbageCollected { .. } => continue,
                Step::Advanced { .. } => {}
                Step::Returned(0) => break,
                step => panic!("unexpected type-check stop: {step:?}"),
            }
        }
        assert!(
            restored_retained_object,
            "missing checkpoint of retained {retained_field:?}"
        );
        assert_eq!(source, expected);
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum_core(image: &mut [u8]) {
    let bytes = [&image[..16], &image[20..]].concat();
    image[16..20].copy_from_slice(&rawzip::crc32(&bytes).to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn reference_runtime_downgrade_is_rejected_before_target_mutation() {
    let mut source = machine(b"caughtFailureRethrow");
    for _ in 0..2_000 {
        if matches!(
            source.static_field_for_class(CLASS, b"savedFailure", b"Ljava/lang/Object;"),
            Some(Value::Object(_))
        ) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    let fault = saved_object(&source, b"savedFailure");
    let image = source.checkpoint().unwrap();
    let mut target = machine(b"caughtFailureRethrow");
    let before = target.checkpoint().unwrap();
    let mut bad = image.clone();
    bad[10..12].copy_from_slice(&11u16.to_be_bytes());
    rechecksum_core(&mut bad);
    assert_eq!(
        target.restore_checkpoint(&bad),
        Err(CheckpointError::UnsupportedRuntimeVersion)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    target.restore_checkpoint(&image).unwrap();
    assert_eq!(target, source);
    assert_eq!(saved_object(&target, b"savedFailure"), fault);
    assert_eq!(target.run(2_000), Some(0));
}

fn timer_session() -> HeadlessSession {
    HeadlessSession::new(
        SESSION_JAR,
        &[
            (CLASS, b"suspendedCastFailure", b"()I"),
            (CLASS, b"nullCast", b"()I"),
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn typed_cast_local_and_alias_survive_timer_restore_pause_and_speed_change() {
    let mut source = timer_session();
    assert_eq!(source.run(2_000), SchedulerRunStop::Quiescent);
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[62..66], &[0, 7, 0, 24]);
        let mut restored = timer_session();
        restored.pause();
        restored.set_speed_percent(200).unwrap();
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = {
        let mut vm = timer_session();
        assert_eq!(vm.run(2_000), SchedulerRunStop::Quiescent);
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert!(restored.is_paused());
    assert_eq!(restored.drive(100, 1_000), Ok(SchedulerRunStop::Paused));
    #[cfg(feature = "legacy-checkpoint")]
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
    restored.resume();
    assert_eq!(restored.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
    source.advance_time(10).unwrap();
    assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
    let scheduler = restored.scheduler();
    let fault = scheduler
        .static_object_field_for_class(CLASS, b"savedFailure", b"Ljava/lang/Object;")
        .expect("resumed cast did not retain its fault");
    assert_eq!(
        scheduler.exception_class_name(fault),
        Some("java.lang.ClassCastException")
    );
}

fn callback_session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        SESSION_JAR,
        CLASS,
        &[CallbackEntry {
            receiver_class: CLASS,
            name: b"castTick",
            descriptor: b"(I)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn independent_cast_callback_keeps_its_array_free_runtime_and_activation() {
    let pending = || {
        let mut source = callback_session();
        assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
        let receiver = source.scheduler().launch_receiver().unwrap();
        let context = source
            .spawn_callback(receiver, b"castTick", Some(7))
            .unwrap();
        assert_eq!(source.run(2_000), SchedulerRunStop::Quiescent);
        (source, context)
    };
    let (mut source, context) = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[62..66], &[0, 7, 0, 24]);
        let mut restored = callback_session();
        assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
        let before = restored.checkpoint().unwrap();
        let core_len = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
        for version in [15u16, 22] {
            let mut bad = image.clone();
            bad[64..66].copy_from_slice(&version.to_be_bytes());
            rechecksum_core(&mut bad[54..54 + core_len]);
            let end = bad.len() - 4;
            let checksum = rawzip::crc32(&bad[..end]);
            bad[end..].copy_from_slice(&checksum.to_be_bytes());
            assert_eq!(
                restored.restore_checkpoint(&bad),
                Err(SessionError::CoreCheckpoint(
                    CheckpointError::ProgramMismatch
                ))
            );
            assert_eq!(restored.checkpoint().unwrap(), before);
        }
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = pending().0;
    for session in [&mut source, &mut restored] {
        session.advance_time(10).unwrap();
        assert_eq!(session.run(2_000), SchedulerRunStop::Complete);
        assert_eq!(
            session
                .scheduler()
                .static_field_for_class(CLASS, b"callbackResult", b"I"),
            Some(Value::Int(49))
        );
        session.retire_callback(context).unwrap();
    }
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
}
