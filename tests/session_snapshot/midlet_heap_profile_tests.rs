// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value},
    session::{
        MidletError, MidletFault, MidletHeapProfile, MidletLimits, MidletRuntime, MidletState,
    },
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const MIDLET: &[u8] = include_bytes!("../fixtures/compiled/HeapProfileMidlet.class");
const OVERFLOW_MIDLET: &[u8] =
    include_bytes!("../fixtures/compiled/HeapProfileOverflowMidlet.class");
const NODE: &[u8] = include_bytes!("../fixtures/compiled/HeapProfileNode.class");
const MIDLET_CLASS: &[u8] = b"HeapProfileMidlet";
const OVERFLOW_CLASS: &[u8] = b"HeapProfileOverflowMidlet";

#[test]
fn exhausted_heap_throws_preallocated_error_and_remains_usable_after_gc() {
    let jar = include_bytes!("../fixtures/allocation-recovery-48_0.jar");
    let mut limits = MidletLimits::frontend_defaults();
    limits.heap.object_records = 24;
    limits.heap.array_bytes = 8192;
    limits.heap.image_bytes = 1024;
    let open = || {
        MidletRuntime::new_from_package_with_limits(
            jar,
            None,
            1,
            Surface::new(1, 1, 0).unwrap(),
            limits,
        )
        .unwrap()
    };
    let mut vm = open();
    construct(&mut vm);
    assert!(start_to_completion(&mut vm) >= 2);
    let check = |runtime: &MidletRuntime| {
        let scheduler = runtime.session().scheduler();
        let class = b"AllocationRecoveryMidlet";
        assert_eq!(
            scheduler.static_field_for_class(class, b"results", b"I"),
            Some(Value::Int(255))
        );
        let error = scheduler
            .static_object_field_for_class(class, b"saved", b"Ljava/lang/OutOfMemoryError;")
            .unwrap();
        assert!(scheduler.throwable_trace(error).is_none());
        let image = scheduler
            .static_object_field_for_class(class, b"image", b"Ljavax/microedition/lcdui/Image;")
            .unwrap();
        assert_eq!(
            scheduler.image(image).unwrap().surface().pixels(),
            &[0xff123456; 4]
        );
    };
    check(&vm);
}

#[test]
fn host_budget_permits_int_arrays_above_the_former_element_cap() {
    let jar = include_bytes!("../fixtures/array-policy-48_0.jar");
    let mut limits = MidletLimits::frontend_defaults();
    limits.heap.array_bytes = 9 * 1024 * 1024;
    for limits in [limits, MidletLimits::frontend_defaults()] {
        let mut runtime = MidletRuntime::new_from_package_with_limits(
            jar,
            None,
            1,
            Surface::new(1, 1, 0).unwrap(),
            limits,
        )
        .unwrap();
        construct(&mut runtime);
        start_to_completion(&mut runtime);
        let vm = runtime.session().scheduler();
        let class = b"ArrayPolicyMidlet";
        for (field, last) in [(b"values".as_slice(), 17), (b"child", 29)] {
            let id = vm
                .static_object_field_for_class(class, field, b"[I")
                .unwrap();
            let array = vm.int_array(id).unwrap();
            assert_eq!(array.len(), 1_048_577);
            assert_eq!((array[0], array[1_048_576]), (0, last));
        }
    }
}

fn package() -> &'static [u8] {
    static PACKAGE: OnceLock<Vec<u8>> = OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            let manifest = "Manifest-Version: 1.0\n\
MIDlet-Name: Heap Profile Proof\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
Runtime-Execution-Environment: MIDP.CLDC\n\
MIDlet-1: Heap Profile, , HeapProfileMidlet\n\n";
            let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
            let mut add = |name: &str, bytes: &[u8]| {
                let (entry, config) = archive.new_file(name).start().unwrap();
                let mut writer = config.wrap(entry);
                writer.write_all(bytes).unwrap();
                let (entry, descriptor) = writer.finish().unwrap();
                entry.finish(descriptor).unwrap();
            };
            add("META-INF/MANIFEST.MF", manifest.as_bytes());
            add("HeapProfileMidlet.class", MIDLET);
            add("HeapProfileOverflowMidlet.class", OVERFLOW_MIDLET);
            add("HeapProfileNode.class", NODE);
            archive.finish().unwrap()
        })
        .as_slice()
}

fn launch(entry: &[u8], profile: MidletHeapProfile) -> MidletRuntime {
    if entry == MIDLET_CLASS {
        MidletRuntime::new_from_package_with_heap_profile(
            package(),
            None,
            1,
            Surface::new(1, 1, 0).unwrap(),
            profile,
        )
        .unwrap()
    } else {
        MidletRuntime::new_with_heap_profile(
            package(),
            entry,
            Surface::new(1, 1, 0).unwrap(),
            profile,
        )
        .unwrap()
    }
}

fn construct(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
}

