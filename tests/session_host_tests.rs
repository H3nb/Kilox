// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, session::SessionError};
use kilox::{
    execution::{
        HostEventError, HostIdentity, HostIdentityError, HostIdentityProvider,
        HostPreconditionFailure, HostTerminalOutcome, SchedulerActivationError, SchedulerRunStop,
        SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Value,
    },
    session::{CallbackEntry, HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/session-host.jar");
const GUARDS: &[u8] = include_bytes!("fixtures/session-host-guards.jar");
const INDEPENDENT: &[u8] = include_bytes!("fixtures/independent-callbacks.jar");
const CALLBACK_CLASS: &[u8] = b"IndependentCallbackProof";
const CLASS: &[u8] = b"SessionHostProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"first", b"()I"),
    (CLASS, b"second", b"()I"),
    (CLASS, b"peer", b"()I"),
];

struct Ids {
    owner: u8,
    activation: u8,
    reservations: usize,
}

impl HostIdentityProvider for Ids {
    fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError> {
        Ok(HostIdentity::new([self.owner; 16]))
    }

    fn reserve_activation(&mut self, _: HostIdentity) -> Result<HostIdentity, HostIdentityError> {
        self.reservations += 1;
        Ok(HostIdentity::new([self.activation; 16]))
    }
}

fn open() -> HeadlessSession {
    HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn open_independent() -> HeadlessSession {
    let delayed = CallbackEntry {
        receiver_class: CALLBACK_CLASS,
        name: b"delayed",
        descriptor: b"(I)V",
    };
    let echo = CallbackEntry {
        name: b"echo",
        ..delayed
    };
    HeadlessSession::new_for_class(
        INDEPENDENT,
        CALLBACK_CLASS,
        &[delayed, echo],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn independent_callbacks_restore_a_timer_and_a_host_wait_on_the_same_receiver() {
    let pending = |owner, activation| {
        let mut source = open_independent();
        assert_eq!(source.run(200), SchedulerRunStop::Complete);
        let receiver = source.scheduler().launch_receiver().unwrap();
        source
            .bind_host(&mut Ids {
                owner,
                activation,
                reservations: 0,
            })
            .unwrap();
        assert_eq!(source.spawn_callback(receiver, b"delayed", Some(10)), Ok(2));
        assert_eq!(source.spawn_callback(receiver, b"echo", Some(23)), Ok(3));
        assert_eq!(source.scheduler().thread_id_at(0), Some(1));
        assert_eq!(source.scheduler().thread_id_at(1), None);
        assert_eq!(
            source.activate_callback(1, receiver, b"echo", Some(23)),
            Err(SchedulerActivationError::InvalidRoot)
        );
        assert_eq!(
            source.retire_callback(2),
            Err(SchedulerActivationError::ContextStillActive)
        );
        assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
        assert_eq!(
            source.scheduler().thread_state(2),
            Some(SchedulerThreadState::WaitingForTimer { deadline: 10 })
        );
        assert_eq!(
            source.scheduler().thread_state(3),
            Some(SchedulerThreadState::WaitingForHost)
        );
        (source, receiver)
    };
    let (_source, receiver) = pending(1, 2);
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = _source.checkpoint().unwrap();
        assert_eq!(&image[64..66], &15u16.to_be_bytes());

        let mut target = open_independent();
        let mut ids = Ids {
            owner: 3,
            activation: 4,
            reservations: 0,
        };
        target
            .restore_checkpoint_with_provider(&image, &mut ids)
            .unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), image);
        let swapped = swap_independent_context_ids(&image);
        assert_eq!(
            target.restore_checkpoint_with_provider(&swapped, &mut ids),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::InvalidEncoding
            ))
        );
        assert_eq!(ids.reservations, 1);
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending(3, 4).0;
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(target_receiver.logical_id(), receiver.logical_id());
    assert_ne!(target_receiver, receiver);
    let receiver = target_receiver;
    let (thread, request) = target.scheduler().pending_host_requests().next().unwrap();
    assert_eq!(thread, 3);
    target.complete_host_request(request.token, 23).unwrap();
    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
    let field = |session: &HeadlessSession, name: &[u8]| {
        session
            .scheduler()
            .instance_field_for_class(receiver, CALLBACK_CLASS, name, b"I")
    };
    assert_eq!(field(&target, b"hostValue"), Some(Value::Int(23)));
    assert_eq!(field(&target, b"timerValue"), Some(Value::Int(0)));
    target.advance_time(10).unwrap();
    assert_eq!(target.run(200), SchedulerRunStop::Complete);
    assert_eq!(field(&target, b"timerValue"), Some(Value::Int(10)));
    assert_eq!(
        target.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(
        target.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(
        target.retire_callback(1),
        Err(SchedulerActivationError::InvalidContext)
    );
    target.retire_callback(2).unwrap();
    target.retire_callback(3).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restarted = {
        let retired = target.checkpoint().unwrap();
        assert_eq!(&retired[64..66], &14u16.to_be_bytes());
        let mut restarted = open_independent();
        restarted.restore_checkpoint(&retired).unwrap();
        restarted
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restarted = target;
    let receiver = restarted.scheduler().launch_receiver().unwrap();
    assert_eq!(restarted.scheduler().thread_count(), 1);
    assert_eq!(
        restarted.spawn_callback(receiver, b"delayed", Some(0)),
        Ok(4)
    );
}

#[test]
fn finished_independent_callbacks_hold_capacity_until_retired() {
    let mut session = open_independent();
    assert_eq!(session.run(200), SchedulerRunStop::Complete);
    let receiver = session.scheduler().launch_receiver().unwrap();
    for id in 2..=64 {
        assert_eq!(
            session.spawn_callback(receiver, b"delayed", Some(0)),
            Ok(id)
        );
    }
    assert_eq!(session.scheduler().thread_count(), 64);
    #[cfg(feature = "legacy-checkpoint")]
    let image = session.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let mut target = open_independent();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = session;
    let receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(
        target.spawn_callback(receiver, b"delayed", Some(0)),
        Err(SchedulerActivationError::ContextLimit)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), image);
    assert_eq!(target.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        target.spawn_callback(receiver, b"delayed", Some(0)),
        Err(SchedulerActivationError::ContextLimit)
    );
    target.retire_callback(2).unwrap();
    assert_eq!(target.scheduler().thread_state(2), None);
    assert_eq!(target.spawn_callback(receiver, b"delayed", Some(0)), Ok(65));
    assert_eq!(
        target.activate_callback(0, receiver, b"delayed", Some(0)),
        Ok(66)
    );
    #[cfg(feature = "legacy-checkpoint")]
    let mixed = target.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let restored = {
        let mut restored = open_independent();
        restored.restore_checkpoint(&mixed).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let restored = target;
    assert_eq!(restored.scheduler().thread_id_at(0), Some(66));
    assert_eq!(restored.scheduler().selected_thread_id(), Some(65));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), mixed);
}

#[test]
fn two_pending_host_calls_restore_under_fresh_authority_and_resume_independently() {
    let mut session = open();
    for _ in 0..20 {
        #[cfg(feature = "legacy-checkpoint")]
        let before = session.checkpoint().unwrap();
        match session.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. } => {}
            SchedulerStep::HostPrecondition(stopped) => {
                assert_eq!(stopped.thread_id, 1);
                assert_eq!(stopped.reason, HostPreconditionFailure::ActivationRequired);
                #[cfg(feature = "legacy-checkpoint")]
                assert_eq!(session.checkpoint().unwrap(), before);
                break;
            }
            step => panic!("unexpected unbound step: {step:?}"),
        }
    }
    let SchedulerRunStop::HostPrecondition(stopped) = session.run(200) else {
        panic!("expected host precondition");
    };
    assert_eq!(stopped.reason, HostPreconditionFailure::ActivationRequired);

    let mut ids = Ids {
        owner: 1,
        activation: 2,
        reservations: 0,
    };
    session.bind_host(&mut ids).unwrap();
    assert_eq!(session.run(200), SchedulerRunStop::Quiescent);
    assert_eq!(
        session.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(40))
    );
    assert_eq!(
        session.scheduler().thread_frames(1).unwrap()[0].operand_stack(),
        &[Value::Long(0x100000010)]
    );
    let old: Vec<_> = session.scheduler().pending_host_requests().collect();
    assert_eq!(
        old.iter()
            .map(|(thread, req)| (*thread, req.token.sequence(), req.argument))
            .collect::<Vec<_>>(),
        [(1, 1, 7), (2, 2, -3)]
    );
    #[cfg(feature = "legacy-checkpoint")]
    let image = session.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert_eq!(&image[64..66], &14u16.to_be_bytes());

        let mut fresh = open();
        let before = fresh.checkpoint().unwrap();
        assert_eq!(
            fresh.restore_checkpoint(&image),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::IdentityReservationRequired
            ))
        );
        assert_eq!(fresh.checkpoint().unwrap(), before);

        let mut fresh_ids = Ids {
            owner: 9,
            activation: 2,
            reservations: 0,
        };
        let mut legacy = image.clone();
        legacy[64..66].copy_from_slice(&13u16.to_be_bytes());
        refresh_checksums(&mut legacy);
        fresh
            .restore_checkpoint_with_provider(&legacy, &mut fresh_ids)
            .unwrap();
        assert_eq!(fresh.checkpoint().unwrap(), image);
        let (_, request) = fresh.scheduler().pending_host_requests().next().unwrap();
        assert_eq!(
            fresh.complete_host_request(old[0].1.token, 7),
            Err(HostEventError::StaleToken)
        );
        fresh.retire_host().unwrap();
        assert!(fresh.scheduler().pending_host_requests().next().is_none());
        assert_eq!(
            fresh.complete_host_request(request.token, 7),
            Err(HostEventError::NoCallbackAuthority)
        );
        assert_eq!(fresh.checkpoint().unwrap(), image);

        ids.activation = 3;
        let invalid = duplicate_second_request_sequence(&image);
        assert_eq!(
            session.restore_checkpoint_with_provider(&invalid, &mut ids),
            Err(SessionError::CoreCheckpoint(
                CheckpointError::InvalidEncoding
            ))
        );
        assert_eq!(ids.reservations, 1);
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(session.checkpoint().unwrap(), image);
        assert_eq!(
            session
                .scheduler()
                .pending_host_requests()
                .collect::<Vec<_>>(),
            old
        );

        session
            .restore_checkpoint_with_provider(&image, &mut ids)
            .unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(session.checkpoint().unwrap(), image);
    }
    let requests: Vec<_> = session.scheduler().pending_host_requests().collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .iter()
            .map(|(id, req)| (*id, req.argument))
            .collect::<Vec<_>>(),
        [(1, 7), (2, -3)]
    );
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert_eq!(requests[0].1.token.owner(), old[0].1.token.owner());
        assert_ne!(
            requests[0].1.token.activation(),
            old[0].1.token.activation()
        );
        assert_eq!(
            session.complete_host_request(old[1].1.token, -3),
            Err(HostEventError::StaleToken)
        );
    }
    assert_eq!(
        session.complete_host_request(requests[0].1.token, 8),
        Err(HostEventError::MismatchedEchoResult)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(session.checkpoint().unwrap(), image);

    let second = requests[1].1;
    session.pause();
    assert_eq!(
        session.complete_host_request(second.token, second.argument),
        Err(HostEventError::Paused)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(session.checkpoint().unwrap(), image);
    session.resume();
    session
        .complete_host_request(second.token, second.argument)
        .unwrap();
    assert_eq!(
        session.complete_host_request(second.token, second.argument),
        Err(HostEventError::NoPendingRequest)
    );
    assert_eq!(session.run(200), SchedulerRunStop::Quiescent);
    assert_eq!(
        session.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(17))
    );
    assert_eq!(
        session.scheduler().thread_state(1),
        Some(SchedulerThreadState::WaitingForHost)
    );
    let first = requests[0].1;
    session
        .complete_host_request(first.token, first.argument)
        .unwrap();
    assert_eq!(session.run(200), SchedulerRunStop::Complete);
    assert_eq!(
        session.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(23))
    );
}

