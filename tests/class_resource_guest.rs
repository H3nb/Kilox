// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{fs, io::Write, path::PathBuf, process::Command, sync::OnceLock, time::SystemTime};

const TRANSFER: &str = "KILOX_CLASS_RESOURCES_TRANSFER";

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

fn runtime() -> MidletRuntime<'static> {
    MidletRuntime::new_from_package(suite(), None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn int_field(vm: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing integer field");
    };
    value
}

fn finish(vm: &mut MidletRuntime<'_>) {
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(vm, b"result"), 17);
    assert_eq!(int_field(vm, b"phase"), 2);
}

#[test]
fn class_resource_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(int_field(&vm, b"phase"), 1);
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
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
        if int_field(&vm, b"phase") == 1 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(
        int_field(&vm, b"phase"),
        1,
        "startApp result {}",
        int_field(&vm, b"result")
    );
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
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
