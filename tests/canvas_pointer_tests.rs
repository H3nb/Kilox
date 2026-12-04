// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{KeyInput, MidletRuntime, MidletState, PointerInput, TimedInput},
    surface::{Point, Surface},
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_CANVAS_POINTER_TRANSFER";
const WAKE: u64 = 10_000_000;
const RELEASE: u64 = 20_000_000;

fn runtime() -> MidletRuntime {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Pointer Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Pointer, , PointerMidlet\n\n";
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: &[(&str, &[u8])] = &[
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "PointerMidlet.class",
                include_bytes!("fixtures/compiled/PointerMidlet.class"),
            ),
            (
                "PointerCanvas.class",
                include_bytes!("fixtures/compiled/PointerCanvas.class"),
            ),
        ];
        for &(name, bytes) in entries {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(16, 16, 0xff00_0000).unwrap())
        .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing pointer field {name:?}");
    };
    value
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(field(vm, b"capabilities"), 3);
    assert_eq!(field(vm, b"order"), 1);
    assert_eq!((field(vm, b"pressX"), field(vm, b"pressY")), (2, 3));
    vm.drive(WAKE, 2_000).unwrap();
    assert_eq!(field(vm, b"order"), 1234);
    assert_eq!(field(vm, b"key"), 53);
    assert_eq!((field(vm, b"dragX"), field(vm, b"dragY")), (-3, 7));
    vm.drive(RELEASE - WAKE, 2_000).unwrap();
    assert_eq!(field(vm, b"order"), 12345);
    assert_eq!((field(vm, b"releaseX"), field(vm, b"releaseY")), (4, -8));

    vm.set_foreground(false).unwrap();
    vm.enqueue_pointer(RELEASE, PointerInput::Pressed(Point { x: 12, y: 13 }))
        .unwrap();
    vm.run(2_000).unwrap();
    vm.set_foreground(true).unwrap();
    vm.run(2_000).unwrap();
    assert_eq!(field(vm, b"order"), 12345);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn pointer_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("final")).unwrap()
    );
}

fn with_pending_pointer_release() -> MidletRuntime {
    let mut vm = runtime();
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm.enqueue_pointer(0, PointerInput::Pressed(Point { x: 2, y: 3 }))
        .unwrap();
    vm.enqueue_input(TimedInput {
        at_nanos: 0,
        key: KeyInput::Pressed(53),
    })
    .unwrap();
    vm.enqueue_pointer(0, PointerInput::Dragged(Point { x: -3, y: 7 }))
        .unwrap();
    vm.enqueue_pointer(RELEASE, PointerInput::Released(Point { x: 4, y: -8 }))
        .unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Quiescent);
    vm
}

#[test]
fn pointer_callbacks_preserve_mixed_input_order() {
    let mut vm = with_pending_pointer_release();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn pointer_callbacks_and_mixed_input_resume_in_a_fresh_process() {
    let mut vm = with_pending_pointer_release();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-pointer-{}-{nanos}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, image).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "pointer_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = result.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn midlet_wall_time_advances_with_pointer_input() {
    let mut vm = runtime();
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    vm.set_wall_clock_millis(1_700_000_000_000);
    vm.enqueue_pointer(WAKE, PointerInput::Pressed(Point { x: -8, y: 14 }))
        .unwrap();

    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = vm.checkpoint().unwrap();
        let mut restored = runtime();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
    }
    vm.drive(WAKE, 2_000).unwrap();
    assert_eq!(vm.session().wall_clock_millis(), Some(1_700_000_000_010));
    assert_eq!((field(&vm, b"pressX"), field(&vm, b"pressY")), (-8, 14));
}
