// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const TRANSFER: &str = "KILOX_BOXED_LONG_TRANSFER";

fn open(entry: &[u8]) -> IntMachine {
    let classes = [include_bytes!("fixtures/compiled/BoxedLongProof.class").as_slice()];
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&classes, b"BoxedLongProof", entry, b"()I")
            .unwrap();
    let vm = IntMachine::new(program);
    for (name, value) in [
        (b"MIN_VALUE".as_slice(), i64::MIN),
        (b"MAX_VALUE".as_slice(), i64::MAX),
    ] {
        assert_eq!(
            vm.static_field_for_class(b"java/lang/Long", name, b"J"),
            Some(Value::Long(value))
        );
    }
    vm
}

fn assert_fault(vm: &IntMachine) {
    let Some(Value::Object(id)) = vm.static_field(b"fault", b"Ljava/lang/NumberFormatException;")
    else {
        panic!("the last parse fault was not retained");
    };
    assert_eq!(
        vm.exception_class_name(id),
        Some("java.lang.NumberFormatException")
    );
    let trace = vm.throwable_trace(id).unwrap();
    assert!(!trace.is_empty());
}

fn checkpoint_at(vm: &mut IntMachine, depth: usize, method: &[u8]) -> Vec<u8> {
    for _ in 0..2_000 {
        if vm.frame_method_signature(depth) == Some((method, b"()I")) {
            return vm.checkpoint().unwrap();
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("missing checkpoint method {method:?}");
}

#[test]
fn boxed_long_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = open(b"answer");
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_fault(&vm);
    assert_eq!(
        checkpoint_at(&mut vm, 2, b"completed"),
        fs::read(path.with_extension("final")).unwrap()
    );
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn boxed_longs_and_parse_faults_keep_their_identities_in_a_fresh_process() {
    let mut vm = open(b"answer");
    let image = checkpoint_at(&mut vm, 1, b"verify");
    assert_fault(&vm);
    let final_image = checkpoint_at(&mut vm, 2, b"completed");
    assert_eq!(vm.run(2_000), Some(42));
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-boxed-long-{}-{nanos}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, image).unwrap();
    fs::write(&expected, final_image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "boxed_long_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(&path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn integral_parse_fault_restores_without_floating_point() {
    let mut vm = open(b"parseOnly");
    let image = checkpoint_at(&mut vm, 1, b"completed");
    assert_fault(&vm);
    let mut restored = open(b"parseOnly");
    restored.restore_checkpoint(&image).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), image);
    assert_fault(&restored);
    assert_eq!(restored.run(2_000), Some(42));
}
