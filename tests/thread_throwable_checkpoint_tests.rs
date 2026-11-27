// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    HostObjectHandle, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, ThrowableTraceFrame, Value,
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const PROOF: &[u8] = include_bytes!("fixtures/compiled/ThreadThrowableTraceProof.class");
const TASK: &[u8] = include_bytes!("fixtures/compiled/ThreadThrowableTask.class");
const RESTORE_IMAGE: &str = "KILOX_THREAD_THROWABLE_CHECKPOINT";
const RETAINED: (&[u8], &[u8]) = (b"retained", b"Ljava/io/IOException;");

fn machine() -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[PROOF, TASK],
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
fn thread_throwable_restore_worker() {
    let Some(path) = std::env::var_os(RESTORE_IMAGE).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).expect("read producer checkpoint");
    let mut vm = machine();
    vm.restore_checkpoint(&image)
        .expect("restore active Thread(Runnable) context in a fresh process");
    assert_eq!(vm.checkpoint().unwrap(), image);
    let expected_trace = assert_thread_trace(&vm, retained(&vm));
    assert_eq!(vm.static_field(b"completed", b"I"), Some(Value::Int(0)));
    assert!(vm.thread_frames(3).is_some());
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_completed(&vm, &expected_trace);
}

#[test]
fn retained_thread_throwable_trace_restores_in_a_fresh_process() {
    let mut vm = machine();
    let mut snapshot = None;
    for _ in 0..10_000 {
        if let Some(exception) = vm.static_object_field(RETAINED.0, RETAINED.1) {
            assert_eq!(vm.static_field(b"completed", b"I"), Some(Value::Int(0)));
            assert!(vm.thread_frames(3).is_some());
            let trace = assert_thread_trace(&vm, exception);
            snapshot = Some((
                vm.checkpoint()
                    .expect("checkpoint retained thread Throwable"),
                trace,
            ));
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
    let (image, expected_trace) = snapshot.expect("Thread(Runnable) retained its Throwable");

    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_completed(&vm, &expected_trace);

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-thread-throwable-{}-{nonce}.image",
        std::process::id()
    ));
    fs::write(&path, image).expect("write checkpoint for new process");
    let result = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", "thread_throwable_restore_worker", "--nocapture"])
        .env(RESTORE_IMAGE, &path)
        .output();
    fs::remove_file(path).expect("remove temporary checkpoint");
    let child = result.expect("start fresh restore process");
    assert!(
        child.status.success(),
        "fresh restore failed: stdout={} stderr={}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
