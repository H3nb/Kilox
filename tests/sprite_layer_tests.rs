// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};

const JAR: &[u8] = include_bytes!("fixtures/sprite-layer-45_3.jar");
const WHITE: u32 = 0xffff_ffff;

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"SpriteLayerProof", entry, b"()I").unwrap(),
    )
}

fn target_pixels(vm: &IntMachine) -> &[u32] {
    let Some(Value::Object(id)) = vm.static_field(b"target", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("target image");
    };
    vm.image(id).unwrap().surface().pixels()
}

fn expected_pixels() -> [u32; 42] {
    let mut pixels = [WHITE; 42];
    pixels[2..4].copy_from_slice(&[0xffff_0000, 0xff04_0404]);
    pixels[9..11].copy_from_slice(&[0xff00_ff00, 0xff05_0505]);
    pixels[16..18].copy_from_slice(&[0xff00_00ff, 0xff06_0606]);
    pixels
}

fn advance_to_finish(vm: &mut IntMachine) {
    for _ in 0..10_000 {
        if !vm.frames().is_empty()
            && vm
                .frame_method_signature(vm.frames().len() - 1)
                .is_some_and(|(name, _)| name == b"finish")
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("SpriteLayerProof.finish was not reached");
}

#[test]
fn sprite_frame_visibility_position_transform_and_paint_follow_layer_contracts() {
    let mut vm = prepare(b"run");
    advance_to_finish(&mut vm);
    assert_eq!(vm.run(10_000), Some(42));
    assert_eq!(target_pixels(&vm), expected_pixels());

    let Some(Value::Object(source)) =
        vm.static_field(b"source", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("source image");
    };
    assert_eq!(
        vm.image(source).unwrap().surface().pixels(),
        &[
            0xff010101, 0xff020202, 0xff030303, 0xff040404, 0xff050505, 0xff060606, 0xffffff00,
            0xff00ffff, 0xffff00ff, 0xffff0000, 0xff00ff00, 0xff0000ff,
        ]
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn sprite_and_sprite_array_state_resume_in_a_fresh_process() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-sprite-layer-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("sprite.image");
    for mode in ["produce", "restore"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "sprite_layer_process_probe", "--nocapture"])
            .env("J2ME_SPRITE_LAYER_PROCESS_MODE", mode)
            .env("J2ME_SPRITE_LAYER_PROCESS_IMAGE", &path)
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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn sprite_layer_process_probe() {
    let Some(mode) = std::env::var_os("J2ME_SPRITE_LAYER_PROCESS_MODE") else {
        return;
    };
    let path =
        std::path::PathBuf::from(std::env::var_os("J2ME_SPRITE_LAYER_PROCESS_IMAGE").unwrap());
    let expected = path.with_extension("expected");
    let pid = path.with_extension("pid");
    let mut vm = if mode == "produce" {
        let mut vm = prepare(b"run");
        advance_to_finish(&mut vm);
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(&pid, std::process::id().to_string()).unwrap();
        vm
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(pid).unwrap(),
            std::process::id().to_string()
        );
        let mut vm = prepare(b"run");
        vm.restore_checkpoint(&std::fs::read(path).unwrap())
            .unwrap();
        vm
    };
    let image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(&expected, &image).unwrap();
    } else {
        assert_eq!(image, std::fs::read(&expected).unwrap());
    }
    assert_eq!(vm.run(10_000), Some(42));
    assert_eq!(target_pixels(&vm), expected_pixels());
}
