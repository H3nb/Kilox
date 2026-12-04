// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, surface::SurfaceError};
use kilox::{
    execution::{
        SchedulerActivationError, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
        SchedulerThreadState, Value,
    },
    session::{
        CallbackEntry, HeadlessSession, KeyInput, RecordError, RecordSlot, RecordSlotError,
        SessionError, SessionRecords, TimedInput, TimelineError,
    },
    surface::{Point, Rect, Surface},
};
use rawzip::ZipArchive;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

const JAR: &[u8] = include_bytes!("fixtures/session-archive.jar");
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (b"BundleRoot", b"process", b"()I"),
    (b"BundleBackground", b"process", b"()I"),
];

#[test]
fn class_launch_constructs_once_and_recovers_the_receiver_during_a_callback() {
    let callback = CallbackEntry {
        receiver_class: b"BundleLeft",
        name: b"setBaseValue",
        descriptor: b"(I)V",
    };
    let open = |class: &[u8]| {
        HeadlessSession::new_for_class(JAR, class, &[callback], Surface::new(1, 1, 0).unwrap())
    };
    assert!(matches!(open(b"BundleBase"), Err(SessionError::Program(_))));
    let active_callback = || {
        let mut source = open(b"BundleLeft").unwrap();
        assert_eq!(source.scheduler().thread_count(), 1);
        assert_eq!(source.scheduler().launch_receiver(), None);
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(
            source.checkpoint(),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::UnsupportedState
            ))
        );
        assert_eq!(source.run(20_000), SchedulerRunStop::Complete);
        assert_eq!(
            source.scheduler().thread_terminal_outcome(1),
            Some(SchedulerTerminalOutcome::ReturnedVoid)
        );
        let receiver = source.scheduler().launch_receiver().unwrap();
        assert_eq!(
            source
                .scheduler()
                .instance_field_for_class(receiver, b"BundleBase", b"item", b"I"),
            Some(Value::Int(10))
        );
        assert_eq!(
            source
                .scheduler()
                .static_field_for_class(b"BundleLeft", b"count", b"I"),
            Some(Value::Int(1))
        );
        assert_eq!(
            source.activate_callback(0, receiver, callback.name, Some(-17)),
            Ok(2)
        );
        (source, receiver)
    };
    let (_source, receiver) = active_callback();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let active = _source.checkpoint().unwrap();

        let mut target = open(b"BundleLeft").unwrap();
        assert_eq!(target.scheduler().launch_receiver(), None);
        target.restore_checkpoint(&active).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = active_callback().0;
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(target_receiver.logical_id(), receiver.logical_id());
    assert_ne!(target_receiver, receiver);
    let receiver = target_receiver;
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), _source.checkpoint().unwrap());
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(
        target
            .scheduler()
            .instance_field_for_class(receiver, b"BundleBase", b"item", b"I"),
        Some(Value::Int(-17))
    );
    assert_eq!(
        target
            .scheduler()
            .static_field_for_class(b"BundleLeft", b"count", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(target.scheduler().object_count(), 1);
}

#[test]
fn class_launch_without_callbacks_restores_its_completed_constructor() {
    let surface = || Surface::new(1, 1, 0).unwrap();
    let open = || HeadlessSession::new_for_class(JAR, b"BundleLeft", &[], surface()).unwrap();
    let mut source = open();
    assert_eq!(source.run(20_000), SchedulerRunStop::Complete);
    #[cfg(feature = "legacy-checkpoint")]
    let target = {
        let image = source.checkpoint().unwrap();

        let mut target = open();
        let static_launch = HeadlessSession::new(JAR, ROOTS, surface()).unwrap();
        assert_eq!(
            target.restore_checkpoint(&static_launch.checkpoint().unwrap()),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::ProgramMismatch
            ))
        );
        assert_eq!(target.scheduler().launch_receiver(), None);
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let target = {
        let mut vm = open();
        assert_eq!(vm.scheduler().launch_receiver(), None);
        assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
        vm
    };
    assert_eq!(
        target
            .scheduler()
            .launch_receiver()
            .map(|handle| handle.logical_id()),
        source
            .scheduler()
            .launch_receiver()
            .map(|handle| handle.logical_id())
    );
    assert_eq!(
        target.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
}

#[test]
fn explicit_callbacks_prepare_an_inherited_method_and_bind_the_checkpoint() {
    let roots: &[(&[u8], &[u8], &[u8])] = &[(b"BundleRoot", b"interfaceJoin", b"()I"), ROOTS[1]];
    let setter = CallbackEntry {
        receiver_class: b"BundleLeft",
        name: b"setBaseValue",
        descriptor: b"(I)V",
    };
    let mark = CallbackEntry {
        name: b"mark",
        ..setter
    };
    #[cfg(feature = "legacy-checkpoint")]
    let right = CallbackEntry {
        receiver_class: b"BundleRight",
        ..setter
    };
    let open = |callbacks: &[CallbackEntry<'_>]| {
        HeadlessSession::new_with_callbacks(JAR, roots, callbacks, Surface::new(1, 1, 0).unwrap())
    };
    assert!(matches!(
        open(&[setter, setter]),
        Err(SessionError::Program(_))
    ));
    let mut source = open(&[setter, mark]).unwrap();
    let mut legacy = open(&[]).unwrap();
    assert_eq!(source.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(legacy.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(source.scheduler().thread_count(), 2);
    let receiver = source
        .scheduler()
        .static_object_field_for_class(b"BundleRoot", b"saved", b"LBundleAction;")
        .expect("launch should publish a receiver");
    let base_value = |session: &HeadlessSession| {
        let receiver = session.scheduler().static_object_field_for_class(
            b"BundleRoot",
            b"saved",
            b"LBundleAction;",
        )?;
        session
            .scheduler()
            .instance_field_for_class(receiver, b"BundleBase", b"item", b"I")
    };
    assert_eq!(base_value(&source), Some(Value::Int(10)));
    let legacy_receiver = legacy
        .scheduler()
        .static_object_field_for_class(b"BundleRoot", b"saved", b"LBundleAction;")
        .unwrap();
    assert_eq!(
        legacy.activate_callback(0, legacy_receiver, setter.name, Some(-17)),
        Err(SchedulerActivationError::UnpreparedCallback)
    );
    assert_eq!(
        source.activate_callback(0, receiver, setter.name, Some(-17)),
        Ok(3)
    );
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();

        // The same inherited body can be selected from two receiver classes. The
        // exact list still binds restore, even when both lists prepare that body.
        for mut other in [open(&[right, mark]).unwrap(), legacy] {
            let before = other.checkpoint().unwrap();
            assert_eq!(
                other.restore_checkpoint(&image),
                Err(SessionError::CoreCheckpoint(
                    CheckpointError::ProgramMismatch
                ))
            );
            assert_eq!(other.checkpoint().unwrap(), before);
        }

        let mut target = open(&[mark, setter]).unwrap();
        let legacy_image = open(&[]).unwrap().checkpoint().unwrap();
        assert_eq!(
            target.restore_checkpoint(&legacy_image),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::ProgramMismatch
            ))
        );
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(base_value(&target), Some(Value::Int(-17)));

    #[cfg(feature = "legacy-checkpoint")]
    let completed = {
        let mut completed = open(&[setter, mark]).unwrap();
        completed
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        completed
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let completed = target;
    assert_eq!(
        completed.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(base_value(&completed), Some(Value::Int(-17)));
}

#[test]
fn ready_input_reactivates_guest_root_on_the_same_heap_and_survives_restore() {
    let roots = [
        (
            b"BundleRoot".as_slice(),
            b"interfaceJoin".as_slice(),
            b"()I".as_slice(),
        ),
        ROOTS[1],
    ];
    let mut source = HeadlessSession::new(JAR, &roots, Surface::new(1, 1, 0).unwrap()).unwrap();
    let event = TimedInput {
        at_nanos: 10,
        key: KeyInput::Pressed(-3),
    };
    source.enqueue_input(event).unwrap();
    assert_eq!(source.dispatch_ready_input(0), Ok(None));
    source.advance_time(10).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let before = source.checkpoint().unwrap();
    assert_eq!(
        source.dispatch_ready_input(2),
        Err(SchedulerActivationError::InvalidRoot)
    );
    assert_eq!(
        source.dispatch_ready_input(0),
        Err(SchedulerActivationError::RootStillActive)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), before);
    for _ in 0..2_000 {
        if source.scheduler().thread_terminal_outcome(1).is_some() {
            break;
        }
        assert!(matches!(
            source.step(),
            SchedulerStep::Advanced { .. } | SchedulerStep::Returned { .. }
        ));
    }
    assert_eq!(
        source.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(29))
    );
    assert_eq!(source.dispatch_ready_input(0), Ok(Some((event, 3))));
    assert_eq!(source.scheduler().selected_thread_id(), Some(2));
    assert_eq!(
        source.scheduler().thread_state(3),
        Some(SchedulerThreadState::Ready)
    );
    assert_eq!(source.scheduler().thread_state(1), None);
    assert_eq!(source.timeline().ready_input(), None);

    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        let mut target = HeadlessSession::new(JAR, &roots, Surface::new(1, 1, 0).unwrap()).unwrap();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(7))
    );
    // The second invocation takes the other branch after seeing the first one's static reference.
    assert_eq!(
        target.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(17))
    );

    target.enqueue_input(event).unwrap();
    assert_eq!(target.dispatch_ready_input(0), Ok(Some((event, 4))));
    assert_eq!(target.scheduler().selected_thread_id(), Some(4));
    assert_eq!(target.scheduler().thread_count(), 2);
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(17))
    );
}

