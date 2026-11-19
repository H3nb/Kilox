// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/IoExceptionProof.class");
const NAME: &[u8] = b"IoExceptionProof";
const RETAINED: &[u8] = b"Ljava/io/IOException;";
const ANSWER: (&[u8], &[u8], &[u8]) = (NAME, b"answer", b"()I");
const GETTER: Option<(&[u8], &[u8])> = Some((b"getMessage", b"()Ljava/lang/String;"));
const TRANSFER: &str = "KILOX_IO_EXCEPTION_TRANSFER";

fn core() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], ANSWER.0, ANSWER.1, ANSWER.2)
            .unwrap(),
    )
}

fn assert_exception(machine: &IntMachine) {
    let Some(Value::Object(id)) = machine.static_field(b"retained", RETAINED) else {
        panic!("missing caught IOException");
    };
    assert_eq!(
        machine.exception_class_name(id),
        Some("java.io.EOFException")
    );
    assert!(!machine.throwable_trace(id).unwrap().is_empty());
    assert!(matches!(
        machine.throwable_message(id),
        Some(Value::Object(_))
    ));
    assert_eq!(machine.frame_method_signature(1), GETTER);
}

#[test]
fn io_exception_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = core();
    vm.restore_checkpoint(&image).unwrap();
    assert_exception(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn io_exception_identity_and_message_survive_a_fresh_process() {
    let mut vm = core();
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == GETTER {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_exception(&vm);

    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-io-exception-{}-{nanos}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "io_exception_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    let child = result.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn scheduler_resumes_the_shared_detail_message_accessor() {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[CLASS],
        &[ANSWER, (NAME, b"observer", b"()I")],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program.clone()).unwrap();
    for _ in 0..2_000 {
        if vm.thread_frame_method_signature(1, 1) == GETTER {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert_eq!(vm.thread_frame_method_signature(1, 1), GETTER);
    let image = vm.checkpoint().unwrap();
    let mut recovered = SchedulerMachine::new(program).unwrap();
    recovered.restore_checkpoint(&image).unwrap();
    assert_eq!(recovered.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        recovered.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}
