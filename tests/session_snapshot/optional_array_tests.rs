// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    execution::{
        PackageProgramError, PrepareErrorKind, ReferenceProgramError, SchedulerRunStop, Value,
    },
    session::{MidletError, MidletRuntime, SessionError},
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("../fixtures/optional-array-48_0.jar");

fn open(jar: &[u8]) -> Result<MidletRuntime, MidletError> {
    MidletRuntime::new(jar, b"OptionalArrayMidlet", Surface::new(1, 1, 0).unwrap())
}

#[test]
fn optional_array_preserves_guarded_access_null_fault_and_missing_class_linkage() {
    let mut vm = open(JAR).unwrap();
    vm.run(1000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(1000).unwrap(), SchedulerRunStop::Complete);
    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.instance_field(scheduler.launch_receiver().unwrap(), b"result", b"I"),
        Some(Value::Int(3))
    );
}

#[test]
fn optional_array_rejects_non_array_receiver_and_primitive_load() {
    let path = "OptionalArrayMidlet.class";
    let archive = PackageArchive::open(JAR).unwrap();
    for (from, to) in [
        (b"[LAbsent;".as_slice(), b"LUnknown;".as_slice()),
        // iconst_0, aaload -> iconst_0, iaload
        (&[0x03, 0x32], &[0x03, 0x2e]),
    ] {
        let mut bytes = archive.read(path).unwrap().unwrap().into_owned();
        let pos = bytes.windows(from.len()).position(|s| s == from).unwrap();
        bytes[pos..pos + from.len()].copy_from_slice(to);
        let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
        let (entry, config) = zip.new_file(path).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(&bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
        let jar = zip.finish().unwrap();
        assert!(matches!(
            open(&jar),
            Err(MidletError::Session(SessionError::Program(PackageProgramError::Program(
                ReferenceProgramError::Prepare(error)
            )))) if error.kind == PrepareErrorKind::TypeMismatch
        ));
    }
}