#[test]
fn key_callback_mutates_the_restored_guest_receiver() {
    let roots = [
        (
            b"BundleRoot".as_slice(),
            b"interfaceJoin".as_slice(),
            b"()I".as_slice(),
        ),
        ROOTS[1],
    ];
    let surface = || Surface::new(1, 1, 0).unwrap();
    let input = TimedInput {
        at_nanos: 0,
        key: KeyInput::Pressed(-12),
    };
    let pending = || {
        let mut source = HeadlessSession::new(JAR, &roots, surface()).unwrap();
        assert_eq!(source.run(20_000), SchedulerRunStop::Complete);
        let receiver = source
            .scheduler()
            .static_object_field_for_class(b"BundleRoot", b"saved", b"LBundleAction;")
            .expect("launch should publish a receiver");
        source.enqueue_input(input).unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        let before = source.checkpoint().unwrap();
        assert_eq!(
            source.dispatch_ready_input_to_callback(0, receiver, b"setBaseValue", b"mark"),
            Err(SchedulerActivationError::UnpreparedCallback)
        );
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(source.checkpoint().unwrap(), before);
        assert_eq!(
            source.dispatch_ready_input_to_callback(0, receiver, b"mark", b"missing"),
            Ok(Some((input, 3)))
        );
        (source, receiver)
    };
    let (_source, receiver) = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = _source.checkpoint().unwrap();

        let mut target = HeadlessSession::new(JAR, &roots, surface()).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending().0;
    let target_receiver = target
        .scheduler()
        .static_object_field_for_class(b"BundleRoot", b"saved", b"LBundleAction;")
        .expect("restored launch should retain its receiver");
    let frames = target.scheduler().thread_frames(3).unwrap();
    assert_eq!(
        frames[0].invocation_receiver().map(|id| id.logical_id()),
        Some(receiver.logical_id())
    );
    assert_eq!(frames[0].locals()[1], Some(Value::Int(-12)));
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(
        target
            .scheduler()
            .instance_field_for_class(target_receiver, b"BundleLeft", b"item", b"I"),
        Some(Value::Int(-12))
    );

    #[cfg(feature = "legacy-checkpoint")]
    let mut completed = {
        let mut completed = HeadlessSession::new(JAR, &roots, surface()).unwrap();
        completed
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        completed
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut completed = target;
    assert_eq!(
        completed.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    completed.enqueue_input(input).unwrap();
    assert_eq!(completed.dispatch_ready_input(0), Ok(Some((input, 4))));
    assert_eq!(completed.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        completed.scheduler().thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(17))
    );
}

#[test]
fn package_scheduler_pixels_and_records_continue_from_one_image() {
    let mut original = HeadlessSession::new(JAR, ROOTS, Surface::new(3, 2, 0).unwrap()).unwrap();
    let color = u32::from_be_bytes(
        original
            .resource("color.bin")
            .unwrap()
            .unwrap()
            .as_ref()
            .try_into()
            .unwrap(),
    );
    original.surface_mut().unwrap().fill(
        Rect {
            origin: Point { x: 1, y: 0 },
            width: 2,
            height: 2,
        },
        color,
    );
    original
        .records_mut()
        .put("save", 2, &color.to_be_bytes())
        .unwrap();
    original.records_mut().put("save", 1, b"ready").unwrap();
    original.records_mut().put("other", 1, b"").unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = nested_checkpoint(&mut original);

        let mut restored =
            HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 99).unwrap()).unwrap();
        restored
            .records_mut()
            .put("target", 1, b"old timeline")
            .unwrap();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = {
        reach_nested_frames(&mut original);
        original
    };
    assert_eq!(restored.surface().dimensions(), (3, 2));
    assert_eq!(
        restored.surface().pixels(),
        &[0, color, color, 0, color, color]
    );
    assert_eq!(restored.records().get("other", 1), Some(b"".as_slice()));
    assert_eq!(restored.records().get("target", 1), None);
    assert_eq!(restored.records().get("save", 1), Some(b"ready".as_slice()));
    assert_eq!(
        restored.records_mut().remove("save", 2),
        Some(color.to_be_bytes().to_vec())
    );
    assert_eq!(restored.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(47))
    );
    assert_eq!(
        restored.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(7))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn rejected_candidates_preserve_the_active_session() {
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(3, 2, 17).unwrap()).unwrap();
    source.records_mut().put("save", 2, b"b").unwrap();
    source.records_mut().put("save", 1, b"a").unwrap();
    source
        .enqueue_input(TimedInput {
            at_nanos: 7,
            key: KeyInput::Pressed(-3),
        })
        .unwrap();
    let image = nested_checkpoint(&mut source);
    let mut target = HeadlessSession::new(JAR, ROOTS, Surface::new(2, 1, 99).unwrap()).unwrap();
    target.records_mut().put("save", 2, b"target").unwrap();
    target.advance_time(23).unwrap();
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();

    let mut invalid_dimensions = image.clone();
    invalid_dimensions[46..50].copy_from_slice(&u32::MAX.to_be_bytes());
    refresh_crc(&mut invalid_dimensions);
    assert_eq!(
        target.restore_checkpoint(&invalid_dimensions),
        Err(SessionError::Surface(SurfaceError::InvalidDimensions))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let scheduler_len = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
    let timeline = 54 + scheduler_len + 6 * 4;
    let mut invalid_input = image.clone();
    invalid_input[timeline + 10 + 8] = 0;
    refresh_crc(&mut invalid_input);
    assert_eq!(
        target.restore_checkpoint(&invalid_input),
        Err(SessionError::Timeline(TimelineError::InvalidImage))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let mut duplicate_record = image.clone();
    let records = timeline + 10 + 13;
    let first_record_len = 1 + "save".len() + 4 + 4 + b"a".len();
    let second_id = records + 2 + first_record_len + 1 + "save".len();
    duplicate_record[second_id..second_id + 4].copy_from_slice(&1u32.to_be_bytes());
    refresh_crc(&mut duplicate_record);
    assert_eq!(
        target.restore_checkpoint(&duplicate_record),
        Err(SessionError::Records(RecordError::InvalidImage))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let mut invalid_core = image.clone();
    invalid_core[54] ^= 1;
    refresh_crc(&mut invalid_core);
    assert_eq!(
        target.restore_checkpoint(&invalid_core),
        Err(SessionError::CoreCheckpoint(CheckpointError::InvalidHeader))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let jar = changed_color();
    let mut target = HeadlessSession::new(&jar, ROOTS, Surface::new(2, 1, 99).unwrap()).unwrap();
    target
        .records_mut()
        .put("save", 2, b"changed package")
        .unwrap();
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.resource("color.bin").unwrap().unwrap().as_ref(),
        &[0, 0, 0, 0]
    );
    assert_eq!(
        target.restore_checkpoint(&image),
        Err(SessionError::PackageMismatch)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn legacy_images_restore_their_records_with_an_empty_timeline() {
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 17).unwrap()).unwrap();
    source.records_mut().put("save", 1, b"earlier").unwrap();
    let current = source.checkpoint().unwrap();
    let scheduler_len = u32::from_be_bytes(current[42..46].try_into().unwrap()) as usize;
    let timeline = 54 + scheduler_len + 4;
    for (version, end, expected) in [
        (1u16, current.len() - 4, None),
        (2, timeline + 10, Some(b"earlier".as_slice())),
    ] {
        let mut legacy = current.clone();
        legacy[8..10].copy_from_slice(&version.to_be_bytes());
        legacy.drain(timeline..end);
        refresh_crc(&mut legacy);

        let mut target = HeadlessSession::new(JAR, ROOTS, Surface::new(2, 1, 99).unwrap()).unwrap();
        target.records_mut().put("save", 1, b"later").unwrap();
        target.advance_time(20).unwrap();
        target
            .enqueue_input(TimedInput {
                at_nanos: 20,
                key: KeyInput::Pressed(9),
            })
            .unwrap();
        target.restore_checkpoint(&legacy).unwrap();
        assert_eq!(
            target.scheduler().checkpoint().unwrap(),
            source.scheduler().checkpoint().unwrap()
        );
        assert_eq!(target.surface(), source.surface());
        assert_eq!(target.records().get("save", 1), expected);
        assert_eq!(target.timeline(), source.timeline());
    }
}

#[test]
fn queued_input_and_time_continue_from_a_session_checkpoint() {
    let earlier = TimedInput {
        at_nanos: 10,
        key: KeyInput::Pressed(-3),
    };
    let tied = TimedInput {
        at_nanos: 10,
        key: KeyInput::Released(-3),
    };
    let later = TimedInput {
        at_nanos: 20,
        key: KeyInput::Pressed(i32::MIN),
    };
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    for input in [later, earlier, tied] {
        source.enqueue_input(input).unwrap();
    }
    assert_eq!(source.pop_ready_input(), None);
    source.advance_time(15).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = nested_checkpoint(&mut source);

        let mut target = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
        target.advance_time(9).unwrap();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        reach_nested_frames(&mut source);
        source
    };
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(target.timeline().now_nanos(), 15);
    assert_eq!(target.enqueue_input(earlier), Err(TimelineError::InThePast));
    assert_eq!(target.pop_ready_input(), Some(earlier));
    assert_eq!(target.pop_ready_input(), Some(tied));
    assert_eq!(target.pop_ready_input(), None);
    assert_eq!(target.advance_time(u64::MAX), Err(TimelineError::TimeLimit));
    assert_eq!(target.timeline().now_nanos(), 15);
    target.advance_time(5).unwrap();
    assert_eq!(target.pop_ready_input(), Some(later));
    assert_eq!(target.pop_ready_input(), None);
}

#[test]
fn input_queue_refuses_overflow_and_reuses_consumed_capacity() {
    let mut timeline = kilox::session::SessionTimeline::default();
    for code in 0..128 {
        timeline
            .enqueue(TimedInput {
                at_nanos: 0,
                key: KeyInput::Pressed(code),
            })
            .unwrap();
    }
    let extra = TimedInput {
        at_nanos: 0,
        key: KeyInput::Released(127),
    };
    assert_eq!(timeline.enqueue(extra), Err(TimelineError::QueueFull));
    assert_eq!(timeline.pop_ready().unwrap().key, KeyInput::Pressed(0));
    timeline.enqueue(extra).unwrap();
    for code in 1..128 {
        assert_eq!(timeline.pop_ready().unwrap().key, KeyInput::Pressed(code));
    }
    assert_eq!(timeline.pop_ready(), Some(extra));
}

#[test]
fn record_quotas_preserve_values_and_allow_reusing_space() {
    let mut records = SessionRecords::default();
    assert_eq!(
        records.put("save", 0, b"zero"),
        Err(RecordError::InvalidKey)
    );
    let max_record = vec![42; 64 * 1024];
    records.put("save", 1, b"").unwrap();
    for id in 2..=5 {
        records.put("save", id, &max_record).unwrap();
    }
    assert_eq!(records.size_available(), 0);
    let mut image = Vec::new();
    records.encode_into(&mut image);
    let restored = SessionRecords::decode(&image).unwrap();
    assert_eq!(restored, records);
    let mut reencoded = Vec::new();
    restored.encode_into(&mut reencoded);
    assert_eq!(reencoded, image);
    assert_eq!(
        records.put("save", 1, b"full"),
        Err(RecordError::LimitExceeded)
    );
    assert_eq!(records.get("save", 1), Some(b"".as_slice()));
    assert_eq!(records.remove("save", 2), Some(max_record));
    records.put("save", 1, b"fits").unwrap();
    assert_eq!(records.get("save", 1), Some(b"fits".as_slice()));

    let mut records = SessionRecords::default();
    for id in 1..=256 {
        records.put("save", id, b"").unwrap();
    }
    assert_eq!(
        records.put("other", 1, b""),
        Err(RecordError::LimitExceeded)
    );
    records.put("save", 256, b"replace").unwrap();
    assert_eq!(records.get("save", 256), Some(b"replace".as_slice()));
}

#[test]
fn empty_named_stores_and_guest_names_are_bounded() {
    let mut records = SessionRecords::default();
    assert_eq!(records.create_store(""), Err(RecordError::InvalidKey));
    assert_eq!(
        records.create_store(&"x".repeat(33)),
        Err(RecordError::InvalidKey)
    );
    assert!(records.create_store(&"🟢".repeat(32)).unwrap());

    let mut records = SessionRecords::default();
    for index in 0..256 {
        records.create_store(&format!("store-{index:03}")).unwrap();
    }
    assert_eq!(records.store_names().count(), 256);
    assert_eq!(
        records.create_store("last"),
        Err(RecordError::LimitExceeded)
    );
}

#[test]
fn named_records_survive_checkpoint_with_empty_stores_and_nonreused_ids() {
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    let records = source.records_mut();
    assert!(records.create_store("empty").unwrap());
    assert!(!records.create_store("empty").unwrap());
    assert!(records.create_store("scores").unwrap());
    assert!(records.create_store("Scores").unwrap());
    assert_eq!(records.add_record("scores", b"first").unwrap(), 1);
    assert_eq!(records.add_record("scores", b"second").unwrap(), 2);
    assert_eq!(
        records.set_record("scores", 1, &vec![7; 64 * 1024 + 1]),
        Err(RecordError::LimitExceeded)
    );
    assert_eq!(records.get("scores", 1), Some(b"first".as_slice()));
    assert_eq!(records.store_version("scores"), Ok(3));
    records.set_record("scores", 1, b"updated").unwrap();
    records.delete_record("scores", 2).unwrap();
    assert!(records.delete_store("Scores").unwrap());
    assert!(records.create_store("Scores").unwrap());
    assert_eq!(records.add_record("Scores", b"fresh").unwrap(), 1);
    assert_eq!(records.next_record_id("scores"), Ok(3));
    assert_eq!(records.store_version("scores"), Ok(5));
    assert_eq!(records.record_count("scores"), Ok(1));
    assert_eq!(
        records.store_names().collect::<Vec<_>>(),
        ["Scores", "empty", "scores"]
    );
    records.put("host-probe", 1, b"temporary").unwrap();
    assert!(!records.store_names().any(|name| name == "host-probe"));
    assert_eq!(records.remove("host-probe", 1), Some(b"temporary".to_vec()));
    assert!(records.create_store("mixed").unwrap());
    records.put("mixed", 1, b"host probe write").unwrap();
    assert_eq!(
        records.remove("mixed", 1),
        Some(b"host probe write".to_vec())
    );
    assert_eq!(records.next_record_id("mixed"), Ok(2));
    assert!(records.store_names().any(|name| name == "mixed"));

    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored =
            HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 77).unwrap()).unwrap();
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source;
    let records = restored.records();
    assert_eq!(records.get("scores", 1), Some(b"updated".as_slice()));
    assert_eq!(records.get("scores", 2), None);
    assert_eq!(records.next_record_id("scores"), Ok(3));
    assert_eq!(records.record_count("empty"), Ok(0));
    assert_eq!(records.store_version("scores"), Ok(5));
    assert_eq!(records.get("Scores", 1), Some(b"fresh".as_slice()));
    assert_eq!(restored.records_mut().add_record("scores", b"third"), Ok(3));
    assert_eq!(restored.records_mut().add_record("mixed", b"second"), Ok(2));
    assert_eq!(
        restored.records().get("scores", 3),
        Some(b"third".as_slice())
    );

    #[cfg(feature = "legacy-checkpoint")]
    {
        let before = restored.checkpoint().unwrap();
        let mut corrupt = before.clone();
        let name_start = corrupt
            .windows(8)
            .rposition(|window| window == b"\0\x06scores")
            .unwrap();
        let next_id_offset = name_start + 2 + "scores".len();
        corrupt[next_id_offset..next_id_offset + 4].copy_from_slice(&1u32.to_be_bytes());
        let checksum_offset = corrupt.len() - 4;
        let checksum = rawzip::crc32(&corrupt[..checksum_offset]);
        corrupt[checksum_offset..].copy_from_slice(&checksum.to_be_bytes());
        assert!(matches!(
            restored.restore_checkpoint(&corrupt),
            Err(SessionError::Records(RecordError::InvalidImage))
        ));
        assert_eq!(restored.checkpoint().unwrap(), before);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn old_flat_record_state_migrates_deterministically_and_keeps_its_wire_image() {
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    source.records_mut().put("save", 1, b"one").unwrap();
    source.records_mut().put("save", 3, b"three").unwrap();
    let old_image = source.checkpoint().unwrap();
    assert!(!old_image.windows(4).any(|window| window == b"RMS\x02"));

    let mut restored = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    restored.restore_checkpoint(&old_image).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), old_image);
    assert_eq!(restored.records_mut().add_record("save", b"four"), Ok(4));
    assert_eq!(restored.records().get("save", 4), Some(b"four".as_slice()));
}

