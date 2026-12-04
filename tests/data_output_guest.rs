// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/BinaryOutputProof.class");
const NAME: &[u8] = b"BinaryOutputProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_DATA_OUTPUT_TRANSFER";

fn scheduler() -> SchedulerMachine {
    let roots: &[(&[u8], &[u8], &[u8])] = &[(NAME, b"answer", b"()I"), (NAME, b"observer", b"()I")];
    SchedulerMachine::new(IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], roots).unwrap())
        .unwrap()
}

fn writing_int(vm: &SchedulerMachine) -> bool {
    vm.static_object_field(b"retained", b"Ljava/io/ByteArrayOutputStream;")
        .is_some()
        && vm.thread_frame_method_signature(1, 1)
            == Some((b"writeInt".as_slice(), b"(I)V".as_slice()))
        && vm.thread_frame_pc(1, 1) == Some(8)
}

fn finish(vm: &mut SchedulerMachine) {
    for _ in 0..8_000 {
        if vm.static_field(b"didClose", b"I") == Some(Value::Int(1)) {
            break;
        }
        assert!(
            !matches!(vm.step(), SchedulerStep::Complete),
            "{:?}",
            vm.failure()
        );
    }
    assert_eq!(vm.static_field(b"didClose", b"I"), Some(Value::Int(1)));
    #[cfg(feature = "legacy-checkpoint")]
    {
        let closed = vm.checkpoint().unwrap();
        vm.restore_checkpoint(&closed).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), closed);
    }
    assert_eq!(
        vm.run(8_000),
        SchedulerRunStop::Complete,
        "{:?}",
        vm.failure()
    );
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn data_output_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = scheduler();
    vm.restore_checkpoint(&image).unwrap();
    assert!(writing_int(&vm));
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
}

fn during_int_write() -> SchedulerMachine {
    let mut vm = scheduler();
    for _ in 0..2_000 {
        if writing_int(&vm) {
            break;
        }
        assert!(
            !matches!(vm.step(), SchedulerStep::Complete),
            "{:?}",
            vm.failure()
        );
    }
    assert!(writing_int(&vm));
    vm
}

#[test]
fn data_output_completes_a_partial_primitive_write_once() {
    let mut vm = during_int_write();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn data_output_resumes_without_repeating_a_written_byte() {
    let mut vm = during_int_write();
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-data-output-{}-{nonce}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "data_output_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    finish(&mut vm);
}
