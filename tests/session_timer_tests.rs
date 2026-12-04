// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{
        ExecutionError, SchedulerActivationError, SchedulerRunStop, SchedulerStep,
        SchedulerTerminalOutcome, SchedulerThreadState,
    },
    session::{HeadlessSession, KeyInput, SpeedError, TimedInput, TimelineError},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, session::SessionError};

const JAR: &[u8] = include_bytes!("fixtures/session-timers.jar");
const CLASS: &[u8] = b"SessionTimerProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"first", b"()I"),
    (CLASS, b"early", b"()I"),
    (CLASS, b"later", b"()I"),
    (CLASS, b"peer", b"()I"),
];

fn session() -> HeadlessSession {
    HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn assert_same_guest_progress(left: &HeadlessSession, right: &HeadlessSession) {
    assert_eq!(left.timeline().now_nanos(), right.timeline().now_nanos());
    assert_eq!(
        left.scheduler().selected_thread_id(),
        right.scheduler().selected_thread_id()
    );
    for id in left.scheduler().thread_ids() {
        assert_eq!(
            left.scheduler().thread_frames(id),
            right.scheduler().thread_frames(id)
        );
        assert_eq!(
            left.scheduler().thread_terminal_outcome(id),
            right.scheduler().thread_terminal_outcome(id)
        );
    }
}

#[test]
fn pacing_scales_time_and_instruction_budget_with_fractional_credit() {
    let mut normal = session();
    let mut fast = session();
    fast.set_speed_percent(200).unwrap();
    assert_eq!(fast.drive(2, 2), normal.drive(4, 4));
    assert_same_guest_progress(&fast, &normal);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(fast.checkpoint().unwrap(), normal.checkpoint().unwrap());

    let mut normal = session();
    let mut slow = session();
    assert_eq!(slow.set_speed_percent(0), Err(SpeedError::OutOfRange));
    slow.set_speed_percent(50).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let before = slow.checkpoint().unwrap();
    assert_eq!(slow.drive(1, 1), Ok(SchedulerRunStop::BudgetExhausted));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(slow.checkpoint().unwrap(), before);
    assert_eq!(slow.drive(u64::MAX, 1), Err(TimelineError::TimeLimit));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(slow.checkpoint().unwrap(), before);
    assert_eq!(slow.drive(1, 1), normal.drive(1, 1));
    assert_same_guest_progress(&slow, &normal);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(slow.checkpoint().unwrap(), normal.checkpoint().unwrap());

    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = slow.checkpoint().unwrap();
        assert_eq!(slow.drive(1, 1), Ok(SchedulerRunStop::BudgetExhausted));
        slow.restore_checkpoint(&image).unwrap();
        assert_eq!(slow.drive(1, 1), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(slow.checkpoint().unwrap(), image);
    }
}

#[test]
fn changing_speed_while_paused_preserves_a_runnable_frame_and_pacing_credit() {
    let mut normal = session();
    let mut controlled = session();
    controlled.set_speed_percent(50).unwrap();
    assert_eq!(
        controlled.drive(3, 3),
        Ok(SchedulerRunStop::BudgetExhausted)
    );
    assert_eq!(normal.drive(1, 1), Ok(SchedulerRunStop::BudgetExhausted));
    #[cfg(feature = "legacy-checkpoint")]
    let suspended = controlled.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(suspended, normal.checkpoint().unwrap());

    controlled.pause();
    controlled.set_speed_percent(150).unwrap();
    assert_eq!(controlled.drive(7, 7), Ok(SchedulerRunStop::Paused));
    assert_eq!(controlled.step(), SchedulerStep::Paused);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(controlled.checkpoint().unwrap(), suspended);

    controlled.resume();
    // One elapsed unit at 150% combines with the half unit earned at 50%.
    assert_eq!(controlled.drive(1, 1), normal.drive(2, 2));
    assert_eq!(controlled.timeline().now_nanos(), 3);
    assert_same_guest_progress(&controlled, &normal);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(
        controlled.checkpoint().unwrap(),
        normal.checkpoint().unwrap()
    );
}

#[test]
fn pause_freezes_guest_time_and_delivery_and_survives_restore() {
    let pending_input = || {
        let mut source = session();
        assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
        source.set_speed_percent(200).unwrap();
        assert_eq!(source.drive(2, 100), Ok(SchedulerRunStop::Quiescent));
        assert_eq!(source.timeline().now_nanos(), 4);
        assert_eq!(source.scheduler().thread_terminal_outcome(2), None);
        assert_eq!(source.drive(1, 100), Ok(SchedulerRunStop::Quiescent));
        assert_eq!(source.timeline().now_nanos(), 6);
        assert_eq!(
            source.scheduler().thread_terminal_outcome(2),
            Some(SchedulerTerminalOutcome::Returned(20))
        );

        let input = TimedInput {
            at_nanos: 6,
            key: KeyInput::Pressed(8),
        };
        source.enqueue_input(input).unwrap();
        (source, input)
    };
    let (mut source, input) = pending_input();
    #[cfg(feature = "legacy-checkpoint")]
    let image = source.checkpoint().unwrap();
    source.pause();
    assert_eq!(source.step(), SchedulerStep::Paused);
    assert_eq!(source.run(200), SchedulerRunStop::Paused);
    assert_eq!(source.drive(100, 200), Ok(SchedulerRunStop::Paused));
    assert_eq!(source.advance_time(1), Err(TimelineError::Paused));
    assert_eq!(source.pop_ready_input(), None);
    assert_eq!(
        source.dispatch_ready_input(3),
        Err(SchedulerActivationError::Paused)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), image);

    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let mut target = session();
        target.pause();
        target.set_speed_percent(50).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let (mut vm, _) = pending_input();
        vm.pause();
        vm.set_speed_percent(50).unwrap();
        vm
    };
    assert!(target.is_paused());
    assert_eq!(target.speed_percent(), 50);
    assert_eq!(target.drive(100, 200), Ok(SchedulerRunStop::Paused));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), image);
    target.resume();
    assert_eq!(target.drive(8, 200), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.timeline().now_nanos(), 10);
    assert_eq!(target.pop_ready_input(), Some(input));

    source.resume();
    assert_eq!(source.drive(2, 200), Ok(SchedulerRunStop::Complete));
    assert_eq!(source.timeline().now_nanos(), 10);
    assert_eq!(source.pop_ready_input(), Some(input));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
}

