// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome, Value},
    session::{
        MidletError, MidletFault, MidletHeapProfile, MidletLimits, MidletRuntime, MidletState,
    },
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const LARGE_RESOURCE_LENGTH: usize = 1_738_360;
const STREAM_MIDLET: &[u8] = b"assets/ResourceMidlet";
const ARRAY_MIDLET: &[u8] = b"assets/LargeResourceArrayMidlet";

fn suite() -> &'static [u8] {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Resource Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Resources, , assets.ResourceMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let class = include_bytes!("../fixtures/compiled/ResourceMidlet.class");
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            ("assets/ResourceMidlet.class", class),
            ("assets/data.bin", &[2, 5, 7]),
            ("root.bin", &[41]),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn large_suite() -> &'static [u8] {
    include_bytes!("../fixtures/large-class-resource.jar")
}

fn runtime_for(package: &'static [u8]) -> MidletRuntime {
    MidletRuntime::new_from_package(package, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn runtime() -> MidletRuntime {
    runtime_for(suite())
}

fn large_runtime() -> MidletRuntime {
    runtime_for(large_suite())
}

fn heap_profile_runtime(profile: MidletHeapProfile) -> MidletRuntime {
    MidletRuntime::new_from_package_with_heap_profile(
        large_suite(),
        None,
        2,
        Surface::new(1, 1, 0).unwrap(),
        profile,
    )
    .unwrap()
}

fn int_field(vm: &MidletRuntime, class: &[u8], name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm
        .session()
        .scheduler()
        .static_field_for_class(class, name, b"I")
    else {
        panic!("missing integer field");
    };
    value
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(vm, STREAM_MIDLET, b"result"), 17);
    assert_eq!(int_field(vm, STREAM_MIDLET, b"phase"), 2);
}

fn finish_large(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(vm, STREAM_MIDLET, b"result"), 17);
    assert_eq!(int_field(vm, STREAM_MIDLET, b"phase"), 2);
    assert_eq!(int_field(vm, STREAM_MIDLET, b"largeResult"), 42);
    assert_eq!(int_field(vm, STREAM_MIDLET, b"largePhase"), 2);
}

fn expected_resource_byte(index: usize) -> u8 {
    ((index * 73 + (index >> 8) * 11 + (index >> 16) * 37) & 255) as u8
}

fn assert_resource_array(vm: &MidletRuntime) {
    let scheduler = vm.session().scheduler();
    let handle = scheduler
        .static_object_field_for_class(ARRAY_MIDLET, b"resourceBytes", b"[B")
        .expect("guest resource array is retained");
    let bytes = scheduler
        .byte_array(handle)
        .expect("guest field is a byte array");
    assert_eq!(bytes.len(), LARGE_RESOURCE_LENGTH);
    for (index, byte) in bytes.iter().copied().enumerate() {
        assert_eq!(byte as u8, expected_resource_byte(index), "byte {index}");
    }
}

fn finish_expanded_array(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(vm, ARRAY_MIDLET, b"phase"), 2);
    assert_eq!(int_field(vm, ARRAY_MIDLET, b"result"), 42);
    assert_resource_array(vm);
}

#[test]
fn midp_suite_class_resources_remain_readable_after_a_pause_in_execution() {
    let mut vm = runtime();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..4_096 {
        if int_field(&vm, STREAM_MIDLET, b"phase") == 1 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(
        int_field(&vm, STREAM_MIDLET, b"phase"),
        1,
        "startApp result {}",
        int_field(&vm, STREAM_MIDLET, b"result")
    );
    finish(&mut vm);
}

#[test]
fn large_deflated_class_resources_keep_independent_cursors() {
    let mut vm = large_runtime();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..4_096 {
        if int_field(&vm, STREAM_MIDLET, b"largePhase") == 1 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(
        int_field(&vm, STREAM_MIDLET, b"largePhase"),
        1,
        "startApp result {}",
        int_field(&vm, STREAM_MIDLET, b"largeResult")
    );
    finish_large(&mut vm);
}

#[test]
fn expanded_midlet_heap_reads_large_resource_into_guest_array() {
    let mut vm = heap_profile_runtime(MidletHeapProfile::Expanded);
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..4_096 {
        if int_field(&vm, ARRAY_MIDLET, b"phase") == 1 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(int_field(&vm, ARRAY_MIDLET, b"phase"), 1);
    assert_resource_array(&vm);
    finish_expanded_array(&mut vm);
}

#[test]
fn large_midlet_heap_keeps_the_expanded_byte_array_budget() {
    let mut vm = heap_profile_runtime(MidletHeapProfile::Large);
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..4_096 {
        if int_field(&vm, ARRAY_MIDLET, b"phase") == 1 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(int_field(&vm, ARRAY_MIDLET, b"phase"), 1);
    assert_resource_array(&vm);
    finish_expanded_array(&mut vm);
}

#[test]
fn explicit_array_budget_rejects_the_same_large_guest_array() {
    let mut limits = MidletLimits::from(MidletHeapProfile::Legacy);
    limits.heap.array_bytes = 1024 * 1024;
    let mut vm = MidletRuntime::new_from_package_with_limits(
        large_suite(),
        None,
        2,
        Surface::new(1, 1, 0).unwrap(),
        limits,
    )
    .unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let mut failure = None;
    for _ in 0..4_096 {
        match vm.step() {
            Ok(_) => {}
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    let Some(MidletError::Fault(MidletFault::UnsupportedException(exception))) = failure else {
        panic!("expected guest exhaustion, got {failure:?}");
    };
    let scheduler = vm.session().scheduler();
    let thread = scheduler.thread_id_at(0).unwrap();
    assert_eq!(
        scheduler.thread_terminal_outcome(thread),
        Some(SchedulerTerminalOutcome::Uncaught(exception))
    );
    assert_eq!(
        scheduler.object_class_name(scheduler.thread_uncaught_exception(thread).unwrap()),
        Some(b"java/lang/OutOfMemoryError".as_slice())
    );
    assert_eq!(int_field(&vm, ARRAY_MIDLET, b"phase"), 0);
}
