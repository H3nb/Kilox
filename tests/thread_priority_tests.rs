// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{fs, io::Write, path::PathBuf, process::Command, sync::OnceLock, time::SystemTime};

const TRANSFER: &str = "KILOX_THREAD_PRIORITY_IMAGE";
const FIVE_MILLISECONDS: u64 = 5_000_000;

fn midlet() -> MidletRuntime<'static> {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Thread Priority Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Priority Test, , ThreadPriorityMidlet\n\n";
        let entries: &[(&str, &[u8])] = &[
            ("META-INF/MANIFEST.MF", manifest),
            (
                "ThreadPriorityMidlet.class",
                include_bytes!("fixtures/compiled/ThreadPriorityMidlet.class"),
            ),
            (
                "PriorityWorker.class",
                include_bytes!("fixtures/compiled/PriorityWorker.class"),
            ),
        ];
        let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
        for &(name, data) in entries {
            let (entry, config) = zip.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(data).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        zip.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn assert_field(vm: &MidletRuntime<'_>, field: &[u8], expected: i32) {
    assert_eq!(
        vm.session().scheduler().static_field(field, b"I"),
        Some(Value::Int(expected)),
        "field {field:?}"
    );
}

fn finish(vm: &mut MidletRuntime<'_>) {
    assert_field(vm, b"observed", 210);
    assert_field(vm, b"order", 0);
    assert_eq!(
        vm.drive(FIVE_MILLISECONDS, 1024).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_field(vm, b"order", 23415);
    assert_field(vm, b"inherited", 10);
}

#[test]
fn priority_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = midlet();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

#[test]
fn priority_orders_ready_threads_and_survives_fresh_process_restore() {
    let mut vm = midlet();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(1024).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(
        vm.drive(FIVE_MILLISECONDS, 1024).unwrap(),
        SchedulerRunStop::Quiescent
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(2 * FIVE_MILLISECONDS)
    );
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-priority-{}-{nonce}", std::process::id()));
    fs::write(&path, image).unwrap();
    fs::write(path.with_extension("expected"), vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "priority_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path.with_extension("expected")).unwrap();
    fs::remove_file(path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