#[test]
fn committed_records_survive_reopen_without_restoring_other_state() {
    let directory = RecordTestDirectory::new();
    let mut slot = RecordSlot::open(&directory.0).unwrap();
    assert!(matches!(
        RecordSlot::open(&directory.0),
        Err(RecordSlotError::Busy)
    ));
    let mut original = HeadlessSession::new(JAR, ROOTS, Surface::new(3, 2, 17).unwrap()).unwrap();
    assert!(!original.load_records_from(&slot).unwrap());
    original.records_mut().put("save", 1, b"old").unwrap();
    original.save_records_to(&mut slot).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let old_image = nested_checkpoint(&mut original);
    original.records_mut().put("save", 1, b"committed").unwrap();
    original.save_records_to(&mut slot).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let committed_path = directory.0.join("records.bin");
    #[cfg(feature = "legacy-checkpoint")]
    {
        let committed = fs::read(&committed_path).unwrap();
        original.restore_checkpoint(&old_image).unwrap();
        assert_eq!(original.records().get("save", 1), Some(b"old".as_slice()));
        assert_eq!(fs::read(&committed_path).unwrap(), committed);
    }
    drop(slot);

    let mut slot = RecordSlot::open(&directory.0).unwrap();
    let mut fresh = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 99).unwrap()).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let core = fresh.scheduler().checkpoint().unwrap();
    let staged_path = directory.0.join(".records.pending");
    fs::write(&staged_path, b"incomplete preparation").unwrap();
    assert!(fresh.load_records_from(&slot).unwrap());
    assert_eq!(
        fresh.records().get("save", 1),
        Some(b"committed".as_slice())
    );
    assert_eq!(fresh.surface().pixels(), &[99]);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(fresh.scheduler().checkpoint().unwrap(), core);
    fresh.records_mut().put("save", 1, b"retried").unwrap();
    fresh.save_records_to(&mut slot).unwrap();
    assert!(!staged_path.exists());
    assert!(fresh.load_records_from(&slot).unwrap());
    assert_eq!(fresh.records().get("save", 1), Some(b"retried".as_slice()));
}

