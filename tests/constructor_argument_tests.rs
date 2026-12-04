// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{HostObjectHandle, IntMachine, IntProgram, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::{CheckpointError, SchedulerActivationError};

const JAR: &[u8] = include_bytes!("fixtures/constructor-arguments-45_3.jar");
const CALLBACK_JAR: &[u8] = include_bytes!("fixtures/constructor-callback-45_3.jar");
const WIDE: i64 = 0x1122334455667788;

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"ConstructorProof", entry, b"()I").unwrap(),
    )
}

#[test]
fn constructor_arguments_preserve_wide_locals_references_and_this_delegation() {
    let mut vm = machine(b"constructorArgumentsRoot");
    assert_eq!(vm.run(5_000), Some(42));
    let mut vm = machine(b"throwableConstructorRoot");
    for _ in 0..1_000 {
        if vm.frames().len() == 1 && vm.frame_pc(0) == Some(7) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    let [Value::Object(failure)] = vm.operand_stack() else {
        panic!("constructor did not return its completed exception");
    };
    let failure = *failure;
    assert_eq!(
        vm.object_class_name(failure),
        Some(b"ConstructorFailure".as_slice())
    );
    assert_eq!(
        vm.instance_field(failure, b"marker", b"I"),
        Some(Value::Int(73))
    );
    let trace = vm.throwable_trace(failure).unwrap().to_vec();
    assert_eq!(trace.len(), 1);
    assert_eq!(
        trace[0].pc(),
        4,
        "capture the outer constructor call, not this/super delegation"
    );
    assert_eq!(vm.run(1_000), Some(42));
    assert_eq!(vm.throwable_trace(failure).unwrap(), trace);
}

#[test]
fn inner_this_constructor_return_does_not_complete_the_outer_allocation() {
    let mut vm = machine(b"constructorArgumentsRoot");
    for _ in 0..5_000 {
        let depth = vm.frames().len() - 1;
        if vm.frame_owner_name(depth) == Some(b"ConstructorDerived".as_slice())
            && vm.frame_method_signature(depth) == Some((b"<init>".as_slice(), b"()V".as_slice()))
            && vm.frame_pc(depth) == Some(29)
        {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    let [Value::UninitializedObject(id)] = vm.frames()[0].operand_stack() else {
        panic!("outer allocation alias was completed before its constructor returned");
    };
    let id = *id;
    assert_eq!(vm.instance_field(id, b"value", b"I"), Some(Value::Int(7)));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(vm.checkpoint(), Err(CheckpointError::UnsupportedState));
    assert!(matches!(vm.step(), Step::Advanced { .. }));
    assert_eq!(vm.operand_stack(), [Value::Object(id)]);
    assert_eq!(vm.run(5_000), Some(42));
}

#[test]
fn completed_constructor_graph_and_outer_throwable_trace_restore() {
    for (entry, retained_class) in [
        (
            b"constructorArgumentsRoot".as_slice(),
            b"ConstructorDerived".as_slice(),
        ),
        (b"throwableConstructorRoot", b"ConstructorFailure"),
    ] {
        let mut source = machine(entry);
        let mut expected = source.fork_detached();
        assert_eq!(expected.run(5_000), Some(42));
        let mut saw_completed_instance = false;
        for _ in 0..5_000 {
            let detached = source.fork_detached();
            saw_completed_instance |= source.frames().iter().flat_map(|frame|
                frame.locals().iter().flatten().chain(frame.operand_stack()).copied())
                .any(|value| matches!(value, Value::Object(id) if source.object_class_name(id) == Some(retained_class)));
            let mut detached = detached;
            assert_eq!(detached.run(5_000), Some(42));
            assert_eq!(detached, expected);
            #[cfg(feature = "legacy-checkpoint")]
            match source.checkpoint() {
                Ok(image) => {
                    assert_eq!(&image[8..12], &[0, 8, 0, 8]);
                    let mut restored = machine(entry);
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                }
                Err(CheckpointError::UnsupportedState) => {}
                error => panic!("unexpected constructor checkpoint result: {error:?}"),
            }
            match source.step() {
                Step::GarbageCollected { .. } => continue,
                Step::Advanced { .. } => {}
                Step::Returned(42) => break,
                step => panic!("unexpected constructor stop: {step:?}"),
            }
        }
        assert!(saw_completed_instance);
        assert_eq!(source, expected);
    }
}

fn callback_session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        CALLBACK_JAR,
        b"ConstructorCallbackProof",
        &[CallbackEntry {
            receiver_class: b"ConstructorCallbackProof",
            name: b"constructAndWait",
            descriptor: b"(I)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn owned(
    session: &HeadlessSession,
    owner: HostObjectHandle,
    field: &[u8],
    descriptor: &[u8],
) -> HostObjectHandle {
    session
        .scheduler()
        .instance_object_field(owner, field, descriptor)
        .unwrap_or_else(|| panic!("missing constructor-owned object: {field:?}"))
}

#[test]
fn finished_constructor_arguments_survive_callback_timer_pause() {
    for independent in [false, true] {
        let pending = || {
            let mut source = callback_session();
            assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
            let receiver = source.scheduler().launch_receiver().unwrap();
            if independent {
                source
                    .spawn_callback(receiver, b"constructAndWait", Some(11))
                    .unwrap();
            } else {
                source
                    .activate_callback(0, receiver, b"constructAndWait", Some(11))
                    .unwrap();
            }
            assert_eq!(source.run(2_000), SchedulerRunStop::Quiescent);
            let constructed = owned(&source, receiver, b"constructed", b"LConstructorDerived;");
            let alias = owned(&source, receiver, b"savedAlias", b"Ljava/lang/Object;");
            assert_eq!(
                owned(&source, constructed, b"reference", b"Ljava/lang/Object;"),
                alias
            );
            assert_eq!(
                owned(
                    &source,
                    constructed,
                    b"baseReference",
                    b"Ljava/lang/Object;"
                ),
                alias
            );
            assert_eq!(
                source
                    .scheduler()
                    .instance_field(constructed, b"wide", b"J"),
                Some(Value::Long(WIDE))
            );
            assert_eq!(
                source
                    .scheduler()
                    .instance_field(constructed, b"baseLong", b"J"),
                Some(Value::Long(WIDE))
            );
            let samples = owned(&source, constructed, b"samples", b"[I");
            assert_eq!(
                source.scheduler().int_array(samples),
                Some([11, 29].as_slice())
            );
            source
        };
        let mut source = pending();
        #[cfg(feature = "legacy-checkpoint")]
        let mut restored = {
            let image = source.checkpoint().unwrap();
            assert_eq!(&image[62..66], &[0, 8, 0, 19]);
            let mut restored = callback_session();
            restored.pause();
            restored.set_speed_percent(200).unwrap();
            restored.restore_checkpoint(&image).unwrap();
            restored
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut restored = {
            let mut vm = pending();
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
        let restored_receiver = restored.scheduler().launch_receiver().unwrap();
        assert_eq!(
            restored
                .scheduler()
                .instance_field(restored_receiver, b"result", b"I"),
            Some(Value::Int(42))
        );
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restoring_an_earlier_timeline_rejects_discarded_future_object_handles() {
    let mut session = callback_session();
    assert_eq!(session.run(1_000), SchedulerRunStop::Complete);
    let receiver = session.scheduler().launch_receiver().unwrap();
    let earlier = session.checkpoint().unwrap();

    session
        .activate_callback(0, receiver, b"constructAndWait", Some(11))
        .unwrap();
    assert_eq!(session.run(2_000), SchedulerRunStop::Quiescent);
    let future = session
        .scheduler()
        .instance_object_field(receiver, b"constructed", b"LConstructorDerived;")
        .expect("callback allocated its derived object");
    assert!(future.logical_id() > receiver.logical_id());

    session.restore_checkpoint(&earlier).unwrap();
    assert_eq!(session.checkpoint().unwrap(), earlier);
    assert_eq!(
        session.activate_callback(0, future, b"constructAndWait", Some(11)),
        Err(SchedulerActivationError::InvalidReceiver)
    );
    let restored_receiver = session.scheduler().launch_receiver().unwrap();
    assert_ne!(restored_receiver, receiver);
    assert_eq!(
        session.activate_callback(0, restored_receiver, b"constructAndWait", Some(11)),
        Ok(2)
    );
}
