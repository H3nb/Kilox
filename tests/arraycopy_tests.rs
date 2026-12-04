// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession, MidletRuntime, MidletState};
use kilox::surface::Surface;

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;

const JAR: &[u8] = include_bytes!("fixtures/arraycopy-45_3.jar");
const MIDLET_JAR: &[u8] = include_bytes!("fixtures/arraycopy-midlet-45_3.jar");

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"ArrayCopyProof", entry, b"()I").unwrap(),
    )
}

fn saved(vm: &IntMachine, name: &[u8], descriptor: &[u8]) -> ObjectId {
    let Some(Value::Object(id)) = vm.static_field(name, descriptor) else {
        panic!("missing saved object")
    };
    id
}

fn at_copy(vm: &IntMachine) -> bool {
    let depth = vm.frames().len() - 1;
    vm.frame_method_signature(depth)
        .is_some_and(|(name, _)| name == b"copy")
        && vm.operand_stack().len() == 5
}

fn advance_until(vm: &mut IntMachine, predicate: impl Fn(&IntMachine) -> bool) {
    for _ in 0..1_000 {
        if predicate(vm) {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("fixture did not reach the requested instruction boundary");
}

#[test]
fn primitive_copy_handles_overlap_both_directions_and_distinct_storage() {
    for (entry, result, expected) in [
        (b"shiftRight".as_slice(), 3, [1, 1, 2, 3]),
        (b"shiftLeft", 2, [2, 3, 4, 4]),
        (b"distinctInts", 33, [1, 22, 33, 4]),
    ] {
        let mut vm = prepare(entry);
        assert_eq!(vm.run(1_000), Some(result));
        let array = saved(&vm, b"ints", b"[I");
        assert_eq!(vm.int_array(array), Some(expected.as_slice()));
        if entry == b"shiftRight" {
            assert_eq!(saved(&vm, b"alias", b"Ljava/lang/Object;"), array);
        }
    }
    for (entry, result, expected) in [
        (b"distinctBytes".as_slice(), -128, [-128, -1, 127, 0]),
        (b"overlapBytes", -1, [-128, -1, 127, 127]),
    ] {
        let mut vm = prepare(entry);
        assert_eq!(vm.run(1_000), Some(result));
        let count = if entry == b"distinctBytes" { 3 } else { 4 };
        assert_eq!(
            vm.byte_array(saved(&vm, b"bytes", b"[B")),
            Some(&expected[..count])
        );
    }
}

#[test]
fn standard_failure_order_zero_lengths_and_overflow_preserve_destinations() {
    let mut vm = prepare(b"failures");
    assert_eq!(vm.run(1_000), Some(12));
    assert_eq!(
        vm.int_array(saved(&vm, b"errors", b"[I")),
        Some([1, 1, 2, 2, 2, 3, 3, 3, 3, 3, 0, 0].as_slice())
    );
    assert_eq!(
        vm.int_array(saved(&vm, b"ints", b"[I")),
        Some([9, 8].as_slice())
    );
    assert_eq!(
        vm.int_array(saved(&vm, b"sourceInts", b"[I")),
        Some([1, 2].as_slice())
    );
}

#[test]
fn wide_virtual_and_interface_calls_preserve_argument_order_and_long_slots() {
    let mut vm = prepare(b"wideDispatch");
    assert_eq!(vm.run(1_000), Some(56));
    assert_eq!(
        vm.int_array(saved(&vm, b"ints", b"[I")),
        Some([28].as_slice())
    );
    let mut source = prepare(b"wideDispatch");
    advance_until(&mut source, |vm| {
        vm.frame_method_signature(vm.frames().len() - 1)
            .is_some_and(|(name, _)| name == b"mix")
            && vm.frames()[0].operand_stack() == [Value::Int(28)]
    });
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[8..12], &[0, 8, 0, 8]);
        let mut target = prepare(b"wideDispatch");
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
    }
    let mut target = source.fork_detached();
    assert_eq!(target.run(1_000), Some(56));
}