#[test]
fn timers_preserve_peer_progress_and_wake_order_after_restore() {
    let mut source = session();
    assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
    assert_eq!(source.scheduler().next_timer_deadline(), Some(5));
    assert_eq!(
        source.scheduler().thread_state(1),
        Some(SchedulerThreadState::WaitingForTimer { deadline: 10 })
    );
    assert_eq!(
        source.scheduler().thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(40))
    );
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[64..66], &12u16.to_be_bytes());

        let mut target = session();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target.advance_time(4).unwrap();
        let before = target.checkpoint().unwrap();
        for invalid in [
            replace_early_timer(&image, 5, 1),
            replace_early_timer(&image, i32::MAX as u64 + 1, 2),
        ] {
            assert_eq!(
                target.restore_checkpoint(&invalid),
                Err(SessionError::CoreCheckpoint(
                    CheckpointError::InvalidEncoding
                ))
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        source.advance_time(4).unwrap();
        source
    };

    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
    assert_eq!(target.scheduler().thread_terminal_outcome(2), None);
    target.advance_time(1).unwrap();
    assert_eq!(return_order(&mut target), [(2, 20)]);
    assert_eq!(target.scheduler().next_timer_deadline(), Some(10));
    target.advance_time(5).unwrap();
    assert_eq!(return_order(&mut target), [(1, 10), (3, 30)]);
    assert_eq!(target.scheduler().next_timer_deadline(), None);

    // Register in reverse slot order so scanning by slot would wake them incorrectly.
    for (slot, id) in [(2, 5), (0, 6)] {
        let input = TimedInput {
            at_nanos: 10,
            key: KeyInput::Pressed(0),
        };
        target.enqueue_input(input).unwrap();
        assert_eq!(target.dispatch_ready_input(slot), Ok(Some((input, id))));
    }
    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let reversed = target.checkpoint().unwrap();
        let mut restored = session();
        restored.restore_checkpoint(&reversed).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = target;
    restored.advance_time(10).unwrap();
    assert_eq!(return_order(&mut restored), [(5, 30), (6, 10)]);
}

#[test]
fn delay_outside_clock_horizon_does_not_register_a_timer() {
    let mut source = session();
    source.advance_time(i64::MAX as u64).unwrap();
    assert!(matches!(source.step(), SchedulerStep::Advanced { .. }));
    let pc = source.scheduler().thread_frame_pc(1, 0);
    let frames = source.scheduler().thread_frames(1).unwrap().to_vec();
    let SchedulerStep::ExecutionFailed(failure) = source.step() else {
        panic!("expected failed delay");
    };
    assert_eq!(failure.reason, ExecutionError::SessionServiceRejected);
    assert_eq!(source.scheduler().thread_frame_pc(1, 0), pc);
    assert_eq!(source.scheduler().thread_frames(1), Some(frames.as_slice()));
    assert_eq!(source.scheduler().next_timer_deadline(), None);
    assert_eq!(source.timeline().now_nanos(), i64::MAX as u64);
}

fn return_order(session: &mut HeadlessSession) -> Vec<(u64, i32)> {
    let mut results = Vec::new();
    for _ in 0..200 {
        match session.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. } => {}
            SchedulerStep::Returned {
                thread_id, value, ..
            } => results.push((thread_id, value)),
            SchedulerStep::Quiescent | SchedulerStep::Complete => return results,
            step => panic!("unexpected continuation: {step:?}"),
        }
    }
    panic!("continuation exceeded its step budget");
}

#[cfg(feature = "legacy-checkpoint")]
fn replace_early_timer(image: &[u8], deadline: u64, sequence: u64) -> Vec<u8> {
    const CORE: usize = 54;
    let mut invalid = image.to_vec();
    let length = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
    let end = CORE + length;
    let [at]: [usize; 1] = image[CORE + 20..end]
        .windows(17)
        .enumerate()
        .filter_map(|(offset, bytes)| {
            (bytes[0] == 2 && bytes[1..9] == 5u64.to_be_bytes() && bytes[9..] == 2u64.to_be_bytes())
                .then_some(CORE + 20 + offset + 1)
        })
        .collect::<Vec<_>>()
        .try_into()
        .expect("one timer record for the early root");
    invalid[at..at + 8].copy_from_slice(&deadline.to_be_bytes());
    invalid[at + 8..at + 16].copy_from_slice(&sequence.to_be_bytes());
    let core_checksum =
        rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..end]].concat());
    invalid[CORE + 16..CORE + 20].copy_from_slice(&core_checksum.to_be_bytes());
    let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
    invalid
}
