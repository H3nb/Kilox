// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_STACK_OPERATIONS_CHECKPOINT";

fn machine() -> IntMachine {
    let bytes = include_bytes!("fixtures/compiled/StackOpsProof.class");
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], b"StackOpsProof", b"answer", b"()I")
            .unwrap();
    IntMachine::new(program)
}

fn after_long_array_permutation(vm: &IntMachine) -> bool {
    matches!(
        vm.operand_stack(),
        [
            ..,
            Value::Long(15),
            Value::Object(_),
            Value::Int(0),
            Value::Long(15)
        ]
    )
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn stack_operation_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert!(after_long_array_permutation(&vm));
    assert_eq!(vm.run(512), Some(42));
}

fn after_long_array_assignment() -> IntMachine {
    let mut vm = machine();
    for _ in 0..512 {
        if after_long_array_permutation(&vm) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert!(after_long_array_permutation(&vm));
    vm
}

#[test]
fn guest_assignment_permutations_preserve_the_operand_stack() {
    let mut vm = after_long_array_assignment();
    assert_eq!(vm.run(512), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_assignment_permutations_resume_in_a_fresh_process() {
    let mut vm = after_long_array_assignment();
    let image = vm.checkpoint().unwrap();
    assert_eq!(vm.run(512), Some(42));

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-stack-{}-{nonce}", std::process::id()));
    fs::write(&path, image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "stack_operation_restore_worker", "--nocapture"])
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
}
