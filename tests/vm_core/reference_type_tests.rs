// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::execution::{IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

const JAR: &[u8] = include_bytes!("../fixtures/reference-types-45_3.jar");
const SESSION_JAR: &[u8] = include_bytes!("../fixtures/reference-types-session-45_3.jar");

const CLASS: &[u8] = b"ReferenceTypesProof";

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            JAR,
            CLASS,
            entry,
            b"()I",
            &super::midp_fixture_bundles(),
        )
        .unwrap(),
    )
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
fn narrowed_references_and_cast_faults_work_with_arrays_and_images() {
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
fn typed_cast_local_and_alias_survive_timer_pause_and_speed_change() {
    let mut source = timer_session();
    assert_eq!(source.run(2_000), SchedulerRunStop::Quiescent);
    let mut restored = {
        let mut vm = timer_session();
        assert_eq!(vm.run(2_000), SchedulerRunStop::Quiescent);
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert!(restored.is_paused());
    assert_eq!(restored.drive(100, 1_000), Ok(SchedulerRunStop::Paused));
    restored.resume();
    assert_eq!(restored.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
    source.advance_time(10).unwrap();
    assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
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
}
