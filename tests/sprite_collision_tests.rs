// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step};

const JAR: &[u8] = include_bytes!("fixtures/sprite-collision-45_3.jar");

fn prepare() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"SpriteCollisionProof", b"run", b"()I")
            .unwrap(),
    )
}

fn advance_to_finish(vm: &mut IntMachine) {
    for _ in 0..20_000 {
        if (0..vm.frames().len()).any(|index| {
            vm.frame_method_signature(index)
                .is_some_and(|(name, _)| name == b"finish")
        }) {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("SpriteCollisionProof.finish was not reached");
}

#[test]
fn sprite_collision_guest_checks_bounds_pixels_transforms_and_alpha() {
    let mut vm = prepare();
    #[cfg(feature = "legacy-checkpoint")]
    {
        let checkpoint = vm.checkpoint().unwrap();
        assert_eq!(
            u16::from_be_bytes(checkpoint[10..12].try_into().unwrap()),
            36
        );
    }
    assert_eq!(vm.run(20_000), Some(42));
}

#[test]
fn sprite_collision_completes_after_the_guest_checks() {
    let mut vm = prepare();
    advance_to_finish(&mut vm);
    assert_eq!(vm.run(20_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn sprite_collision_state_restores_in_a_fresh_process() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-sprite-collision-{}-{}",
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
            .args(["--exact", "sprite_collision_process_probe", "--nocapture"])
            .env("J2ME_SPRITE_COLLISION_PROCESS_MODE", mode)
            .env("J2ME_SPRITE_COLLISION_PROCESS_IMAGE", &path)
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
fn sprite_collision_process_probe() {
    let Some(mode) = std::env::var_os("J2ME_SPRITE_COLLISION_PROCESS_MODE") else {
        return;
    };
    let path =
        std::path::PathBuf::from(std::env::var_os("J2ME_SPRITE_COLLISION_PROCESS_IMAGE").unwrap());
    let expected = path.with_extension("expected");
    let pid = path.with_extension("pid");
    let mut vm = if mode == "produce" {
        let mut vm = prepare();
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
        let mut vm = prepare();
        vm.restore_checkpoint(&std::fs::read(path).unwrap())
            .unwrap();
        vm
    };
    let checkpoint = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(&expected, &checkpoint).unwrap();
    } else {
        assert_eq!(checkpoint, std::fs::read(&expected).unwrap());
    }
    assert_eq!(vm.run(20_000), Some(42));
}
