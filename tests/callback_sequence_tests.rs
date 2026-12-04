// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    classfile::parse_class,
    execution::{
        HostObjectHandle, IntMachine, IntProgram, PrepareError, PrepareErrorKind,
        ReferenceProgramError, SchedulerActivationError, SchedulerRunStop,
        SchedulerTerminalOutcome, Value,
    },
    session::{CallbackEntry, HeadlessSession},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/callback-sequence.jar");
const LEGACY_JAR: &[u8] = include_bytes!("fixtures/callback-sequence-45_3.jar");
const PROTECTED_JAR: &[u8] = include_bytes!("fixtures/protected-callbacks.jar");
const CLASS: &[u8] = b"CallbackSequenceProof";

fn open(jar: &[u8], class: &[u8]) -> HeadlessSession {
    let callbacks = [b"enter".as_slice(), b"suspend", b"close"].map(|name| CallbackEntry {
        receiver_class: class,
        name,
        descriptor: b"()V",
    });
    HeadlessSession::new_for_class(jar, class, &callbacks, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn trace(session: &HeadlessSession, receiver: HostObjectHandle) -> i32 {
    let Some(Value::Int(trace)) = session.scheduler().instance_field(receiver, b"trace", b"I")
    else {
        panic!("missing callback trace");
    };
    trace
}

#[test]
fn no_argument_callbacks_keep_one_receiver_across_pause_and_restore() {
    for (jar, class) in [
        (JAR, CLASS),
        (LEGACY_JAR, CLASS),
        (PROTECTED_JAR, b"ProtectedCallbackProof"),
    ] {
        check_callback_sequence(jar, class);
    }
}

fn check_callback_sequence(jar: &[u8], class: &[u8]) {
    let paused_callback = || {
        let mut source = open(jar, class);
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
        (source, receiver)
    };
    let (_source, receiver) = paused_callback();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = _source.checkpoint().unwrap();
        let mut target = open(jar, class);
        target.pause();
        target.set_speed_percent(200).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let (mut vm, _) = paused_callback();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), _source.checkpoint().unwrap());

    target.resume();
    assert_ne!(target.scheduler().launch_receiver(), Some(receiver));
    assert_eq!(
        target.activate_callback(0, receiver, b"suspend", None),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    let receiver = target.scheduler().launch_receiver().unwrap();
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
fn legacy_stack_map_is_checked_against_the_executed_method() {
    let bytes = include_bytes!("fixtures/compiled/BundleBackground45_3StackMap.class");
    let class = parse_class(bytes).unwrap();
    assert_eq!((class.major_version, class.minor_version), (45, 3));
    let method = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(b"process"))
        .unwrap();
    let map = method
        .code
        .as_ref()
        .unwrap()
        .attributes
        .iter()
        .find(|attr| class.utf8_bytes(attr.name_index) == Some(b"StackMap"))
        .unwrap();
    let prepare = |bytes: &[u8]| {
        IntProgram::prepare_class_bundle_from_bytes(
            &[bytes],
            b"BundleBackground",
            b"process",
            b"()I",
        )
    };
    let mut machine = IntMachine::new(prepare(bytes).unwrap());
    assert_eq!(machine.run(4_000), Some(7));

    for (map_offset, value, kind) in [
        (3, 6, PrepareErrorKind::InvalidStackMap),
        (6, 0, PrepareErrorKind::StackMapTypeMismatch),
    ] {
        let mut invalid = bytes.to_vec();
        invalid[map.info_offset + map_offset] = value;
        assert!(matches!(
            prepare(&invalid),
            Err(ReferenceProgramError::Prepare(error)) if error.kind == kind
        ));
    }
}

#[test]
fn guest_protected_calls_and_host_callback_visibility() {
    for name in [
        b"callProtected".as_slice(),
        b"callProtectedStatic",
        b"callProtectedSuper",
    ] {
        let mut session = HeadlessSession::new(
            PROTECTED_JAR,
            &[
                (b"ProtectedCallbackProof", name, b"()I"),
                (b"ProtectedCallbackProof", b"peer", b"()I"),
            ],
            Surface::new(1, 1, 0).unwrap(),
        )
        .unwrap_or_else(|error| panic!("{name:?}: {error:?}"));
        if name == b"callProtected" {
            assert_eq!(session.run(100), SchedulerRunStop::Quiescent);
            session.advance_time(5).unwrap();
        }
        assert_eq!(session.run(100), SchedulerRunStop::Complete);
        let thread = session.scheduler().thread_id_at(0).unwrap();
        assert_eq!(
            session.scheduler().thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(0))
        );
    }
    for name in [b"secret".as_slice(), b"staticHook"] {
        let entry = CallbackEntry {
            receiver_class: b"ProtectedCallbackProof",
            name,
            descriptor: b"()V",
        };
        assert!(HeadlessSession::new_for_class(
            PROTECTED_JAR,
            entry.receiver_class,
            &[entry],
            Surface::new(1, 1, 0).unwrap(),
        )
        .is_err());
    }
}

#[test]
fn subclass_cannot_override_an_inherited_protected_final_callback() {
    use kilox::archive::PackageArchive;

    let jar = PackageArchive::open(PROTECTED_JAR).unwrap();
    let base = jar.read("ProtectedCallbackBase.class").unwrap().unwrap();
    let mut child = jar
        .read("ProtectedCallbackProof.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let class = parse_class(&child).unwrap();
    let name = class
        .methods
        .iter()
        .find_map(|method| {
            class
                .utf8_bytes(method.name_index)
                .filter(|name| *name == b"enter")
        })
        .unwrap();
    let offset = name.as_ptr() as usize - child.as_ptr() as usize;
    let len = name.len();
    child[offset..offset + len].copy_from_slice(b"close");
    assert!(matches!(
        IntProgram::prepare_class_bundle_from_bytes(
            &[base.as_ref(), &child],
            b"ProtectedCallbackProof",
            b"callProtected",
            b"()I"
        ),
        Err(ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::InvalidMethodAccessFlags,
            ..
        }))
    ));
}
