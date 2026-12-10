// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end guest Java test for Phase C2 JSR-184 M3G 1.1 retained scene graph (`World`, `Group`, `Mesh`).

use kilox::execution::midp::*;
use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/m3g-world.jar");
const CLASS: &[u8] = b"m3gprobe/M3gWorldProof";

fn static_int(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = runtime.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

fn run_world_fixture() -> MidletRuntime {
    let limits = MidletLimits {
        heap: MidletHeapLimits::from(MidletHeapProfile::Large),
        ..Default::default()
    };

    let mut runtime = MidletRuntime::new_with_limits(
        JAR,
        CLASS,
        Surface::new(64, 64, 0xff00_0000).unwrap(),
        limits,
    )
    .unwrap();

    assert_eq!(runtime.run(500), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    for _ in 0..8 {
        match runtime.run(65_536).unwrap() {
            SchedulerRunStop::Complete => return runtime,
            SchedulerRunStop::BudgetExhausted => {}
            stop => panic!("fixture stopped at {stop:?}"),
        }
    }
    panic!("fixture did not finish within the instruction budget");
}

fn rendered_image<'a>(runtime: &'a MidletRuntime, field: &[u8]) -> &'a Surface {
    let scheduler = runtime.session().scheduler();
    let handle = scheduler
        .static_object_field(field, b"Ljavax/microedition/lcdui/Image;")
        .expect("rendered image field");
    let surface = scheduler.image(handle).unwrap().surface();
    assert_eq!(surface.dimensions(), (64, 64));
    surface
}

#[test]
fn guest_m3g_world_renders_hierarchy_lights_submeshes_and_respects_visibility() {
    let runtime = run_world_fixture();
    assert_eq!(static_int(&runtime, b"sceneGraphOk"), 42);

    for field in [b"worldImage".as_slice(), b"nodeImage".as_slice()] {
        let surface = rendered_image(&runtime, field);
        let px = |x: usize, y: usize| surface.pixels()[y * 64 + x];
        // Background clear color at corner.
        assert_eq!(px(0, 0), 0xff10_2030, "corner mismatch for {field:?}");
        // Lit red near submesh at center (hidden blue mesh did NOT draw).
        assert_eq!(px(32, 32), 0xfff0_1414, "center mismatch for {field:?}");
        // Far green submesh visible outside the near submesh.
        assert_eq!(px(12, 32), 0xff20_c830, "mid-left mismatch for {field:?}");
    }
}

#[test]
fn guest_m3g_draws_opaque_objects_before_blended_objects_in_each_layer() {
    let runtime = run_world_fixture();
    let order = rendered_image(&runtime, b"drawOrderImage").pixels();
    assert_eq!(order[32 * 64 + 16], 0xff80_007f);
    assert_eq!(order[32 * 64 + 48], 0xff00_ff00);
}

#[test]
fn guest_m3g_applies_camera_scope_to_each_mesh_without_inheriting_the_group_scope() {
    let runtime = run_world_fixture();
    let scoped = rendered_image(&runtime, b"scopedImage").pixels();
    assert_eq!(scoped[32 * 64 + 40], 0xffff_0000);
    assert_eq!(scoped[32 * 64 + 24], 0xffff_0000);
}

#[test]
fn guest_m3g_depth_only_clear_preserves_color_even_with_a_background_image() {
    let runtime = run_world_fixture();
    let depth_only = rendered_image(&runtime, b"depthOnlyImage").pixels();
    assert_eq!(depth_only[0], 0xffff_0000);
    assert_eq!(depth_only[32 * 64 + 32], 0xff00_ff00);
}

#[test]
fn guest_m3g_sprites_clip_and_flip_non_power_of_two_images_at_the_correct_size() {
    let runtime = run_world_fixture();
    let sprites = rendered_image(&runtime, b"spritesImage").pixels();
    let row = |y: usize, start: usize, end: usize| &sprites[y * 64 + start..y * 64 + end];
    assert_eq!(
        row(31, 13, 18),
        [
            0xff00_0000,
            0xff00_00ff,
            0xff00_ff00,
            0xffff_0000,
            0xff00_0000
        ]
    );
    assert_eq!(
        row(31, 46, 51),
        [
            0xff00_0000,
            0xffff_ff00,
            0xff00_ffff,
            0xffff_00ff,
            0xff00_0000
        ]
    );
    assert_eq!(row(30, 13, 18), [0xff00_0000; 5]);
    assert_eq!(row(33, 46, 51), [0xff00_0000; 5]);

    assert_eq!(sprites[7 * 64 + 24], 0xff00_0000);
    assert_eq!(sprites[8 * 64 + 24], 0xffff_0000);
    assert_eq!(sprites[23 * 64 + 39], 0xffff_00ff);
    assert_eq!(sprites[16 * 64 + 32], 0xffff_ffff);
}
