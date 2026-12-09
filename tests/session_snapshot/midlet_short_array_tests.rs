// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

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
            include_bytes!("../fixtures/compiled/NestedArrayMidlet.class"),
        ),
        Fixture::Short => (
            &SINGLE,
            "ShortArrayMidlet",
            include_bytes!("../fixtures/compiled/ShortArrayMidlet.class"),
        ),
        Fixture::Numeric => (
            &NUMERIC,
            "NumericArrayMidlet",
            include_bytes!("../fixtures/compiled/NumericArrayMidlet.class"),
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
    finish(&mut vm);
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
    finish(&mut vm);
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
    finish(&mut vm);
}
