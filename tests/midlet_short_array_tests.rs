// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_SHORT_ARRAY_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const NESTED_TRANSFER: &str = "KILOX_NESTED_ARRAY_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const NUMERIC_TRANSFER: &str = "KILOX_NUMERIC_ARRAY_TRANSFER";

enum Fixture {
    Short,
    Nested,
    Numeric,
}

fn runtime(fixture: Fixture) -> MidletRuntime {
    const MANIFEST: &str = "Manifest-Version: 1.0\n\
MIDlet-Name: Short Array Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n";

    static SINGLE: OnceLock<Vec<u8>> = OnceLock::new();
    static NESTED: OnceLock<Vec<u8>> = OnceLock::new();
    static NUMERIC: OnceLock<Vec<u8>> = OnceLock::new();
    let (suite, class, bytes): (&_, _, &[u8]) = match fixture {
        Fixture::Nested => (
            &NESTED,
            "NestedArrayMidlet",
            include_bytes!("fixtures/compiled/NestedArrayMidlet.class"),
        ),
        Fixture::Short => (
            &SINGLE,
            "ShortArrayMidlet",
            include_bytes!("fixtures/compiled/ShortArrayMidlet.class"),
        ),
        Fixture::Numeric => (
            &NUMERIC,
            "NumericArrayMidlet",
            include_bytes!("fixtures/compiled/NumericArrayMidlet.class"),
        ),
    };
    let suite = suite.get_or_init(|| {
        let manifest = format!("{MANIFEST}MIDlet-1: Arrays, , {class}\n\n");
        let entry = format!("{class}.class");
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", manifest.as_bytes()),
            (entry.as_str(), bytes),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn stage(vm: &MidletRuntime) -> Value {
    vm.session()
        .scheduler()
        .static_field(b"stage", b"I")
        .unwrap()
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(256).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(stage(vm), Value::Int(2));
    vm.request_pause().unwrap();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(stage(vm), Value::Int(3));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn short_array_restore_worker() {
    let Some((path, fixture)) = [
        (TRANSFER, Fixture::Short),
        (NESTED_TRANSFER, Fixture::Nested),
        (NUMERIC_TRANSFER, Fixture::Numeric),
    ]
    .into_iter()
    .find_map(|(key, fixture)| std::env::var_os(key).map(|path| (PathBuf::from(path), fixture))) else {
        return;
    };
    let checkpoint = fs::read(&path).unwrap();
    let expected = fs::read(path.with_extension("final")).unwrap();
    let mut vm = runtime(fixture);
    vm.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), checkpoint);
    assert_eq!(stage(&vm), Value::Int(1));
    finish(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), expected);
}

#[test]
fn packaged_short_array_copy_and_nested_call_complete() {
    let mut vm = runtime(Fixture::Short);
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..128 {
        if stage(&vm) == Value::Int(1) {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(stage(&vm), Value::Int(1));
    #[cfg(feature = "legacy-checkpoint")]
    let checkpoint = vm.checkpoint().unwrap();
    finish(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    restore_in_new_process(TRANSFER, &checkpoint, &vm.checkpoint().unwrap());
}

#[test]
fn packaged_nested_arrays_recover_sparse_rows_and_shared_aliases() {
    let mut vm = runtime(Fixture::Nested);
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let mut collected = false;
    for _ in 0..2048 {
        if stage(&vm) == Value::Int(1) {
            break;
        }
        collected |= matches!(vm.step().unwrap(), SchedulerStep::GarbageCollected { .. });
    }
    assert!(
        collected,
        "the entire matrix must drive collection before allocation"
    );
    assert_eq!(stage(&vm), Value::Int(1));
    #[cfg(feature = "legacy-checkpoint")]
    let checkpoint = vm.checkpoint().unwrap();
    finish(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    restore_in_new_process(NESTED_TRANSFER, &checkpoint, &vm.checkpoint().unwrap());
}

#[test]
fn packaged_numeric_arrays_recover_floating_values_and_category_two_operands() {
    let mut vm = runtime(Fixture::Numeric);
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..256 {
        if stage(&vm) == Value::Int(1) {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(stage(&vm), Value::Int(1));
    #[cfg(feature = "legacy-checkpoint")]
    let checkpoint = vm.checkpoint().unwrap();
    finish(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    restore_in_new_process(NUMERIC_TRANSFER, &checkpoint, &vm.checkpoint().unwrap());
}

#[cfg(feature = "legacy-checkpoint")]
fn restore_in_new_process(transfer: &str, checkpoint: &[u8], final_image: &[u8]) {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-short-array-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, checkpoint).unwrap();
    fs::write(&expected, final_image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "short_array_restore_worker", "--nocapture"])
        .env(transfer, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
