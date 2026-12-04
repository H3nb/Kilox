// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const JAR: &[u8] = include_bytes!("fixtures/constructor-unwind-45_3.jar");
const CLASS: &[u8] = b"ConstructorUnwindProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_CONSTRUCTOR_UNWIND_TRANSFER";

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn caught(vm: &IntMachine) -> Option<i32> {
    match vm.static_field_for_class(CLASS, b"caught", b"I") {
        Some(Value::Int(value)) => Some(value),
        _ => None,
    }
}

fn advance_to_pause(vm: &mut IntMachine, marker: i32) {
    for _ in 0..10_000 {
        let depth = vm.frames().len().saturating_sub(1);
        if caught(vm) == Some(marker)
            && vm.frame_method_signature(depth) == Some((b"pauseWork", b"()V"))
        {
            return;
        }
        match vm.step() {
            Step::Advanced { .. } | Step::GarbageCollected { .. } => {}
            step => panic!("unexpected stop before caught pause: {step:?}"),
        }
    }
    panic!(
        "handler did not reach pauseWork; failure={:?}",
        vm.failure()
    );
}

fn object_static(vm: &IntMachine, field: &[u8]) -> Option<kilox::execution::ObjectId> {
    match vm.static_field_for_class(CLASS, field, b"Ljava/lang/Object;") {
        Some(Value::Object(id)) => Some(id),
        _ => None,
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn constructor_unwind_snapshot_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine(b"publishedAfterSuperThrow");
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(caught(&vm), Some(2));
    let escaped = object_static(&vm, b"escaped").unwrap();
    assert_eq!(object_static(&vm, b"catchAlias"), Some(escaped));
    assert_eq!(
        vm.object_class_name(escaped),
        Some(b"PublishedAfterSuperThrow".as_slice())
    );
    assert_eq!(
        vm.instance_field(escaped, b"marker", b"I"),
        Some(Value::Int(23))
    );
    assert_eq!(vm.run(10_000), Some(42));
}

#[test]
fn caught_constructor_failures_drop_or_preserve_receivers() {
    let mut dropped = machine(b"droppedAfterSuperThrow");
    advance_to_pause(&mut dropped, 1);
    assert_eq!(object_static(&dropped, b"escaped"), None);
    assert_eq!(object_static(&dropped, b"catchAlias"), None);
    let mut restored_drop = dropped.fork_detached();
    assert_eq!(restored_drop.run(10_000), Some(42));
    assert_eq!(dropped.run(10_000), Some(42));

    let mut published = machine(b"publishedAfterSuperThrow");
    advance_to_pause(&mut published, 2);
    assert_eq!(
        published.frames().len(),
        2,
        "the caller remains active in pauseWork"
    );
    assert_eq!(caught(&published), Some(2));
    let escaped = object_static(&published, b"escaped").unwrap();
    assert_eq!(object_static(&published, b"catchAlias"), Some(escaped));
    assert_eq!(
        published.object_class_name(escaped),
        Some(b"PublishedAfterSuperThrow".as_slice())
    );
    assert_eq!(
        published.instance_field(escaped, b"marker", b"I"),
        Some(Value::Int(23))
    );
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = published.checkpoint().unwrap();

        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-constructor-unwind-{}-{nanos}",
            std::process::id()
        ));
        fs::write(&path, &image).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "constructor_unwind_snapshot_worker",
                "--nocapture",
            ])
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
    }
    assert_eq!(published.run(10_000), Some(42));

    let mut nested = machine(b"nestedSuperThrowsAfterPublication");
    assert_eq!(nested.run(10_000), Some(42));
    let nested_id = object_static(&nested, b"escaped").unwrap();
    assert_eq!(object_static(&nested, b"catchAlias"), Some(nested_id));
    assert_eq!(
        nested.object_class_name(nested_id),
        Some(b"NestedLeaf".as_slice())
    );
    assert_eq!(
        nested.instance_field(nested_id, b"marker", b"I"),
        Some(Value::Int(31))
    );
    assert_eq!(
        nested.instance_field(nested_id, b"middleValue", b"I"),
        Some(Value::Int(0))
    );
    assert_eq!(
        nested.instance_field(nested_id, b"leafValue", b"I"),
        Some(Value::Int(0))
    );

    let mut argument = machine(b"superArgumentThrowsBeforeInitialization");
    advance_to_pause(&mut argument, 4);
    assert_eq!(object_static(&argument, b"escaped"), None);
    assert_eq!(object_static(&argument, b"catchAlias"), None);
    let mut restored_argument = argument.fork_detached();
    assert_eq!(restored_argument.run(10_000), Some(42));
    assert_eq!(argument.run(10_000), Some(42));
}
