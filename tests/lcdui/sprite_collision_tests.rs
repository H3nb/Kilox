// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step};

const JAR: &[u8] = include_bytes!("../fixtures/sprite-collision-45_3.jar");

fn prepare() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            JAR,
            b"SpriteCollisionProof",
            b"run",
            b"()I",
            &kilox::midp_classlib_bundles(),
        )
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
    assert_eq!(vm.run(20_000), Some(42));
}

#[test]
fn sprite_collision_completes_after_the_guest_checks() {
    let mut vm = prepare();
    advance_to_finish(&mut vm);
    assert_eq!(vm.run(20_000), Some(42));
}