#[test]
fn cancelling_an_initializer_releases_its_waiter_and_retains_the_failure() {
    use std::io::Write;

    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: &[(&str, &[u8])] = &[
        (
            "ClassInitHostProof.class",
            include_bytes!("fixtures/compiled/ClassInitHostProof.class"),
        ),
        (
            "InitHostGate.class",
            include_bytes!("fixtures/compiled/InitHostGate.class"),
        ),
        (
            "org/j2mevm/probe/SessionHost.class",
            include_bytes!("fixtures/compiled/SessionHost.class"),
        ),
    ];
    for &(name, bytes) in entries {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = archive.finish().unwrap();
    let class = b"ClassInitHostProof".as_slice();
    let roots = [
        (class, b"owner".as_slice(), b"()I".as_slice()),
        (class, b"waiter", b"()I"),
    ];
    let open = || HeadlessSession::new(&jar, &roots, Surface::new(1, 1, 0).unwrap()).unwrap();
    let pending = || {
        let mut source = open();
        source
            .bind_host(&mut Ids {
                owner: 1,
                activation: 2,
                reservations: 0,
            })
            .unwrap();
        assert_eq!(source.run(128), SchedulerRunStop::Quiescent);
        let (owner, request) = source.scheduler().pending_host_requests().next().unwrap();
        assert_eq!(owner, 1);
        assert!(matches!(
            source.scheduler().thread_state(2),
            Some(SchedulerThreadState::WaitingForClassInitialization(_))
        ));

        source.cancel_host_request(request.token).unwrap();
        source
    };
    let mut source = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        #[cfg(feature = "legacy-checkpoint")]
        let image = source.checkpoint().unwrap();
        let mut restored = open();
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = pending();
    for session in [&mut source, &mut restored] {
        assert_eq!(session.run(128), SchedulerRunStop::Complete);
        assert_eq!(
            session.scheduler().thread_terminal_outcome(2),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

#[test]
fn host_termination_consumes_only_its_request_and_round_trips() {
    let cancelled_first = |owner, activation| {
        let mut source = open();
        let mut ids = Ids {
            owner,
            activation,
            reservations: 0,
        };
        source.bind_host(&mut ids).unwrap();
        assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
        let [(_, first), (_, second)] = source
            .scheduler()
            .pending_host_requests()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        source.cancel_host_request(first.token).unwrap();
        assert_eq!(
            source.complete_host_request(first.token, first.argument),
            Err(HostEventError::NoPendingRequest)
        );
        assert_eq!(
            source.scheduler().thread_terminal_outcome(1),
            Some(SchedulerTerminalOutcome::HostTerminated(
                HostTerminalOutcome::Cancelled
            ))
        );
        assert!(source.scheduler().thread_frames(1).unwrap().is_empty());
        assert_eq!(
            source
                .scheduler()
                .pending_host_requests()
                .collect::<Vec<_>>(),
            [(2, second)]
        );
        (source, second)
    };
    let (_source, second) = cancelled_first(1, 2);
    #[cfg(feature = "legacy-checkpoint")]
    let image = _source.checkpoint().unwrap();

    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let mut target = open();
        let mut target_ids = Ids {
            owner: 3,
            activation: 4,
            reservations: 0,
        };
        target
            .restore_checkpoint_with_provider(&image, &mut target_ids)
            .unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = cancelled_first(3, 4).0;
    assert_eq!(
        target.fail_host_request(second.token, 17),
        Err(HostEventError::StaleToken)
    );
    let (_, second) = target.scheduler().pending_host_requests().next().unwrap();
    target.pause();
    assert_eq!(
        target.fail_host_request(second.token, 17),
        Err(HostEventError::Paused)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), image);
    target.resume();
    target.fail_host_request(second.token, 17).unwrap();
    assert_eq!(
        target.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::HostTerminated(
            HostTerminalOutcome::Failed(17)
        ))
    );
    assert_eq!(
        target.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(40))
    );
    assert_eq!(target.run(200), SchedulerRunStop::Complete);

    #[cfg(feature = "legacy-checkpoint")]
    let mut restarted = {
        let terminal = target.checkpoint().unwrap();
        let mut restarted = open();
        restarted.restore_checkpoint(&terminal).unwrap();
        assert_eq!(restarted.checkpoint().unwrap(), terminal);
        restarted
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restarted = target;
    #[cfg(feature = "legacy-checkpoint")]
    restarted
        .bind_host(&mut Ids {
            owner: 5,
            activation: 6,
            reservations: 0,
        })
        .unwrap();
    let event = TimedInput {
        at_nanos: 0,
        key: KeyInput::Pressed(0),
    };
    restarted.enqueue_input(event).unwrap();
    assert_eq!(restarted.dispatch_ready_input(0), Ok(Some((event, 4))));
    assert_eq!(restarted.run(200), SchedulerRunStop::Quiescent);
    let (thread, next) = restarted
        .scheduler()
        .pending_host_requests()
        .next()
        .unwrap();
    assert_eq!((thread, next.token.sequence()), (4, 3));
}

#[test]
fn host_termination_preserves_a_held_monitor_and_unfinished_construction() {
    let surface = || Surface::new(1, 1, 0).unwrap();
    let class = b"LockedHostProof";
    let roots: &[(&[u8], &[u8], &[u8])] = &[(class, b"locked", b"()I"), (class, b"peer", b"()I")];
    let locked = |owner, activation| {
        let mut source = HeadlessSession::new(GUARDS, roots, surface()).unwrap();
        source
            .bind_host(&mut Ids {
                owner,
                activation,
                reservations: 0,
            })
            .unwrap();
        assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
        source
    };
    let source = locked(1, 2);
    let lock_id = match source.scheduler().thread_frames(1).unwrap()[0].locals()[0] {
        Some(Value::Object(id)) => id,
        _ => panic!("missing lock"),
    };
    let lock = source
        .scheduler()
        .thread_frame_local_object(1, 0, 0)
        .expect("missing lock");
    assert_eq!(source.scheduler().monitor_owner(lock), Some(1));
    assert_eq!(
        source.scheduler().thread_state(2),
        Some(SchedulerThreadState::BlockedOnMonitor(lock_id))
    );
    #[cfg(feature = "legacy-checkpoint")]
    let image = source.checkpoint().unwrap();

    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let mut target = HeadlessSession::new(GUARDS, roots, surface()).unwrap();
        target
            .restore_checkpoint_with_provider(
                &image,
                &mut Ids {
                    owner: 3,
                    activation: 4,
                    reservations: 0,
                },
            )
            .unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = locked(3, 4);
    assert_eq!(target.scheduler().monitor_owner(lock), None);
    let target_lock = target
        .scheduler()
        .thread_frame_local_object(1, 0, 0)
        .expect("restored lock local");
    assert_eq!(target.scheduler().monitor_owner(target_lock), Some(1));
    let (_, request) = target.scheduler().pending_host_requests().next().unwrap();
    assert_eq!(
        target.cancel_host_request(request.token),
        Err(HostEventError::ActiveMonitor)
    );
    assert_eq!(
        target.fail_host_request(request.token, 17),
        Err(HostEventError::ActiveMonitor)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), image);
    target.complete_host_request(request.token, 9).unwrap();
    assert_eq!(target.run(200), SchedulerRunStop::Complete);
    assert_eq!(target.scheduler().monitor_owner(target_lock), None);
    assert_eq!(
        target.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(9))
    );
    assert_eq!(
        target.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(40))
    );

    let class = b"ConstructingHostProof";
    let mut constructing = HeadlessSession::new_for_class(GUARDS, class, &[], surface()).unwrap();
    constructing
        .bind_host(&mut Ids {
            owner: 5,
            activation: 6,
            reservations: 0,
        })
        .unwrap();
    assert_eq!(constructing.run(200), SchedulerRunStop::Quiescent);
    let (_, request) = constructing
        .scheduler()
        .pending_host_requests()
        .next()
        .unwrap();
    let frames = constructing.scheduler().thread_frames(1).unwrap().to_vec();
    assert_eq!(
        constructing.cancel_host_request(request.token),
        Err(HostEventError::UnfinishedConstruction)
    );
    assert_eq!(
        constructing.scheduler().thread_frames(1),
        Some(frames.as_slice())
    );
    assert_eq!(constructing.scheduler().launch_receiver(), None);
    constructing
        .complete_host_request(request.token, 11)
        .unwrap();
    assert_eq!(constructing.run(200), SchedulerRunStop::Complete);
    let receiver = constructing.scheduler().launch_receiver().unwrap();
    assert_eq!(
        constructing
            .scheduler()
            .instance_field_for_class(receiver, class, b"value", b"I"),
        Some(Value::Int(11))
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn duplicate_second_request_sequence(image: &[u8]) -> Vec<u8> {
    const CORE: usize = 54;
    let mut invalid = image.to_vec();
    let length = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
    let end = CORE + length;
    let [at]: [usize; 1] = image[CORE + 20..end]
        .windows(13)
        .enumerate()
        .filter_map(|(offset, bytes)| {
            (bytes[0] == 3
                && bytes[1..9] == 2u64.to_be_bytes()
                && bytes[9..] == (-3i32).to_be_bytes())
            .then_some(CORE + 20 + offset + 1)
        })
        .collect::<Vec<_>>()
        .try_into()
        .expect("one request record for the second root");
    invalid[at..at + 8].copy_from_slice(&1u64.to_be_bytes());
    refresh_checksums(&mut invalid);
    invalid
}

#[cfg(feature = "legacy-checkpoint")]
fn refresh_checksums(image: &mut [u8]) {
    const CORE: usize = 54;
    let end = CORE + u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
    let core_checksum = rawzip::crc32(&[&image[CORE..CORE + 16], &image[CORE + 20..end]].concat());
    image[CORE + 16..CORE + 20].copy_from_slice(&core_checksum.to_be_bytes());
    let (body, checksum) = image.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
}

#[cfg(feature = "legacy-checkpoint")]
fn swap_independent_context_ids(image: &[u8]) -> Vec<u8> {
    let mut changed = image.to_vec();
    let timer = [&[2u8][..], &10u64.to_be_bytes(), &1u64.to_be_bytes()].concat();
    let host = [&[3u8][..], &1u64.to_be_bytes(), &23i32.to_be_bytes()].concat();
    for (record, old, new) in [(timer, 2u64, 3u64), (host, 3, 2)] {
        let [block]: [usize; 1] = image
            .windows(record.len())
            .enumerate()
            .filter_map(|(offset, bytes)| (bytes == record).then_some(offset))
            .collect::<Vec<_>>()
            .try_into()
            .expect("one block record");
        let id = block - (8 + 2 + 1);
        assert_eq!(&image[id..id + 8], &old.to_be_bytes());
        changed[id..id + 8].copy_from_slice(&new.to_be_bytes());
    }
    refresh_checksums(&mut changed);
    changed
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn rejected_host_identity_reservation_keeps_the_targets_object_handles_valid() {
    struct RejectActivation(usize);
    impl HostIdentityProvider for RejectActivation {
        fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError> {
            Ok(HostIdentity::new([50; 16]))
        }
        fn reserve_activation(
            &mut self,
            _: HostIdentity,
        ) -> Result<HostIdentity, HostIdentityError> {
            self.0 += 1;
            Err(HostIdentityError::Unavailable)
        }
    }
    let mut source = open_independent();
    source.run(200);
    let source_receiver = source.scheduler().launch_receiver().unwrap();
    source
        .bind_host(&mut Ids {
            owner: 1,
            activation: 2,
            reservations: 0,
        })
        .unwrap();
    source
        .spawn_callback(source_receiver, b"echo", Some(23))
        .unwrap();
    assert_eq!(source.run(200), SchedulerRunStop::Quiescent);
    #[cfg(feature = "legacy-checkpoint")]
    let image = source.checkpoint().unwrap();
    let mut target = open_independent();
    assert_eq!(target.run(200), SchedulerRunStop::Complete);
    let receiver = target.scheduler().launch_receiver().unwrap();
    let before = target.checkpoint().unwrap();
    let mut provider = RejectActivation(0);
    assert_eq!(
        target.restore_checkpoint_with_provider(&image, &mut provider),
        Err(SessionError::CoreCheckpoint(
            CheckpointError::IdentityUnavailable
        ))
    );
    assert_eq!(provider.0, 1);
    assert_eq!(target.checkpoint().unwrap(), before);
    assert_eq!(target.spawn_callback(receiver, b"delayed", Some(10)), Ok(2));
    assert_eq!(target.run(200), SchedulerRunStop::Quiescent);
}
