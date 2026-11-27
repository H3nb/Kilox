// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const TRANSFER: &str = "KILOX_BOXED_INTEGRAL_TRANSFER";
const FIXTURE: &str = "KILOX_BOXED_INTEGRAL_FIXTURE";

fn assert_constants(vm: &IntMachine, class: &[u8], descriptor: &[u8], bounds: [Value; 2]) {
    for (name, value) in [b"MIN_VALUE", b"MAX_VALUE"].into_iter().zip(bounds) {
        assert_eq!(
            vm.static_field_for_class(class, name, descriptor),
            Some(value)
        );
    }
}

fn open(fixture: &str, entry: &[u8]) -> IntMachine {
    let bytes = match fixture {
        "BoxedByteProof" => include_bytes!("fixtures/compiled/BoxedByteProof.class").as_slice(),
        "BoxedLongProof" => include_bytes!("fixtures/compiled/BoxedLongProof.class").as_slice(),
        "BoxedIntegerProof" => {
            include_bytes!("fixtures/compiled/BoxedIntegerProof.class").as_slice()
        }
        _ => panic!("unknown fixture {fixture}"),
    };
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[bytes], fixture.as_bytes(), entry, b"()I")
            .unwrap();
    let vm = IntMachine::new(program);
    match fixture {
        "BoxedByteProof" => assert_constants(
            &vm,
            b"java/lang/Byte",
            b"B",
            [Value::Int(-128), Value::Int(127)],
        ),
        "BoxedLongProof" => assert_constants(
            &vm,
            b"java/lang/Long",
            b"J",
            [Value::Long(i64::MIN), Value::Long(i64::MAX)],
        ),
        "BoxedIntegerProof" => assert_constants(
            &vm,
            b"java/lang/Integer",
            b"I",
            [Value::Int(i32::MIN), Value::Int(i32::MAX)],
        ),
        _ => panic!("unknown fixture {fixture}"),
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
fn boxed_integral_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = open(&std::env::var(FIXTURE).unwrap(), b"answer");
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_fault(&vm);
    assert_eq!(
        checkpoint_at(&mut vm, 2, b"completed"),
        fs::read(path.with_extension("final")).unwrap()
    );
    assert_eq!(vm.run(2_000), Some(42));
}

fn check_restored_fixture(fixture: &str) {
    let mut vm = open(fixture, b"answer");
    let image = checkpoint_at(&mut vm, 1, b"verify");
    assert_fault(&vm);
    let final_image = checkpoint_at(&mut vm, 2, b"completed");
    assert_eq!(vm.run(2_000), Some(42));
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-{fixture}-{}-{nanos}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, image).unwrap();
    fs::write(&expected, final_image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "boxed_integral_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .env(FIXTURE, fixture)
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
fn boxed_longs_and_parse_faults_keep_their_identities_in_a_fresh_process() {
    check_restored_fixture("BoxedLongProof");
}

#[test]
fn boxed_integers_and_parse_faults_keep_their_identities_in_a_fresh_process() {
    check_restored_fixture("BoxedIntegerProof");
}

#[test]
fn boxed_bytes_and_parse_faults_keep_their_identities_in_a_fresh_process() {
    check_restored_fixture("BoxedByteProof");
}

#[test]
fn integral_parse_fault_restores_without_floating_point() {
    let mut vm = open("BoxedLongProof", b"parseOnly");
    let image = checkpoint_at(&mut vm, 1, b"completed");
    assert_fault(&vm);
    let mut restored = open("BoxedLongProof", b"parseOnly");
    restored.restore_checkpoint(&image).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), image);
    assert_fault(&restored);
    assert_eq!(restored.run(2_000), Some(42));
}
