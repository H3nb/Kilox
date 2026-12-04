// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    classfile::parse_class,
    execution::{
        IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Step,
    },
    session::HeadlessSession,
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

const CLASS: &[u8] = b"StringBufferCapacityProof";
const CLASS_BYTES: &[u8] = include_bytes!("fixtures/compiled/StringBufferCapacityProof.class");
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"answer", b"()I"), (CLASS, b"observer", b"()I")];
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_STRING_BUFFER_CAPACITY";
const INSERT: (&[u8], &[u8]) = (b"insert", b"(ILjava/lang/String;)Ljava/lang/StringBuffer;");

fn session() -> HeadlessSession {
    static ARCHIVE: OnceLock<Vec<u8>> = OnceLock::new();
    let archive = ARCHIVE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let (entry, config) = archive
            .new_file("StringBufferCapacityProof.class")
            .start()
            .unwrap();
        let mut entry = config.wrap(entry);
        entry.write_all(CLASS_BYTES).unwrap();
        let (entry, descriptor) = entry.finish().unwrap();
        entry.finish(descriptor).unwrap();
        archive.finish().unwrap()
    });
    HeadlessSession::new(archive, ROOTS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

#[test]
fn buffer_copy_collects_unreachable_string_before_copying() {
    let mut class = parse_class(CLASS_BYTES).unwrap();
    // The singleton preparer accepts 48.0. The scheduler fixture keeps its original 45.3.
    class.major_version = 48;
    class.minor_version = 0;
    let program =
        IntProgram::prepare_reference_program(&class, b"copyAfterPressure", b"()I").unwrap();
    let mut vm = IntMachine::new(program);
    let mut collected = false;
    for _ in 0..1000 {
        match vm.step() {
            Step::Advanced { .. } => {}
            Step::GarbageCollected { .. } => collected = true,
            Step::Returned(value) => {
                assert_eq!(value, 42);
                assert!(collected);
                return;
            }
            step => panic!("buffer copy failed: {step:?}"),
        }
    }
    panic!("buffer copy did not finish");
}

fn finish(vm: &mut HeadlessSession) {
    let scheduler = vm.scheduler();
    assert_eq!(
        scheduler.thread_frame_method_signature(1, 1),
        Some((b"continueAfterCheckpoint".as_slice(), b"()I".as_slice()))
    );
    for (field, descriptor, class) in [
        (
            b"nullArgument".as_slice(),
            b"Ljava/lang/NullPointerException;".as_slice(),
            "java.lang.NullPointerException",
        ),
        (
            b"nullBuffer".as_slice(),
            b"Ljava/lang/NullPointerException;".as_slice(),
            "java.lang.NullPointerException",
        ),
        (
            b"negativeCapacity".as_slice(),
            b"Ljava/lang/NegativeArraySizeException;".as_slice(),
            "java.lang.NegativeArraySizeException",
        ),
        (
            b"invalidInsertion".as_slice(),
            b"Ljava/lang/IndexOutOfBoundsException;".as_slice(),
            "java.lang.StringIndexOutOfBoundsException",
        ),
    ] {
        let object = scheduler.static_object_field(field, descriptor).unwrap();
        assert_eq!(scheduler.exception_class_name(object), Some(class));
        assert_eq!(scheduler.throwable_trace(object).unwrap().len(), 2);
    }
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(0))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn string_buffer_capacity_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = session();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    let final_image = fs::read(path.with_extension("final")).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), final_image);

    let during_insert = fs::read(path.with_extension("insert")).unwrap();
    vm.restore_checkpoint(&during_insert).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), during_insert);
    run_to_guest_checkpoint(&mut vm, |_| None);
    finish(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), final_image);
}

fn run_to_guest_checkpoint(
    vm: &mut HeadlessSession,
    mut at_insert: impl FnMut(&HeadlessSession) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let mut insert_image = None;
    for _ in 0..10_000 {
        if vm.scheduler().thread_frame_method_signature(1, 1)
            == Some((b"continueAfterCheckpoint".as_slice(), b"()I".as_slice()))
        {
            return insert_image;
        }
        if insert_image.is_none()
            && vm.scheduler().thread_frame_method_signature(1, 1) == Some(INSERT)
            && vm.scheduler().thread_frame_pc(1, 1) == Some(5)
        {
            insert_image = at_insert(vm);
        }
        match vm.step() {
            SchedulerStep::Advanced { .. }
            | SchedulerStep::GarbageCollected { .. }
            | SchedulerStep::Returned { thread_id: 2, .. } => {}
            step => panic!("StringBuffer fixture stopped before its checkpoint: {step:?}"),
        }
    }
    panic!("StringBuffer fixture never reached its checkpoint");
}

#[test]
fn capacities_insertions_and_faults_complete() {
    let mut vm = session();
    let mut saw_insert = false;
    run_to_guest_checkpoint(&mut vm, |_| {
        saw_insert = true;
        None
    });
    assert!(saw_insert);
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn capacities_insertions_and_faults_resume_in_a_fresh_process() {
    let mut vm = session();
    let during_insert =
        run_to_guest_checkpoint(&mut vm, |vm| Some(vm.checkpoint().unwrap())).unwrap();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
    let final_image = vm.checkpoint().unwrap();

    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kilox-string-buffer-capacity-{}-{time}",
        std::process::id()
    ));
    fs::write(&path, image).unwrap();
    fs::write(path.with_extension("insert"), during_insert).unwrap();
    fs::write(path.with_extension("final"), final_image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "string_buffer_capacity_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path.with_extension("final")).unwrap();
    fs::remove_file(path.with_extension("insert")).unwrap();
    fs::remove_file(path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
