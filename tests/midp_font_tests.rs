// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerStep, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_MIDP_FONT_TRANSFER";
const SCREEN_INK: u32 = 0xff24_68ac;
const IMAGE_INK: u32 = 0xff12_3456;

fn runtime() -> MidletRuntime {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Font Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Font, , FontMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "FontMidlet.class",
                include_bytes!("fixtures/compiled/FontMidlet.class"),
            ),
            (
                "FontCanvas.class",
                include_bytes!("fixtures/compiled/FontCanvas.class"),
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
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(48, 40, 0xff01_0203).unwrap())
        .unwrap()
}

fn stage(vm: &MidletRuntime) -> Value {
    vm.session()
        .scheduler()
        .static_field(b"stage", b"I")
        .unwrap()
}

fn image_ink(vm: &MidletRuntime) {
    let scheduler = vm.session().scheduler();
    let badge = scheduler
        .static_object_field(b"badge", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    let pixels = scheduler.image(badge).unwrap().surface().pixels();
    let underline = &pixels[13 * 32..14 * 32];
    assert_eq!(&underline[4..16], &[IMAGE_INK; 12]);
    assert_ne!(underline[3], IMAGE_INK);
    assert_ne!(underline[16], IMAGE_INK);
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(stage(vm), Value::Int(2));
    assert!(!vm.session().surface().pixels().contains(&SCREEN_INK));
    image_ink(vm);
    vm.run(512).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(stage(vm), Value::Int(3));
    let pixels = vm.session().surface().pixels();
    assert_eq!(&pixels[18 * 48 + 10..18 * 48 + 28], &[SCREEN_INK; 18]);
    assert_eq!(&pixels[34 * 48 + 29..34 * 48 + 38], &[SCREEN_INK; 9]);
    assert_ne!(pixels[18 * 48 + 28], SCREEN_INK);
    assert_ne!(pixels[34 * 48 + 28], SCREEN_INK);
    vm.request_pause().unwrap();
    vm.run(512).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(stage(vm), Value::Int(4));
    image_ink(vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn font_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let checkpoint = fs::read(&path).unwrap();
    let expected = fs::read(path.with_extension("final")).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), checkpoint);
    finish(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), expected);
}

fn with_selected_fonts_after_collection() -> MidletRuntime {
    let mut vm = runtime();
    vm.run(128).unwrap();
    vm.request_start().unwrap();
    let mut collected = false;
    for _ in 0..2048 {
        if stage(&vm) == Value::Int(2) {
            break;
        }
        collected |= matches!(vm.step().unwrap(), SchedulerStep::GarbageCollected { .. });
    }
    assert!(collected);
    assert_eq!(stage(&vm), Value::Int(2));
    vm
}

#[test]
fn selected_fonts_survive_gc_and_draw_on_screen_and_image() {
    let mut vm = with_selected_fonts_after_collection();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn selected_fonts_survive_gc_and_restore_screen_and_image_drawing() {
    let mut vm = with_selected_fonts_after_collection();
    let checkpoint = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-font-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, checkpoint).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "font_restore_worker", "--nocapture"])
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
