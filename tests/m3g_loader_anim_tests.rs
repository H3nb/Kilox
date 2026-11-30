// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end guest Java test for Phase C3 (zlib .m3g binary Loader) & Phase C4
//! (KeyframeSequence/AnimationTrack/AnimationController, SkinnedMesh, MorphingMesh, Sprite3D, Group.pick).

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/m3g-loader-anim.jar");
const CLASS: &[u8] = b"m3gprobe/M3gLoaderAnimProof";

fn static_int(runtime: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = runtime.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

#[test]
fn compressed_m3g_load_collects_dead_arrays_before_inflating() {
    let mut limits = MidletLimits::from(MidletHeapProfile::Large);
    limits.heap.array_bytes = 2048;
    let mut vm = MidletRuntime::new_with_limits(
        JAR,
        b"m3gprobe/M3gArrayPressureProbe",
        Surface::new(1, 1, 0xff00_0000).unwrap(),
        limits,
    )
    .unwrap();
    assert_eq!(vm.run(500), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    assert_eq!(vm.run(50_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(static_int(&vm, b"loaded"), 42);
}

#[test]
fn guest_m3g_loader_zlib_animation_picking_skinning_morphing_and_sprite3d_work() {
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
    let mut stop = Ok(SchedulerRunStop::BudgetExhausted);
    for _ in 0..20 {
        stop = runtime.run(200_000);
        if stop != Ok(SchedulerRunStop::BudgetExhausted) {
            break;
        }
    }
    assert_eq!(stop, Ok(SchedulerRunStop::Complete));

    assert_eq!(static_int(&runtime, b"loaderOk"), 42);
    assert_eq!(static_int(&runtime, b"framingOk"), 42);
    assert_eq!(static_int(&runtime, b"pngFormatOk"), 42);
    assert_eq!(static_int(&runtime, b"pickOk"), 42);
    assert_eq!(static_int(&runtime, b"skinnedMorphSpriteOk"), 42);

    // Verify loaded + animated .m3g scene rendered red quad at center (32, 32).
    let loaded_handle = runtime
        .session()
        .scheduler()
        .static_object_field(b"loadedImage", b"Ljavax/microedition/lcdui/Image;")
        .expect("loadedImage field");
    let loaded = runtime
        .session()
        .scheduler()
        .image(loaded_handle)
        .unwrap()
        .surface();
    let lpx = |x: usize, y: usize| loaded.pixels()[y * 64 + x];
    assert_eq!(lpx(0, 0), 0xff10_2030);
    assert_eq!(lpx(32, 32), 0xffe6_1e1e);

    // Verify SkinnedMesh (green center), MorphingMesh (blue left), and Sprite3D (yellow right).
    let adv_handle = runtime
        .session()
        .scheduler()
        .static_object_field(b"advancedImage", b"Ljavax/microedition/lcdui/Image;")
        .expect("advancedImage field");
    let adv = runtime
        .session()
        .scheduler()
        .image(adv_handle)
        .unwrap()
        .surface();
    let apx = |x: usize, y: usize| adv.pixels()[y * 64 + x];
    assert_eq!(apx(0, 0), 0xff10_2030);
    assert_eq!(apx(32, 32), 0xff20_d040); // SkinnedMesh shifted to center by bone!
    assert_eq!(apx(10, 32), 0xff30_60f0); // MorphingMesh at left!
    assert_eq!(apx(54, 32), 0xfffa_dc14); // Sprite3D billboard at right!
}
