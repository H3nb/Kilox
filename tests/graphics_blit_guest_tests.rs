// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{ExecutionError, IntMachine, IntProgram, SchedulerRunStop, Step, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("fixtures/graphics-blit-45_3.jar");
const CANVAS_JAR: &[u8] = include_bytes!("fixtures/graphics-blit-canvas-45_3.jar");
const BLUE: u32 = 0xff00_00ff;
const BLEND: u32 = 0xff80_007f;

fn first_pixels() -> [u32; 20] {
    [
        BLUE,
        BLEND,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        0xffff_ffff,
        BLEND,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
        BLUE,
    ]
}

fn final_pixels(screen: bool) -> [u32; 20] {
    let mut pixels = first_pixels();
    if screen {
        pixels[12..15].copy_from_slice(&[0xffab_cdef, 0xffff_0000, 0xff00_ff00]);
        pixels[16..20].copy_from_slice(&[0xff12_3456, BLEND, 0xffff_0000, 0xff00_ff00]);
    } else {
        pixels[13..15].copy_from_slice(&[0xffab_cdef, 0xffff_0000]);
        pixels[17..20].copy_from_slice(&[0xff12_3456, BLEND, 0xffff_0000]);
    }
    pixels
}

fn prepare_from(jar: &[u8], entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(jar, b"GraphicsBlitProof", entry, b"()I")
            .unwrap(),
    )
}
fn prepare(entry: &[u8]) -> IntMachine {
    prepare_from(JAR, entry)
}

fn pixels(vm: &IntMachine) -> &[u32] {
    let Some(Value::Object(id)) = vm.static_field(b"image", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("image");
    };
    vm.image(id).unwrap().surface().pixels()
}

#[test]
fn mixed_blits_preserve_alpha_mapping_signed_layout_and_original_overlap_source() {
    let mut vm = prepare(b"run");
    assert_eq!(vm.run(10_000), Some(42));
    assert_eq!(pixels(&vm), final_pixels(false));
    let Some(Value::Object(source)) =
        vm.static_field(b"source", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("source");
    };
    assert_eq!(
        vm.image(source).unwrap().surface().pixels(),
        &[0x80ff_0000, 0x0000_ff00, BLUE, 0xffff_ffff]
    );
    let Some(Value::Object(array)) = vm.static_field(b"rgb", b"[I") else {
        panic!("rgb");
    };
    assert_eq!(
        vm.int_array(array).unwrap(),
        &[
            0xff123456u32 as i32,
            0x80ff0000u32 as i32,
            0x0000ff00,
            0xffabcdefu32 as i32
        ]
    );
}

#[test]
fn draw_region_admits_all_eight_transform_values_without_changing_source_order() {
    let mut vm = prepare(b"transforms");
    assert_eq!(vm.run(10_000), Some(42));
    let Some(Value::Object(results)) = vm.static_field(b"results", b"[I") else {
        panic!("results");
    };
    let expected = [
        [1, 2, 0, 3, 4, 0, 5, 6, 0],
        [5, 6, 0, 3, 4, 0, 1, 2, 0],
        [2, 1, 0, 4, 3, 0, 6, 5, 0],
        [6, 5, 0, 4, 3, 0, 2, 1, 0],
        [1, 3, 5, 2, 4, 6, 0, 0, 0],
        [5, 3, 1, 6, 4, 2, 0, 0, 0],
        [2, 4, 6, 1, 3, 5, 0, 0, 0],
        [6, 4, 2, 5, 3, 1, 0, 0, 0],
    ];
    for (&actual, expected) in vm
        .int_array(results)
        .unwrap()
        .as_chunks::<9>()
        .0
        .iter()
        .zip(expected)
    {
        assert_eq!(
            actual,
            expected.map(|v| if v == 0 {
                -1
            } else {
                (0xff000000u32 | v) as i32
            })
        );
    }
}

#[test]
fn invalid_blits_are_atomic_even_under_empty_clip_and_null_precedes_empty_geometry() {
    let mut vm = prepare(b"failures");
    assert_eq!(vm.run(10_000), Some(12));
    assert_eq!(pixels(&vm), &[0xffff_ffff; 20]);
    let mut nulls = prepare(b"nullReceivers");
    assert_eq!(nulls.run(1_000), Some(4));
}

