// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapProfile, MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 40;
const NORMAL_HEIGHT: i32 = 16;
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_CANVAS_MODE_TRANSFER";
const WAKE: u64 = 10_000_000;

fn runtime() -> MidletRuntime {
    runtime_with_resources(false, MidletHeapProfile::Legacy)
}

fn runtime_with_resources(
    include_resources: bool,
    heap_profile: MidletHeapProfile,
) -> MidletRuntime {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Canvas Mode Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Canvas Mode, , CanvasModeMidlet\n\n";
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    static RESOURCE_SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = if include_resources {
        &RESOURCE_SUITE
    } else {
        &SUITE
    }
    .get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: &[(&str, &[u8])] = &[
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "CanvasModeMidlet.class",
                include_bytes!("fixtures/compiled/CanvasModeMidlet.class"),
            ),
            (
                "CanvasModeView.class",
                include_bytes!("fixtures/compiled/CanvasModeView.class"),
            ),
        ];
        let resource_class = include_resources.then_some((
            "assets/ResourceMidlet.class",
            include_bytes!("fixtures/compiled/ResourceMidlet.class").as_slice(),
        ));
        for &(name, bytes) in entries.iter().chain(resource_class.iter()) {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    });
    MidletRuntime::new_from_package_with_heap_profile(
        suite,
        None,
        1,
        Surface::new(WIDTH, HEIGHT, 0xff00_0000).unwrap(),
        heap_profile,
    )
    .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let scheduler = vm.session().scheduler();
    match scheduler.instance_field(scheduler.current_canvas().unwrap(), name, b"I") {
        Some(Value::Int(value)) => value,
        _ => panic!("missing Canvas field {name:?}"),
    }
}

fn change_mode(vm: &mut MidletRuntime) {
    let scheduler = vm.session().scheduler();
    let canvas = scheduler.current_canvas().unwrap();
    let command = scheduler.visible_commands().next().unwrap();
    assert_eq!(String::from_utf16(command.short_label).unwrap(), "Toggle");
    vm.activate_command(canvas, command.handle).unwrap();
}

fn assert_frame(vm: &MidletRuntime, draws: i32, height: i32, bottom: u32) {
    assert_eq!(field(vm, b"changes"), draws);
    assert_eq!(field(vm, b"paints"), draws);
    assert_eq!(field(vm, b"heightSeen"), height);
    assert_eq!(field(vm, b"clipHeight"), height);
    assert_eq!(field(vm, b"badOrder"), 0);
    let pixels = vm.session().surface().pixels();
    assert_eq!(pixels[0], 0xff31_5579);
    assert_eq!(pixels[(height as usize - 1) * WIDTH as usize], 0xff92_714f);
    assert_eq!(*pixels.last().unwrap(), bottom);
    if height == NORMAL_HEIGHT {
        assert!(pixels[(height as usize * WIDTH as usize)..]
            .iter()
            .any(|pixel| *pixel != bottom));
    }
}

fn resume_and_exit_full_screen(vm: &mut MidletRuntime) {
    assert_eq!(field(vm, b"heightAfterCall"), HEIGHT as i32);
    assert_eq!(field(vm, b"heightSeen"), HEIGHT as i32);
    assert_eq!(field(vm, b"paints"), 1);
    vm.drive(WAKE, 2_000).unwrap();
    assert_frame(vm, 2, HEIGHT as i32, 0xff92_714f);
    change_mode(vm);
    vm.drive(WAKE, 2_000).unwrap();
    assert_eq!(field(vm, b"heightAfterCall"), NORMAL_HEIGHT);
    assert_frame(vm, 3, NORMAL_HEIGHT, 0xffff_ffff);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn canvas_mode_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    resume_and_exit_full_screen(&mut vm);
}

fn after_full_screen_request() -> MidletRuntime {
    let mut vm = runtime();
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_frame(&vm, 1, NORMAL_HEIGHT, 0xffff_ffff);
    change_mode(&mut vm);
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Quiescent);

    vm
}

#[test]
fn game_canvas_mode_resizes_and_clips_before_paint() {
    let mut vm = after_full_screen_request();
    resume_and_exit_full_screen(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn game_canvas_mode_resizes_and_clips_before_paint_across_processes() {
    let mut vm = after_full_screen_request();
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-canvas-mode-{}-{nanos}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "canvas_mode_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    let child = result.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    resume_and_exit_full_screen(&mut vm);
}

#[test]
fn package_resource_support_preserves_full_screen_state() {
    for profile in [
        MidletHeapProfile::Legacy,
        MidletHeapProfile::Expanded,
        MidletHeapProfile::Large,
    ] {
        let mut source = runtime_with_resources(true, profile);
        source.run(2_000).unwrap();
        source.request_start().unwrap();
        source.run(2_000).unwrap();
        change_mode(&mut source);
        assert_eq!(source.run(2_000).unwrap(), SchedulerRunStop::Quiescent);

        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = source.checkpoint().unwrap();
            let mut restored = runtime_with_resources(true, profile);
            restored.restore_checkpoint(&image).unwrap();
            assert_eq!(restored.checkpoint().unwrap(), image);
        }
        resume_and_exit_full_screen(&mut source);
    }
}
