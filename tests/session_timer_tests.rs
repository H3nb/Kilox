// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    execution::{
        CheckpointError, ExecutionError, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
        SchedulerThreadState,
    },
    session::{HeadlessSession, KeyInput, SessionError, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/session-timers.jar");
const CLASS: &[u8] = b"SessionTimerProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"first", b"()I"),
    (CLASS, b"early", b"()I"),
    (CLASS, b"later", b"()I"),
    (CLASS, b"peer", b"()I"),
];

fn session() -> HeadlessSession<'static> {
    HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap()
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
    let image = source.checkpoint().unwrap();
    assert_eq!(&image[64..66], &12u16.to_be_bytes());

    let mut target = session();
    target.restore_checkpoint(&image).unwrap();
    assert_eq!(target.checkpoint().unwrap(), image);
    target.timeline_mut().advance(4).unwrap();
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

    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
    assert_eq!(target.scheduler().thread_terminal_outcome(2), None);
    target.timeline_mut().advance(1).unwrap();
    assert_eq!(return_order(&mut target), [(2, 20)]);
    assert_eq!(target.scheduler().next_timer_deadline(), Some(10));
    target.timeline_mut().advance(5).unwrap();
    assert_eq!(return_order(&mut target), [(1, 10), (3, 30)]);
    assert_eq!(target.scheduler().next_timer_deadline(), None);

    // Register in reverse slot order so scanning by slot would wake them incorrectly.
    for (slot, id) in [(2, 5), (0, 6)] {
        let input = TimedInput {
            at_nanos: 10,
            key: KeyInput::Pressed(0),
        };
        target.timeline_mut().enqueue(input).unwrap();
        assert_eq!(target.dispatch_ready_input(slot), Ok(Some((input, id))));
    }
    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
    let reversed = target.checkpoint().unwrap();
    let mut restored = session();
    restored.restore_checkpoint(&reversed).unwrap();
    restored.timeline_mut().advance(10).unwrap();
    assert_eq!(return_order(&mut restored), [(5, 30), (6, 10)]);
}

#[test]
fn delay_outside_clock_horizon_does_not_register_a_timer() {
    let mut source = session();
    source.timeline_mut().advance(i64::MAX as u64).unwrap();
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

fn return_order(session: &mut HeadlessSession<'_>) -> Vec<(u64, i32)> {
    let mut results = Vec::new();
    for _ in 0..200 {
        match session.step() {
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