#[test]
fn invalid_record_slot_operations_preserve_committed_and_live_data() {
    let directory = RecordTestDirectory::new();
    let mut slot = RecordSlot::open(&directory.0).unwrap();
    let mut original = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    original.records_mut().put("save", 1, b"stored").unwrap();
    original.save_records_to(&mut slot).unwrap();
    let committed_path = directory.0.join("records.bin");
    let committed = fs::read(&committed_path).unwrap();

    let blocked_stage = directory.0.join(".records.pending");
    fs::create_dir(&blocked_stage).unwrap();
    original.records_mut().put("save", 1, b"changed").unwrap();
    assert!(matches!(
        original.save_records_to(&mut slot),
        Err(RecordSlotError::Io(_))
    ));
    assert_eq!(fs::read(&committed_path).unwrap(), committed);

    let changed_jar = changed_color();
    let mut foreign =
        HeadlessSession::new(&changed_jar, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert!(matches!(
        foreign.load_records_from(&slot),
        Err(RecordSlotError::PackageMismatch)
    ));
    assert!(matches!(
        foreign.save_records_to(&mut slot),
        Err(RecordSlotError::PackageMismatch)
    ));
    assert_eq!(fs::read(&committed_path).unwrap(), committed);

    let mut corrupt = committed;
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&committed_path, &corrupt).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let before = original.checkpoint().unwrap();
    assert!(matches!(
        original.load_records_from(&slot),
        Err(RecordSlotError::ChecksumMismatch)
    ));
    assert!(matches!(
        original.save_records_to(&mut slot),
        Err(RecordSlotError::ChecksumMismatch)
    ));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(original.checkpoint().unwrap(), before);
    assert_eq!(fs::read(committed_path).unwrap(), corrupt);
}

