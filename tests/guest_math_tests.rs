// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_MATH_TRANSFER";
const VERIFY: (&[u8], &[u8]) = (b"verify", b"()I");

fn machine() -> IntMachine {
    let class = include_bytes!("fixtures/compiled/MathProof.class");
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[class], b"MathProof", b"answer", b"()I")
            .unwrap(),
    )
}

fn assert_operands(vm: &IntMachine) {
    assert_eq!(vm.frame_method_signature(1), Some(VERIFY));
    assert_eq!(
        vm.static_field(b"intMinimum", b"I"),
        Some(Value::Int(i32::MIN))
    );
    assert_eq!(
        vm.static_field(b"longMinimum", b"J"),
        Some(Value::Long(i64::MIN))
    );
    assert_eq!(
        vm.static_field(b"floatNegativeZero", b"F"),
        Some(Value::Float((-0.0_f32).to_bits()))
    );
    assert_eq!(
        vm.static_field(b"doublePositiveZero", b"D"),
        Some(Value::Double(0))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_math_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_operands(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.run(1_000), Some(42));
}

fn before_numeric_verification() -> IntMachine {
    let mut vm = machine();
    for _ in 0..100 {
        if vm.frame_method_signature(1) == Some(VERIFY) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_operands(&vm);
    vm
}

#[test]
fn guest_math_preserves_cldc_numeric_operands() {
    let mut vm = before_numeric_verification();
    assert_eq!(vm.run(1_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn guest_math_uses_cldc_numeric_rules_after_fresh_process_restore() {
    let mut vm = before_numeric_verification();
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-math-{}-{nanos}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "guest_math_worker", "--nocapture"])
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
    assert_eq!(vm.run(1_000), Some(42));
}
