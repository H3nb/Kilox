// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    archive::ArchiveError,
    execution::{PackageProgramError, ReferenceProgramError, SchedulerRunStop, Value},
    session::{MidletError, MidletRuntime, MidletState, SessionError},
    surface::Surface,
};
use std::{fs, io::Write, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/CapacityMidlet.class");
const TRANSFER: &str = "KILOX_MIDLET_CAPACITY_TRANSFER";

// Original abstract class with five static fields, seven declared methods and
// one opaque attribute. Its name sorts before CapacityMidlet in each bundle.
fn filler_class(name: &str, padding: u32) -> Vec<u8> {
    fn utf8(bytes: &mut Vec<u8>, text: &str) {
        bytes.push(1);
        bytes.extend((text.len() as u16).to_be_bytes());
        bytes.extend(text.as_bytes());
    }
    let mut bytes = b"\xca\xfe\xba\xbe\0\0\0\x30\0\x14".to_vec();
    utf8(&mut bytes, name); // 1
    bytes.extend([7, 0, 1]); // 2
    utf8(&mut bytes, "java/lang/Object"); // 3
    bytes.extend([7, 0, 3]); // 4
    utf8(&mut bytes, "I"); // 5
    utf8(&mut bytes, "()I"); // 6
    utf8(&mut bytes, "CapacityPadding"); // 7
    for index in 0..5 {
        utf8(&mut bytes, &format!("field{index}"));
    }
    for index in 0..7 {
        utf8(&mut bytes, &format!("method{index}"));
    }
    bytes.extend([4, 0x21, 0, 2, 0, 4, 0, 0, 0, 5]);
    for name in 8..=12 {
        bytes.extend([0, 9, 0, name, 0, 5, 0, 0]);
    }
    bytes.extend([0, 7]);
    for name in 13..=19 {
        bytes.extend([4, 1, 0, name, 0, 6, 0, 0]);
    }
    bytes.extend([0, 1, 0, 7]);
    bytes.extend(padding.to_be_bytes());
    bytes.resize(bytes.len() + padding as usize, 0);
    bytes
}

fn suite(fillers: usize, padding: u32) -> Vec<u8> {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Capacity Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
Runtime-Execution-Environment: MIDP.CLDC\n\
MIDlet-1: Capacity, , CapacityMidlet\n\n";
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let mut add = |name: &str, bytes: &[u8]| {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    };
    add("META-INF/MANIFEST.MF", MANIFEST);
    add("CapacityMidlet.class", CLASS);
    for index in 0..fillers {
        let name = format!("A{index:04}");
        add(&format!("{name}.class"), &filler_class(&name, padding));
    }
    archive.finish().unwrap()
}

fn launch(jar: &[u8]) -> Result<MidletRuntime<'_>, MidletError> {
    MidletRuntime::new_from_package(jar, None, 1, Surface::new(1, 1, 0).unwrap())
}

fn idle(vm: &mut MidletRuntime<'_>) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
}

fn assert_started(vm: &MidletRuntime<'_>, expected: i32) {
    assert_eq!(vm.state(), Some(MidletState::Active));
    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.static_field(b"starts", b"I"),
        Some(Value::Int(expected))
    );
    let array = scheduler
        .static_object_field(b"instances", b"[LCapacityMidlet;")
        .unwrap();
    assert_eq!(
        scheduler.object_class_name(array),
        Some(b"[LCapacityMidlet;".as_slice())
    );
}

fn resume(vm: &mut MidletRuntime<'_>) {
    vm.request_pause().unwrap();
    idle(vm);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    idle(vm);
    assert_started(vm, 2);
}

#[test]
fn restore_large_midlet_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let jar = suite(1_100, 2_048);
    let image = fs::read(&path).unwrap();
    let mut vm = launch(&jar).unwrap();
    vm.restore_checkpoint(&image).unwrap();
    assert_started(&vm, 1);
    assert_eq!(vm.checkpoint().unwrap(), image);
    resume(&mut vm);
    fs::write(path, vm.checkpoint().unwrap()).unwrap();
}

#[test]
fn scaled_midlet_preserves_class_array_and_lifecycle_in_a_fresh_process() {
    let jar = suite(1_100, 2_048);
    let mut vm = launch(&jar).unwrap();
    idle(&mut vm);
    vm.request_start().unwrap();
    idle(&mut vm);
    assert_started(&vm, 1);
    let image = vm.checkpoint().unwrap();
    assert!(image.len() > 2 * 1024 * 1024);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-midlet-capacity-{}-{nonce}",
        std::process::id()
    ));
    fs::write(&path, image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "restore_large_midlet_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    let restored_image = fs::read(&path);
    fs::remove_file(path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
    resume(&mut vm);
    assert_eq!(restored_image.unwrap(), vm.checkpoint().unwrap());
}

#[test]
fn expanded_class_count_and_bytes_remain_bounded() {
    assert!(matches!(
        launch(&suite(2_048, 0)),
        Err(MidletError::Session(SessionError::Program(
            PackageProgramError::Program(ReferenceProgramError::InputTooLarge)
        )))
    ));
    assert!(matches!(
        launch(&suite(1_100, 4_096)),
        Err(MidletError::Session(SessionError::Program(
            PackageProgramError::Archive(ArchiveError::LimitExceeded)
        )))
    ));
}
