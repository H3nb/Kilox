// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    classfile::parse_class,
    execution::{
        IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Step,
    },
    session::HeadlessSession,
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const CLASS: &[u8] = b"StringBufferCapacityProof";
const CLASS_BYTES: &[u8] = include_bytes!("../fixtures/compiled/StringBufferCapacityProof.class");
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"answer", b"()I"), (CLASS, b"observer", b"()I")];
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

fn reach_suspended_buffer_operation(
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
    reach_suspended_buffer_operation(&mut vm, |_| {
        saw_insert = true;
        None
    });
    assert!(saw_insert);
    finish(&mut vm);
}
