// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    archive::ArchiveError,
    classfile::{parse_class, ParseErrorKind},
    execution::{
        PackageProgramError, PrepareErrorKind, ReferenceProgramError, SchedulerRunStop, Value,
    },
    session::{MidletError, MidletRuntime, MidletState, SessionError},
    surface::Surface,
};
use std::io::Write;
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/CapacityMidlet.class");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_MIDLET_CAPACITY_TRANSFER";
const LONG_METHOD_PADDING: usize = 8_500;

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
    suite_with_class(CLASS, fillers, padding)
}

fn suite_with_class(class: &[u8], fillers: usize, padding: u32) -> Vec<u8> {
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
    add("CapacityMidlet.class", class);
    for index in 0..fillers {
        let name = format!("A{index:04}");
        add(&format!("{name}.class"), &filler_class(&name, padding));
    }
    archive.finish().unwrap()
}

fn suite_with_long_start(padding: usize, locals: u16) -> Vec<u8> {
    let class = parse_class(CLASS).unwrap();
    let start = class
        .methods
        .iter()
        .find(|member| class.utf8_bytes(member.name_index) == Some(b"startApp"))
        .unwrap();
    let attribute = start
        .attributes
        .iter()
        .find(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"Code"))
        .unwrap();
    let code = start.code.as_ref().unwrap();
    assert!(code.exceptions.is_empty() && code.attributes.is_empty());

    // Each iconst_0/pop pair leaves the original frame shape unchanged;
    // relative branches still target the same instructions after the prefix.
    let info = attribute.info_offset;
    let mut padded_class = CLASS.to_vec();
    padded_class[info - 4..info]
        .copy_from_slice(&((attribute.info.len() + padding) as u32).to_be_bytes());
    padded_class[info + 2..info + 4].copy_from_slice(&locals.to_be_bytes());
    padded_class[info + 4..info + 8]
        .copy_from_slice(&((code.instructions.len() + padding) as u32).to_be_bytes());
    padded_class.splice(
        info + 8..info + 8,
        [0x03, 0x57].into_iter().cycle().take(padding),
    );
    suite_with_class(&padded_class, 0, 0)
}

fn launch(jar: &[u8]) -> Result<MidletRuntime, MidletError> {
    MidletRuntime::new_from_package(jar, None, 1, Surface::new(1, 1, 0).unwrap())
}

fn idle(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
}

fn assert_started(vm: &MidletRuntime, expected: i32) {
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

fn resume(vm: &mut MidletRuntime) {
    vm.request_pause().unwrap();
    idle(vm);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    idle(vm);
    assert_started(vm, 2);
}

#[cfg(feature = "legacy-checkpoint")]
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
fn scaled_midlet_preserves_class_array_and_lifecycle() {
    let jar = suite(1_100, 2_048);
    let mut vm = launch(&jar).unwrap();
    idle(&mut vm);
    vm.request_start().unwrap();
    idle(&mut vm);
    assert_started(&vm, 1);
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert!(image.len() > 2 * 1024 * 1024);

    #[cfg(feature = "legacy-checkpoint")]
    let restored = checkpoint_in_worker(&image, "restore_large_midlet_worker");
    resume(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored, vm.checkpoint().unwrap());
}

#[cfg(feature = "legacy-checkpoint")]
fn checkpoint_in_worker(image: &[u8], worker: &str) -> Vec<u8> {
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
        .args(["--exact", worker, "--nocapture"])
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
    restored_image.unwrap()
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_long_start_app_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let jar = suite_with_long_start(LONG_METHOD_PADDING, 1);
    let mut vm = launch(&jar).unwrap();
    vm.restore_checkpoint(&fs::read(&path).unwrap()).unwrap();
    idle(&mut vm);
    assert_started(&vm, 1);
    fs::write(path, vm.checkpoint().unwrap()).unwrap();
}

#[test]
fn larger_midlet_method_runs_beyond_the_legacy_code_limit() {
    let jar = suite_with_long_start(LONG_METHOD_PADDING, 1);
    let mut vm = launch(&jar).unwrap();
    idle(&mut vm);
    vm.request_start().unwrap();
    assert_eq!(vm.run(5_000).unwrap(), SchedulerRunStop::BudgetExhausted);
    #[cfg(feature = "legacy-checkpoint")]
    let restored = checkpoint_in_worker(&vm.checkpoint().unwrap(), "restore_long_start_app_worker");
    idle(&mut vm);
    assert_started(&vm, 1);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored, vm.checkpoint().unwrap());
}

#[test]
fn expanded_method_length_and_frame_cost_remain_bounded() {
    // The class-file reader rejects code beyond the JVMS 65,535-byte ceiling.
    let oversized_code = suite_with_long_start(65_536, 1);
    let result = launch(&oversized_code);
    assert!(
        matches!(
            &result,
            Err(MidletError::Session(SessionError::Program(
                PackageProgramError::Program(ReferenceProgramError::ClassFile(error))
            ))) if error.kind == ParseErrorKind::InvalidCodeLength
        ),
        "expected an invalid code length, got {:?}",
        result.err()
    );

    // One slot beyond the 512 typed-local admission limit.
    let oversized_locals = suite_with_long_start(LONG_METHOD_PADDING, 513);
    let result = launch(&oversized_locals);
    let Err(MidletError::Session(SessionError::Program(PackageProgramError::Program(
        ReferenceProgramError::Prepare(error),
    )))) = result
    else {
        panic!("expected a method resource limit, got {:?}", result.err());
    };
    assert_eq!(
        error.kind,
        PrepareErrorKind::UnsupportedMethod("resource budget exceeded")
    );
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
