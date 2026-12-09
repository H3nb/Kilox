// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{
        SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, SchedulerThreadState, Value,
    },
    session::{HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};

const CLASS: &[u8] = b"StringBufferProof";
const ANSWER_ROOTS: &[(&[u8], &[u8], &[u8])] =
    &[(CLASS, b"answer", b"()I"), (CLASS, b"observer", b"()I")];
const CONTENTION_ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"startContention", b"()I"),
    (CLASS, b"contentionObserver", b"()I"),
];

fn answer_session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("../fixtures/string-buffer-48_0.jar"),
        ANSWER_ROOTS,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn contention_session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("../fixtures/string-buffer-48_0.jar"),
        CONTENTION_ROOTS,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn assert_return(vm: &HeadlessSession, id: u64, value: i32) {
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(id),
        Some(SchedulerTerminalOutcome::Returned(value))
    );
}

fn reach_suspended_answer(vm: &mut HeadlessSession) {
    for _ in 0..10_000 {
        let buffer_saved = matches!(
            vm.scheduler()
                .static_field(b"retainedBuffer", b"Ljava/lang/StringBuffer;"),
            Some(Value::Object(_))
        );
        let text_saved = matches!(
            vm.scheduler()
                .static_field(b"retainedText", b"Ljava/lang/String;"),
            Some(Value::Object(_))
        );
        if buffer_saved && text_saved {
            assert_eq!(vm.scheduler().thread_terminal_outcome(1), None);
            assert_eq!(
                vm.scheduler().thread_frame_method_signature(1, 0),
                Some((&b"answer"[..], &b"()I"[..]))
            );
            return;
        }

        match vm.step() {
            SchedulerStep::GarbageCollected { .. } | SchedulerStep::Advanced { .. } => {}
            SchedulerStep::Returned { thread_id: 2, .. } => {}
            step => panic!("answer fixture stopped before its checkpoint: {step:?}"),
        }
    }
    panic!("answer fixture did not reach its retained-state checkpoint");
}

fn reach_blocked_append(vm: &mut HeadlessSession) {
    assert_eq!(vm.run(10_000), SchedulerRunStop::Quiescent);
    assert_return(vm, 1, 42);
    assert_return(vm, 2, 0);
    assert_eq!(vm.scheduler().thread_count(), 4);
    assert_eq!(
        vm.scheduler().static_field(b"holderEntered", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(
        vm.scheduler().static_field(b"appendStarted", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(
        vm.scheduler().static_field(b"appendCompleted", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(
        vm.scheduler().static_field(b"holderCompleted", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(vm.scheduler().next_timer_deadline(), Some(1_000_000));

    let shared = vm
        .scheduler()
        .static_object_field(b"sharedBuffer", b"Ljava/lang/StringBuffer;")
        .expect("holder published its shared StringBuffer");
    let owner = vm
        .scheduler()
        .monitor_owner(shared)
        .expect("holder owns the shared StringBuffer monitor");
    let blocked = vm
        .scheduler()
        .monitor_entry_order(shared)
        .expect("shared StringBuffer has monitor state");
    assert_eq!(blocked.len(), 1);
    assert_ne!(blocked[0], owner);
    assert!(matches!(
        vm.scheduler().thread_state(blocked[0]),
        Some(SchedulerThreadState::BlockedOnMonitor(_))
    ));
    let append_frame = vm.scheduler().thread_frames(blocked[0]).unwrap().len() - 1;
    assert_eq!(
        vm.scheduler()
            .thread_frame_method_signature(blocked[0], append_frame),
        Some((&b"append"[..], &b"(J)Ljava/lang/StringBuffer;"[..]))
    );
    assert_eq!(
        vm.scheduler().thread_state(owner),
        Some(SchedulerThreadState::WaitingForTimer {
            deadline: 1_000_000
        })
    );
}

fn finish_contention(vm: &mut HeadlessSession) {
    vm.advance_time(1_000_000).unwrap();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().static_field(b"holderCompleted", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(
        vm.scheduler().static_field(b"appendCompleted", b"I"),
        Some(Value::Int(1))
    );

    let input = TimedInput {
        at_nanos: vm.timeline().now_nanos(),
        key: KeyInput::Pressed(0),
    };
    vm.enqueue_input(input).unwrap();
    let (delivered, observer) = vm.dispatch_ready_input(1).unwrap().unwrap();
    assert_eq!(delivered, input);
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_return(vm, observer, 17);
}

#[test]
fn answer_completes_with_retained_buffer_roots() {
    let mut vm = answer_session();
    reach_suspended_answer(&mut vm);
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_return(&vm, 1, 42);
}

#[test]
fn contended_append_releases_the_buffer_monitor() {
    let mut vm = contention_session();
    reach_blocked_append(&mut vm);
    finish_contention(&mut vm);
}
