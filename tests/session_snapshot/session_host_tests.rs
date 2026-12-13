// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{
        HostEventError, HostIdentity, HostIdentityError, HostIdentityProvider,
        HostPreconditionFailure, HostTerminalOutcome, SchedulerActivationError, SchedulerRunStop,
        SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Value,
    },
    session::{CallbackEntry, HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/session-host.jar");
const GUARDS: &[u8] = include_bytes!("../fixtures/session-host-guards.jar");
const INDEPENDENT: &[u8] = include_bytes!("../fixtures/independent-callbacks.jar");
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
fn independent_callbacks_suspend_on_a_timer_and_a_host_wait_on_the_same_receiver() {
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
    let mut target = session;
    let receiver = target.scheduler().launch_receiver().unwrap();
    assert_eq!(
        target.spawn_callback(receiver, b"delayed", Some(0)),
        Err(SchedulerActivationError::ContextLimit)
    );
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
    let restored = target;
    assert_eq!(restored.scheduler().thread_id_at(0), Some(66));
    assert_eq!(restored.scheduler().selected_thread_id(), Some(65));
}

#[test]
fn two_pending_host_calls_resume_independently() {
    let mut session = open();
    for _ in 0..20 {
        match session.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. } => {}
            SchedulerStep::HostPrecondition(stopped) => {
                assert_eq!(stopped.thread_id, 1);
                assert_eq!(stopped.reason, HostPreconditionFailure::ActivationRequired);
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
        session
            .scheduler()
            .thread_frame_operand_stack(1, 0)
            .unwrap(),
        &[Value::Long(0x100000010)]
    );
    let old: Vec<_> = session.scheduler().pending_host_requests().collect();
    assert_eq!(
        old.iter()
            .map(|(thread, req)| (*thread, req.token.sequence(), req.argument))
            .collect::<Vec<_>>(),
        [(1, 1, 7), (2, 2, -3)]
    );
    let requests: Vec<_> = session.scheduler().pending_host_requests().collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .iter()
            .map(|(id, req)| (*id, req.argument))
            .collect::<Vec<_>>(),
        [(1, 7), (2, -3)]
    );
    assert_eq!(
        session.complete_host_request(requests[0].1.token, 8),
        Err(HostEventError::MismatchedEchoResult)
    );

    let second = requests[1].1;
    session.pause();
    assert_eq!(
        session.complete_host_request(second.token, second.argument),
        Err(HostEventError::Paused)
    );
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
            include_bytes!("../fixtures/compiled/ClassInitHostProof.class"),
        ),
        (
            "InitHostGate.class",
            include_bytes!("../fixtures/compiled/InitHostGate.class"),
        ),
        (
            "org/j2mevm/probe/SessionHost.class",
            include_bytes!("../fixtures/compiled/SessionHost.class"),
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
    let mut restored = pending();
    for session in [&mut source, &mut restored] {
        assert_eq!(session.run(128), SchedulerRunStop::Complete);
        assert_eq!(
            session.scheduler().thread_terminal_outcome(2),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
}

#[test]
fn host_termination_consumes_only_its_request_and_keeps_sequence() {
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

    let mut restarted = target;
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
    let lock_id = match source.scheduler().thread_frame_locals(1, 0).unwrap()[0] {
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