#[test]
fn checkpoint_preserves_five_argument_native_boundary_and_copy_effect_once() {
    let mut source = prepare(b"shiftRight");
    advance_until(&mut source, at_copy);
    let array = saved(&source, b"ints", b"[I");
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let before = source.checkpoint().unwrap();
        assert_eq!(&before[8..12], &[0, 8, 0, 9]);
        let mut target = prepare(b"shiftRight");
        let original = target.checkpoint().unwrap();
        let mut bad = before.clone();
        bad[10..12].copy_from_slice(&8u16.to_be_bytes());
        assert_eq!(
            target.restore_checkpoint(&bad),
            Err(CheckpointError::UnsupportedRuntimeVersion)
        );
        assert_eq!(target.checkpoint().unwrap(), original);
        target.restore_checkpoint(&before).unwrap();
        assert_eq!(target.checkpoint().unwrap(), before);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source.fork_detached();
    assert!(matches!(target.step(), Step::Advanced { .. }));
    assert_eq!(target.int_array(array), Some([1, 1, 2, 3].as_slice()));
    #[cfg(feature = "legacy-checkpoint")]
    {
        let after = target.checkpoint().unwrap();
        source.restore_checkpoint(&after).unwrap();
    }
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut source = target;
    assert_eq!(source.run(1_000), Some(3));
    assert_eq!(source.int_array(array), Some([1, 1, 2, 3].as_slice()));
}

#[test]
fn caught_array_store_exception_creation_trace_survives_restore() {
    let mut source = prepare(b"caughtCopy");
    advance_until(&mut source, |vm| {
        vm.frame_method_signature(vm.frames().len() - 1)
            .is_some_and(|(name, _)| name == b"afterFault")
    });
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[10..12], &9u16.to_be_bytes());
        let mut target = prepare(b"caughtCopy");
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
    }
    let mut target = source.fork_detached();
    assert_eq!(target.run(1_000), Some(2));
    assert_eq!(
        target.int_array(saved(&target, b"ints", b"[I")),
        Some([9, 8].as_slice())
    );
}

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        JAR,
        b"ArrayCopyCallbackProof",
        &[CallbackEntry {
            receiver_class: b"ArrayCopyCallbackProof",
            name: b"shift",
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn independent_callback_keeps_runtime_twenty_after_spawn_and_restore() {
    let with_callback = || {
        let mut source = session();
        assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
        let receiver = source.scheduler().launch_receiver().unwrap();
        let array = source
            .scheduler()
            .instance_object_field(receiver, b"state", b"[I")
            .expect("missing array");
        let context = source.spawn_callback(receiver, b"shift", None).unwrap();
        (source, array, context)
    };
    let (_source, array, context) = with_callback();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = _source.checkpoint().unwrap();
        assert_eq!(&image[62..66], &[0, 8, 0, 20]);
        let mut target = session();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = with_callback().0;
    assert_eq!(target.scheduler().thread_count(), 2);
    assert!(target
        .scheduler()
        .thread_frames(context)
        .is_some_and(|frames| !frames.is_empty()));
    assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    let target_array = target
        .scheduler()
        .instance_object_field(target_receiver, b"state", b"[I")
        .expect("restored array");
    assert_eq!(target.scheduler().int_array(array), None);
    assert_eq!(
        target.scheduler().int_array(target_array),
        Some([1, 1, 2, 3].as_slice())
    );
    #[cfg(feature = "legacy-checkpoint")]
    {
        let mut source = _source;
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        assert_eq!(source.scheduler().thread_count(), 2);
    }
    assert_eq!(target.scheduler().thread_count(), 2);
}

fn midlet() -> MidletRuntime {
    MidletRuntime::new(
        MIDLET_JAR,
        b"ArrayCopyMidletProof",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn midlet_notifications_and_arraycopy_share_mode_three_runtime_twenty() {
    let mut source = midlet();
    assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
    source.request_start().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[8..10], &3u16.to_be_bytes());
        assert_eq!(
            &source.session().checkpoint().unwrap()[62..66],
            &[0, 8, 0, 20]
        );
        let mut target = midlet();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;
    assert_eq!(target.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.state(), Some(MidletState::Paused));
    let scheduler = target.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let array = scheduler
        .instance_object_field(receiver, b"state", b"[I")
        .expect("missing array");
    assert_eq!(scheduler.int_array(array), Some([1, 1, 2, 3].as_slice()));
    #[cfg(feature = "legacy-checkpoint")]
    {
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        assert_eq!(source.state(), Some(MidletState::Paused));
    }
}