fn changed_boolean() -> Vec<u8> {
    let archive = PackageArchive::open(JAR).unwrap();
    let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
    for name in archive.names() {
        let mut bytes = archive.read(name).unwrap().unwrap().into_owned();
        let class = parse_class(&bytes).unwrap();
        let code = class
            .methods
            .iter()
            .find(|m| class.utf8_bytes(m.name_index) == Some(b"badBoolean"))
            .unwrap()
            .code
            .as_ref()
            .unwrap()
            .instructions;
        let call = code.iter().rposition(|b| *b == 0xb6).unwrap();
        assert_eq!(code[call - 1], 0x03);
        let offset = code.as_ptr() as usize - bytes.as_ptr() as usize;
        bytes[offset + call - 1] = 0x05;
        let (entry, config) = writer.new_file(name).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(&bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    writer.finish().unwrap()
}

#[test]
fn noncanonical_boolean_fails_without_mutating_the_instruction_and_self_draw_succeeds() {
    let mut self_draw = prepare(b"selfImage");
    assert_eq!(self_draw.run(1_000), Some(0));

    let mut vm = prepare_from(&changed_boolean(), b"badBoolean");
    for _ in 0..1_000 {
        let frames = vm.frames().to_vec();
        let count = vm.object_count();
        if let Step::Failed(error) = vm.step() {
            assert_eq!(error, ExecutionError::UnsupportedClassOperation);
            assert_eq!(vm.frames(), frames);
            assert_eq!(vm.object_count(), count);
            assert_eq!(pixels(&vm), &[0xffff_ffff; 4]);
            break;
        }
    }
    assert_eq!(
        vm.failure(),
        Some(ExecutionError::UnsupportedClassOperation)
    );
}

#[test]
fn retained_image_and_source_references_resume_blits_from_an_active_checkpoint() {
    let mut source = prepare(b"run");
    for _ in 0..10_000 {
        if source
            .frame_method_signature(source.frames().len() - 1)
            .is_some_and(|(name, _)| name == b"finish")
        {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(
        source
            .frame_method_signature(source.frames().len() - 1)
            .unwrap()
            .0,
        b"finish"
    );
    assert_eq!(pixels(&source), first_pixels());
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = prepare(b"run");
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source.fork_detached();
    assert_eq!(source.run(10_000), Some(42));
    assert_eq!(restored.run(10_000), Some(42));
    assert_eq!(pixels(&restored), final_pixels(false));
    assert_eq!(pixels(&source), pixels(&restored));
}

fn open() -> MidletRuntime {
    MidletRuntime::new(
        CANVAS_JAR,
        b"GraphicsBlitMidlet",
        Surface::new(5, 4, 0xff000000).unwrap(),
    )
    .unwrap()
}
fn result(vm: &MidletRuntime) -> i32 {
    let scheduler = vm.session().scheduler();
    let Some(Value::Int(value)) =
        scheduler.instance_field(scheduler.current_canvas().unwrap(), b"result", b"I")
    else {
        panic!("result");
    };
    value
}
fn started() -> MidletRuntime {
    let mut vm = open();
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(result(&vm), 1);
    assert_eq!(vm.session().surface().pixels(), first_pixels());
    vm
}
fn finish(vm: &mut MidletRuntime) {
    vm.drive(10, 10_000).unwrap();
    assert_eq!(result(vm), 42);
    assert_eq!(vm.session().surface().pixels(), final_pixels(true));
}

#[test]
fn screen_restore_enforces_copy_prohibition_and_expired_leases_before_argument_validation() {
    let mut source = started();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = open();
        restored.pause();
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = {
        let mut vm = started();
        vm.pause();
        vm
    };
    assert_eq!(restored.drive(10, 1_000).unwrap(), SchedulerRunStop::Paused);
    assert_eq!(restored.session().surface().pixels(), first_pixels());
    restored.resume();
    finish(&mut source);
    finish(&mut restored);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
    #[cfg(feature = "legacy-checkpoint")]
    let completed = source.checkpoint().unwrap();
    for key in [1, 2, 3, 4] {
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let mut target = open();
            target.restore_checkpoint(&completed).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = {
            let mut vm = started();
            finish(&mut vm);
            vm
        };
        target
            .enqueue_input(TimedInput {
                at_nanos: 10,
                key: KeyInput::Pressed(key),
            })
            .unwrap();
        assert_eq!(target.run(1_000).unwrap(), SchedulerRunStop::Complete);
        assert_eq!(result(&target), 42);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn graphics_blit_process_probe() {
    let Some(mode) = std::env::var_os("J2ME_GRAPHICS_BLIT_PROCESS_MODE") else {
        return;
    };
    let path =
        std::path::PathBuf::from(std::env::var_os("J2ME_GRAPHICS_BLIT_PROCESS_IMAGE").unwrap());
    let expected = path.with_extension("expected");
    let pid = path.with_extension("pid");
    let mut vm = if mode == "produce" {
        let vm = started();
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(&pid, std::process::id().to_string()).unwrap();
        vm
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(pid).unwrap(),
            std::process::id().to_string()
        );
        let mut vm = open();
        vm.restore_checkpoint(&std::fs::read(path).unwrap())
            .unwrap();
        vm
    };
    finish(&mut vm);
    let image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(expected, image).unwrap();
    } else {
        assert_eq!(image, std::fs::read(expected).unwrap());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn fresh_process_restore_continues_blits_to_identical_pixels_and_session_bytes() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-graphics-blit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("paint.image");
    for mode in ["produce", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "graphics_blit_process_probe", "--nocapture"])
            .env("J2ME_GRAPHICS_BLIT_PROCESS_MODE", mode)
            .env("J2ME_GRAPHICS_BLIT_PROCESS_IMAGE", &path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for file in [
        path.with_extension("expected"),
        path.with_extension("pid"),
        path,
    ] {
        std::fs::remove_file(file).unwrap();
    }
    std::fs::remove_dir(directory).unwrap();
}
