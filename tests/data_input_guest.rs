// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/BinaryInputProof.class");
const NAME: &[u8] = b"BinaryInputProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_DATA_INPUT_TRANSFER";

fn scheduler() -> SchedulerMachine {
    let roots: &[(&[u8], &[u8], &[u8])] = &[(NAME, b"answer", b"()I"), (NAME, b"observer", b"()I")];
    SchedulerMachine::new(IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], roots).unwrap())
        .unwrap()
}

fn reading_int(vm: &SchedulerMachine) -> bool {
    vm.static_object_field(b"retained", b"Ljava/io/DataInput;")
        .is_some()
        && vm.thread_frame_method_signature(1, 1)
            == Some((b"readInt".as_slice(), b"()I".as_slice()))
        && vm.thread_frame_pc(1, 1) == Some(5)
}

fn finish(vm: &mut SchedulerMachine) {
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
fn data_input_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = scheduler();
    vm.restore_checkpoint(&image).unwrap();
    assert!(reading_int(&vm));
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
}

fn during_int_read() -> SchedulerMachine {
    let mut vm = scheduler();
    for _ in 0..2_000 {
        if reading_int(&vm) {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert!(reading_int(&vm));
    vm
}

#[test]
fn data_input_completes_a_partial_primitive_read() {
    let mut vm = during_int_read();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn data_input_resumes_a_partial_primitive_read_in_a_new_process() {
    let mut vm = during_int_read();
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-data-input-{}-{nonce}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "data_input_restore_worker", "--nocapture"])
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
