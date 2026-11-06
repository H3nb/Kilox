// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    classfile::parse_class,
    execution::{
        IntProgram, ObjectId, PrepareError, PrepareErrorKind, ReferenceProgramError,
        SchedulerActivationError, SchedulerRunStop, Value,
    },
    session::{CallbackEntry, HeadlessSession},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/callback-sequence.jar");
const LEGACY_JAR: &[u8] = include_bytes!("fixtures/callback-sequence-45_3.jar");
const CLASS: &[u8] = b"CallbackSequenceProof";

fn open(jar: &[u8]) -> HeadlessSession<'_> {
    let callbacks = [b"enter".as_slice(), b"suspend", b"close"].map(|name| CallbackEntry {
        receiver_class: CLASS,
        name,
        descriptor: b"()V",
    });
    HeadlessSession::new_for_class(jar, CLASS, &callbacks, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn trace(session: &HeadlessSession<'_>, receiver: ObjectId) -> i32 {
    let Some(Value::Int(trace)) = session
        .scheduler()
        .instance_field_for_class(receiver, CLASS, b"trace", b"I")
    else {
        panic!("missing callback trace");
    };
    trace
}

#[test]
fn no_argument_callbacks_keep_one_receiver_across_pause_and_restore() {
    for jar in [JAR, LEGACY_JAR] {
        check_callback_sequence(jar);
    }
}

fn check_callback_sequence(jar: &[u8]) {
    let mut source = open(jar);
    assert_eq!(source.run(100), SchedulerRunStop::Complete);
    let receiver = source.scheduler().launch_receiver().unwrap();
    assert_eq!(source.activate_callback(0, receiver, b"enter", None), Ok(2));
    assert_eq!(source.run(100), SchedulerRunStop::Quiescent);
    assert_eq!(trace(&source, receiver), 1);
    assert_eq!(
        source.activate_callback(0, receiver, b"suspend", None),
        Err(SchedulerActivationError::RootStillActive)
    );

    source.pause();
    let image = source.checkpoint().unwrap();
    let mut target = open(jar);
    target.pause();
    target.set_speed_percent(200).unwrap();
    target.restore_checkpoint(&image).unwrap();
    assert_eq!(target.scheduler().launch_receiver(), Some(receiver));
    assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
    assert_eq!(target.checkpoint().unwrap(), image);

    target.resume();
    assert_eq!(target.drive(2, 100), Ok(SchedulerRunStop::Quiescent));
    assert_eq!(trace(&target, receiver), 1);
    assert_eq!(target.drive(1, 100), Ok(SchedulerRunStop::Complete));
    assert_eq!(trace(&target, receiver), 12);
    assert_eq!(
        target.activate_callback(0, receiver, b"suspend", None),
        Ok(3)
    );
    assert_eq!(target.run(100), SchedulerRunStop::Complete);
    assert_eq!(trace(&target, receiver), 123);

    assert_eq!(target.activate_callback(0, receiver, b"enter", None), Ok(4));
    assert_eq!(target.run(100), SchedulerRunStop::Quiescent);
    assert_eq!(trace(&target, receiver), 1231);
    assert_eq!(target.drive(3, 100), Ok(SchedulerRunStop::Complete));
    assert_eq!(trace(&target, receiver), 12312);
    assert_eq!(target.activate_callback(0, receiver, b"close", None), Ok(5));
    assert_eq!(target.run(100), SchedulerRunStop::Complete);
    assert_eq!(trace(&target, receiver), 123124);
    assert_eq!(target.scheduler().object_count(), 1);
}

#[test]
fn legacy_class_with_stack_map_is_parsed_but_not_prepared() {
    let bytes = include_bytes!("fixtures/compiled/BundleBackground45_3StackMap.class");
    let class = parse_class(bytes).unwrap();
    assert_eq!((class.major_version, class.minor_version), (45, 3));
    let method = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(b"process"))
        .unwrap();
    assert!(method
        .code
        .as_ref()
        .unwrap()
        .attributes
        .iter()
        .any(|attr| class.utf8_bytes(attr.name_index) == Some(b"StackMap")));
    assert!(matches!(
        IntProgram::prepare_class_bundle_from_bytes(
            &[bytes],
            b"BundleBackground",
            b"process",
            b"()I"
        ),
        Err(ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::UnsupportedExceptionHandler(_),
            ..
        }))
    ));
}
