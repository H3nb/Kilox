// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_ENUMERATION_CHECKPOINT";

fn machine() -> IntMachine {
    let classes = [include_bytes!("fixtures/compiled/EnumerationProof.class").as_slice()];
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &classes,
        b"EnumerationProof",
        b"answer",
        b"()I",
    )
    .unwrap();
    IntMachine::new(program)
}

fn finish(vm: &mut IntMachine) {
    let Some(Value::Object(id)) =
        vm.static_field(b"exhausted", b"Ljava/util/NoSuchElementException;")
    else {
        panic!("missing caught exhaustion exception");
    };
    assert_eq!(
        vm.exception_class_name(id),
        Some("java.util.NoSuchElementException")
    );
    assert_eq!(vm.throwable_trace(id).unwrap().len(), 2);
    assert_eq!(vm.run(2_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn enumeration_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
}

fn pending_exhaustion() -> IntMachine {
    let mut vm = machine();
    const CHECKPOINT_METHOD: (&[u8], &[u8]) = (b"afterCheckpoint", b"()I");
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == Some(CHECKPOINT_METHOD) {
            break;
        }
        let step = vm.step();
        assert!(
            matches!(step, Step::Advanced { .. } | Step::GarbageCollected { .. }),
            "{step:?}"
        );
    }
    assert_eq!(vm.frame_method_signature(1), Some(CHECKPOINT_METHOD));
    vm
}

#[test]
fn enumeration_dispatch_and_exhaustion_resume() {
    let mut vm = pending_exhaustion();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn enumeration_dispatch_and_exhaustion_survive_a_fresh_process() {
    let mut vm = pending_exhaustion();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-enumeration-{}-{nanos}", std::process::id()));
    fs::write(&path, image).unwrap();
    let worker = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "enumeration_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(&path).unwrap();
    let worker = worker.unwrap();
    assert!(
        worker.status.success(),
        "{} {}",
        String::from_utf8_lossy(&worker.stdout),
        String::from_utf8_lossy(&worker.stderr)
    );
}
