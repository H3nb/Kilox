// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{fs, io::Write, path::PathBuf, process::Command, sync::OnceLock, time::SystemTime};

const TRANSFER: &str = "KILOX_SHORT_ARRAY_TRANSFER";

fn runtime() -> MidletRuntime<'static> {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Short Array Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Arrays, , ShortArrayMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "ShortArrayMidlet.class",
                include_bytes!("fixtures/compiled/ShortArrayMidlet.class"),
            ),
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

fn stage(vm: &MidletRuntime<'_>) -> Value {
    vm.session()
        .scheduler()
        .static_field(b"stage", b"I")
        .unwrap()
}

fn finish(vm: &mut MidletRuntime<'_>) {
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(stage(vm), Value::Int(2));
    vm.request_pause().unwrap();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(stage(vm), Value::Int(3));
}

#[test]
fn short_array_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let checkpoint = fs::read(&path).unwrap();
    let expected = fs::read(path.with_extension("final")).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), checkpoint);
    assert_eq!(stage(&vm), Value::Int(1));
    finish(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), expected);
}

#[test]
fn packaged_short_array_copy_and_nested_call_recover_in_a_new_process() {
    let mut vm = runtime();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..128 {
        if stage(&vm) == Value::Int(1) {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(stage(&vm), Value::Int(1));
    let checkpoint = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-short-array-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, checkpoint).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "short_array_restore_worker", "--nocapture"])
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
