// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use kilox::{
    execution::CheckpointError,
    session::{HeadlessSession, SessionError},
};
use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome, Value},
    session::{
        MidletError, MidletFault, MidletHeapProfile, MidletLimits, MidletRuntime, MidletState,
    },
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_CLASS_RESOURCES_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const LARGE_TRANSFER: &str = "KILOX_LARGE_CLASS_RESOURCE_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const HEAP_TRANSFER: &str = "KILOX_EXPANDED_HEAP_RESOURCE_TRANSFER";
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
        let class = include_bytes!("fixtures/compiled/ResourceMidlet.class");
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
    include_bytes!("fixtures/large-class-resource.jar")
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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn class_resource_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(int_field(&vm, STREAM_MIDLET, b"phase"), 1);
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn large_class_resource_restore_worker() {
    let Some(path) = std::env::var_os(LARGE_TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = large_runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(int_field(&vm, STREAM_MIDLET, b"largePhase"), 1);
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish_large(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn expanded_heap_resource_restore_worker() {
    let Some(path) = std::env::var_os(HEAP_TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = heap_profile_runtime(MidletHeapProfile::Expanded);
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(int_field(&vm, ARRAY_MIDLET, b"phase"), 1);
    assert_resource_array(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish_expanded_array(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

#[test]
fn midp_suite_class_resources_resume_from_a_checkpoint_in_a_new_process() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-class-resources-{}-{nonce}",
            std::process::id()
        ));
        let expected = path.with_extension("expected");
        fs::write(&path, image).unwrap();
        fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "class_resource_restore_worker", "--nocapture"])
            .env(TRANSFER, &path)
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
}

#[test]
fn midp_suite_large_deflated_class_resource_restores_independent_cursors_in_a_new_process() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert!(
        image.len() < 1_738_360,
        "archive payload must stay outside the checkpoint"
    );
    finish_large(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-large-class-resource-{}-{nonce}",
            std::process::id()
        ));
        let expected = path.with_extension("expected");
        fs::write(&path, image).unwrap();
        fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "large_class_resource_restore_worker",
                "--nocapture",
            ])
            .env(LARGE_TRANSFER, &path)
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
}

#[test]
fn expanded_midlet_heap_reads_large_resource_into_checkpointed_guest_array() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert!(image.len() > LARGE_RESOURCE_LENGTH);
    finish_expanded_array(&mut vm);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-expanded-heap-resource-{}-{nonce}",
            std::process::id()
        ));
        let expected = path.with_extension("expected");
        fs::write(&path, image).unwrap();
        fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "expanded_heap_resource_restore_worker",
                "--nocapture",
            ])
            .env(HEAP_TRANSFER, &path)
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
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert!(image.len() > LARGE_RESOURCE_LENGTH);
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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn invalid_package_stream_images_leave_the_target_session_unchanged() {
    let mut source = runtime();
    assert_eq!(source.run(4_096).unwrap(), SchedulerRunStop::Complete);
    source.request_start().unwrap();
    for _ in 0..4_096 {
        if int_field(&source, STREAM_MIDLET, b"phase") == 1 {
            break;
        }
        source.step().unwrap();
    }
    assert_eq!(int_field(&source, STREAM_MIDLET, b"phase"), 1);
    let image = source.session().checkpoint().unwrap();
    let mut target = HeadlessSession::new_for_midlet(
        suite(),
        b"assets/ResourceMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(target.run(4_096), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();

    const CORE: usize = 54;
    let core_length = u32::from_be_bytes(image[42..46].try_into().unwrap()) as usize;
    let core_end = CORE + core_length;
    let resource = b"assets/data.bin";
    let record_prefix = [
        (resource.len() as u16).to_be_bytes().as_slice(),
        resource,
        &3u32.to_be_bytes(),
    ]
    .concat();
    let path_start = CORE
        + image[CORE..core_end]
            .windows(record_prefix.len())
            .position(|bytes| bytes == record_prefix)
            .unwrap()
        + 2;
    let length_start = path_start + resource.len();
    assert_eq!(&image[length_start..length_start + 4], &3u32.to_be_bytes());

    let cases = [
        (
            path_start,
            b"b".as_slice(),
            CheckpointError::InvalidObjectGraph,
        ),
        (
            length_start,
            &4u32.to_be_bytes(),
            CheckpointError::InvalidObjectGraph,
        ),
        (
            length_start + 4,
            &4u32.to_be_bytes(),
            CheckpointError::InvalidObjectGraph,
        ),
        (
            length_start + 8,
            &4u32.to_be_bytes(),
            CheckpointError::InvalidObjectGraph,
        ),
        (
            CORE + 10,
            &49u16.to_be_bytes(),
            CheckpointError::ProgramMismatch,
        ),
    ];
    for (offset, replacement, error) in cases {
        let mut invalid = image.clone();
        invalid[offset..offset + replacement.len()].copy_from_slice(replacement);
        let checksum =
            rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..core_end]].concat());
        invalid[CORE + 16..CORE + 20].copy_from_slice(&checksum.to_be_bytes());
        let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
        *checksum = rawzip::crc32(body).to_be_bytes();
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(SessionError::CoreCheckpoint(error))
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}