#[test]
fn named_store_metadata_survives_record_slot_reopen_and_explicit_commit() {
    let directory = RecordTestDirectory::new();
    let mut slot = RecordSlot::open(&directory.0).unwrap();
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    source.records_mut().create_store("empty").unwrap();
    source.records_mut().create_store("scores").unwrap();
    source.records_mut().add_record("scores", b"one").unwrap();
    source
        .records_mut()
        .add_record("scores", b"deleted")
        .unwrap();
    source.records_mut().delete_record("scores", 2).unwrap();
    source.save_records_to(&mut slot).unwrap();
    drop(slot);

    let mut slot = RecordSlot::open(&directory.0).unwrap();
    let mut fresh = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 99).unwrap()).unwrap();
    assert!(fresh.load_records_from(&slot).unwrap());
    assert_eq!(fresh.records().record_count("empty"), Ok(0));
    assert_eq!(fresh.records().next_record_id("scores"), Ok(3));
    assert_eq!(fresh.records_mut().add_record("scores", b"three"), Ok(3));
    fresh.save_records_to(&mut slot).unwrap();
    drop(slot);

    let slot = RecordSlot::open(&directory.0).unwrap();
    let mut reopened = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 12).unwrap()).unwrap();
    assert!(reopened.load_records_from(&slot).unwrap());
    assert_eq!(
        reopened.records().get("scores", 3),
        Some(b"three".as_slice())
    );
    assert_eq!(reopened.records().next_record_id("scores"), Ok(4));
}