fn start_to_completion(vm: &mut MidletRuntime) -> usize {
    vm.request_start().unwrap();
    let mut collections = 0;
    for _ in 0..50_000 {
        let step = vm.step().unwrap();
        if matches!(step, SchedulerStep::GarbageCollected { .. }) {
            collections += 1;
        }
        if vm.pending_operation().is_none() {
            assert_eq!(vm.state(), Some(MidletState::Active));
            return collections;
        }
    }
    panic!("MIDlet start did not finish within the instruction bound");
}

fn retained_nodes(vm: &MidletRuntime, class: &[u8]) -> usize {
    let scheduler = vm.session().scheduler();
    let mut current =
        scheduler.static_object_field_for_class(class, b"retained", b"LHeapProfileNode;");
    let mut count = 0;
    while let Some(node) = current {
        count += 1;
        assert!(count <= 300, "retained graph contains a cycle");
        current = scheduler.instance_object_field(node, b"next", b"LHeapProfileNode;");
    }
    count
}

fn assert_retained_images(vm: &MidletRuntime) {
    let scheduler = vm.session().scheduler();
    for name in [b"firstImage".as_slice(), b"secondImage"] {
        let handle = scheduler
            .static_object_field_for_class(
                OVERFLOW_CLASS,
                name,
                b"Ljavax/microedition/lcdui/Image;",
            )
            .unwrap();
        let image = scheduler.image(handle).unwrap();
        assert_eq!(image.surface().dimensions(), (768, 768));
        assert_eq!(image.surface().pixels()[0], 0xffff_ffff);
    }
}

#[test]
fn expanded_heap_collects_with_more_than_64_retained_records() {
    let mut vm = launch(MIDLET_CLASS, MidletHeapProfile::Expanded);
    construct(&mut vm);
    let collections = start_to_completion(&mut vm);
    assert!(collections > 0, "temporary allocations should exercise GC");
    assert_eq!(retained_nodes(&vm, MIDLET_CLASS), 96);
    assert_eq!(vm.state(), Some(MidletState::Active));
    let object_count = vm.session().scheduler().object_count();
    assert!(
        object_count > 64,
        "expanded profile must exceed the legacy cap"
    );
    assert!(object_count < MidletHeapProfile::Expanded.max_object_records());
}

#[test]
fn large_profile_retains_a_300_object_graph() {
    assert_eq!(MidletHeapProfile::Large.max_object_records(), 32_768);
    assert_eq!(
        MidletHeapProfile::Large.max_user_instance_field_slots(),
        Some(262_144)
    );

    let mut large = launch(OVERFLOW_CLASS, MidletHeapProfile::Large);
    construct(&mut large);
    start_to_completion(&mut large);
    assert_eq!(retained_nodes(&large, OVERFLOW_CLASS), 300);
    assert_retained_images(&large);
    let large_count = large.session().scheduler().object_count();
    assert!(large_count > MidletHeapProfile::Expanded.max_object_records());
    assert!(large_count < MidletHeapProfile::Large.max_object_records());
}

fn run_to_object_limit(vm: &mut MidletRuntime, limit: usize) {
    vm.request_start().unwrap();
    for _ in 0..50_000 {
        let scheduler = vm.session().scheduler();
        let before_count = scheduler.object_count();
        match vm.step() {
            Err(MidletError::Fault(MidletFault::UnsupportedException(exception))) => {
                assert_eq!(
                    before_count,
                    limit + 1,
                    "includes the VM's emergency record"
                );
                let scheduler = vm.session().scheduler();
                assert_eq!(scheduler.object_count(), before_count);
                let thread = scheduler.thread_id_at(0).unwrap();
                assert_eq!(
                    scheduler.thread_terminal_outcome(thread),
                    Some(SchedulerTerminalOutcome::Uncaught(exception))
                );
                let handle = scheduler.thread_uncaught_exception(thread).unwrap();
                assert_eq!(
                    scheduler.object_class_name(handle),
                    Some(b"java/lang/OutOfMemoryError".as_slice())
                );
                assert_eq!(scheduler.failure(), None);
                return;
            }
            Err(error) => panic!("unexpected MIDlet failure: {error:?}"),
            Ok(_) => {}
        }
    }
    panic!("MIDlet did not reach the heap-record limit");
}

#[test]
fn legacy_and_expanded_heap_limits_fail_atomically_at_their_own_bounds() {
    let mut legacy = launch(MIDLET_CLASS, MidletHeapProfile::Legacy);
    construct(&mut legacy);
    run_to_object_limit(&mut legacy, MidletHeapProfile::Legacy.max_object_records());

    let mut expanded = launch(OVERFLOW_CLASS, MidletHeapProfile::Expanded);
    construct(&mut expanded);
    run_to_object_limit(
        &mut expanded,
        MidletHeapProfile::Expanded.max_object_records(),
    );
    assert_eq!(
        expanded.session().scheduler().static_field_for_class(
            OVERFLOW_CLASS,
            b"retained",
            b"LHeapProfileNode;"
        ),
        Some(Value::Null),
        "the failing construction must not publish a partial graph"
    );
}
