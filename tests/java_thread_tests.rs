// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{
        HostObjectHandle, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
        SchedulerTerminalOutcome, ThrowableTraceFrame, Value,
    },
    session::{HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command};

const DEADLINE: u64 = 3_000_000_000;
const CLASS: &[u8] = b"ThreadProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (CLASS, b"start", b"()I"),
    (CLASS, b"observe", b"()I"),
    (CLASS, b"restart", b"()I"),
];

fn session() -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("fixtures/cldc-thread-45_3.jar"),
        ROOTS,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn activate(vm: &mut HeadlessSession, slot: usize) -> u64 {
    vm.enqueue_input(TimedInput {
        at_nanos: vm.timeline().now_nanos(),
        key: KeyInput::Pressed(0),
    })
    .unwrap();
    vm.dispatch_ready_input(slot).unwrap().unwrap().1
}

fn assert_return(vm: &HeadlessSession, id: u64, value: i32) {
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(id),
        Some(SchedulerTerminalOutcome::Returned(value))
    );
}

fn reach_sleep(vm: &mut HeadlessSession) {
    assert_eq!(vm.run(1_000), SchedulerRunStop::Quiescent);
    assert_return(vm, 1, 42);
    assert_eq!(vm.scheduler().next_timer_deadline(), Some(DEADLINE));
    assert_eq!(vm.scheduler().thread_count(), ROOTS.len() + 1);
    let observer = activate(vm, 1);
    assert_eq!(vm.run(1_000), SchedulerRunStop::Quiescent);
    assert_return(vm, observer, 45);
}

fn finish(vm: &mut HeadlessSession) {
    vm.advance_time(DEADLINE - 1).unwrap();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Quiescent);
    vm.advance_time(1).unwrap();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    assert_eq!(vm.scheduler().thread_count(), ROOTS.len());
    assert_eq!(vm.scheduler().next_timer_deadline(), None);
    let observer = activate(vm, 1);
    let restart = activate(vm, 2);
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    assert_return(vm, observer, 15);
    assert_return(vm, restart, 42);
}

#[test]
fn threads_start_dispatch_sleep_and_wake() {
    let mut vm = session();
    reach_sleep(&mut vm);
    finish(&mut vm);
}

const THROWABLE_PROOF: &[u8] = include_bytes!("fixtures/compiled/ThreadThrowableTraceProof.class");
const THROWABLE_TASK: &[u8] = include_bytes!("fixtures/compiled/ThreadThrowableTask.class");
const RETAINED: (&[u8], &[u8]) = (b"retained", b"Ljava/io/IOException;");

fn throwable_scheduler() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[THROWABLE_PROOF, THROWABLE_TASK],
        &[
            (b"ThreadThrowableTraceProof", b"launch", b"()I"),
            (b"ThreadThrowableTraceProof", b"observer", b"()I"),
        ],
    )
    .expect("prepare original Thread(Runnable) fixture");
    SchedulerMachine::new(program).expect("create scheduler roots")
}

fn retained(vm: &SchedulerMachine) -> HostObjectHandle {
    vm.static_object_field(RETAINED.0, RETAINED.1)
        .expect("guest Thread(Runnable) retained IOException")
}

fn assert_thread_trace(
    vm: &SchedulerMachine,
    exception: HostObjectHandle,
) -> Vec<ThrowableTraceFrame> {
    assert_eq!(
        vm.exception_class_name(exception),
        Some("java.io.IOException")
    );
    let trace = vm
        .throwable_trace(exception)
        .expect("retained Throwable creation trace")
        .to_vec();
    let thread_root = vm.thread_root_method(3).expect("spawned Java Thread root");
    assert_eq!(
        trace.first().map(ThrowableTraceFrame::method_id),
        Some(thread_root)
    );
    assert_eq!(
        vm.method_owner_name(thread_root),
        Some(b"java/lang/Thread".as_slice())
    );
    assert!(trace.iter().any(|frame| {
        vm.method_owner_name(frame.method_id()) == Some(b"ThreadThrowableTask".as_slice())
    }));
    trace
}

fn assert_completed(vm: &SchedulerMachine, expected_trace: &[ThrowableTraceFrame]) {
    assert_eq!(vm.static_field(b"completed", b"I"), Some(Value::Int(1)));
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(7))
    );
    let exception = retained(vm);
    assert_eq!(
        vm.exception_class_name(exception),
        Some("java.io.IOException")
    );
    assert_eq!(vm.throwable_trace(exception), Some(expected_trace));
    assert_eq!(
        vm.method_owner_name(expected_trace[0].method_id()),
        Some(b"java/lang/Thread".as_slice())
    );
}

#[test]
fn spawned_thread_retains_its_throwable_creation_trace() {
    let mut vm = throwable_scheduler();
    let mut trace = None;
    for _ in 0..10_000 {
        if let Some(exception) = vm.static_object_field(RETAINED.0, RETAINED.1) {
            assert_eq!(vm.static_field(b"completed", b"I"), Some(Value::Int(0)));
            assert!(vm.thread_frames(3).is_some());
            trace = Some(assert_thread_trace(&vm, exception));
            break;
        }
        match vm.step() {
            SchedulerStep::Advanced { .. }
            | SchedulerStep::Returned { .. }
            | SchedulerStep::GarbageCollected { .. } => {}
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("guest execution failed: {failure:?}")
            }
            step => panic!("unexpected scheduler stop before Throwable retention: {step:?}"),
        }
    }
    let expected_trace = trace.expect("Thread(Runnable) retained its Throwable");

    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_completed(&vm, &expected_trace);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn thread_checkpoint_worker() {
    let Ok(mode) = std::env::var("KILOX_THREAD_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("KILOX_THREAD_IMAGE").unwrap());
    let mut vm = session();
    if mode == "produce" {
        reach_sleep(&mut vm);
        fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        finish(&mut vm);
        fs::write(path.with_extension("expected"), vm.checkpoint().unwrap()).unwrap();
    } else {
        assert_eq!(mode, "restore");
        let image = fs::read(&path).unwrap();
        vm.restore_checkpoint(&image).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        finish(&mut vm);
        assert_eq!(
            vm.checkpoint().unwrap(),
            fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn threads_start_dispatch_sleep_and_resume_in_a_fresh_process() {
    let path = std::env::temp_dir().join(format!(
        "kilox-thread-{}-{}.image",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for mode in ["produce", "restore"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "thread_checkpoint_worker", "--nocapture"])
            .env("KILOX_THREAD_MODE", mode)
            .env("KILOX_THREAD_IMAGE", &path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_file(path.with_extension("expected")).unwrap();
    fs::remove_file(path).unwrap();
}