struct RecordTestDirectory(PathBuf);

impl RecordTestDirectory {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "j2me-record-slot-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for RecordTestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(feature = "legacy-checkpoint"))]
fn reach_nested_frames(session: &mut HeadlessSession) {
    for _ in 0..2_000 {
        if session
            .scheduler()
            .thread_frames(1)
            .is_some_and(|frames| frames.len() == 3)
        {
            return;
        }
        assert!(matches!(session.step(), SchedulerStep::Advanced { .. }));
    }
    panic!("fixture did not reach nested frames");
}

#[cfg(feature = "legacy-checkpoint")]
fn nested_checkpoint(session: &mut HeadlessSession) -> Vec<u8> {
    for _ in 0..2_000 {
        if session
            .scheduler()
            .thread_frames(1)
            .is_some_and(|frames| frames.len() == 3)
        {
            if let Ok(image) = session.checkpoint() {
                return image;
            }
        }
        session.step();
    }
    panic!("expected a checkpointable nested call");
}

#[cfg(feature = "legacy-checkpoint")]
fn refresh_crc(image: &mut [u8]) {
    let (body, crc) = image.split_last_chunk_mut::<4>().unwrap();
    *crc = rawzip::crc32(body).to_be_bytes();
}

fn changed_color() -> Vec<u8> {
    let archive = ZipArchive::from_slice(JAR).unwrap();
    let header = archive
        .entries()
        .map(Result::unwrap)
        .find(|header| header.file_path().as_bytes() == b"color.bin")
        .unwrap();
    let entry = archive.get_entry(header.wayfinder()).unwrap();
    let (start, end) = entry.compressed_data_range();
    let local_crc = header.local_header_offset() as usize + 14;
    let central_crc = header.central_directory_offset() as usize + 16;
    let mut changed = JAR.to_vec();
    changed[start as usize..end as usize].fill(0);
    let crc = rawzip::crc32(&[0; 4]).to_le_bytes();
    for offset in [local_crc, central_crc] {
        changed[offset..offset + 4].copy_from_slice(&crc);
    }
    changed
}

#[test]
fn runtime_and_session_are_send_and_static() {
    fn assert_send_static<T: Send + 'static>() {}

    assert_send_static::<HeadlessSession>();
    assert_send_static::<kilox::session::MidletRuntime>();

    // Also verify a runtime constructed from a temporary buffer outlives the buffer
    // and can be moved across a thread boundary.
    let jar = JAR.to_vec();
    let session = HeadlessSession::new(&jar, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    drop(jar);
    let handle = std::thread::spawn(move || {
        let mut moved = session;
        moved.step();
        moved.resource("color.bin").unwrap().is_some()
    });
    assert!(handle.join().unwrap());
}

#[test]
fn custom_in_memory_record_storage_persists_without_filesystem() {
    use kilox::session::{RecordStorage, RecordStorageError};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MemoryStorage {
        blob: Arc<Mutex<Option<Vec<u8>>>>,
    }

    impl RecordStorage for MemoryStorage {
        fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
            Ok(self.blob.lock().unwrap().clone())
        }

        fn save(&mut self, data: &[u8]) -> Result<(), RecordStorageError> {
            *self.blob.lock().unwrap() = Some(data.to_vec());
            Ok(())
        }
    }

    let backing = MemoryStorage::default();
    let mut producer = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert!(!producer
        .attach_record_storage(Box::new(backing.clone()))
        .unwrap());
    producer.records_mut().create_store("scores").unwrap();
    let id = producer.records_mut().add_record("scores", b"42").unwrap();
    assert_eq!(id, 1);
    let mut writer = backing.clone();
    producer.save_records_to_storage(&mut writer).unwrap();

    let mut consumer = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert!(consumer.attach_record_storage(Box::new(backing)).unwrap());
    assert_eq!(consumer.records().get("scores", 1).unwrap(), b"42");
}
