// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end guest Java test for Phase C2 JSR-184 M3G 1.1 retained scene graph (`World`, `Group`, `Mesh`).

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/m3g-world.jar");
const CLASS: &[u8] = b"m3gprobe/M3gWorldProof";

fn static_int(runtime: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = runtime.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

#[test]
fn guest_m3g_world_renders_hierarchy_lights_submeshes_and_respects_visibility() {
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
    assert_eq!(runtime.run(100_000), Ok(SchedulerRunStop::Complete));

    assert_eq!(static_int(&runtime, b"sceneGraphOk"), 42);

    for field in [b"worldImage".as_slice(), b"nodeImage".as_slice()] {
        let img_handle = runtime
            .session()
            .scheduler()
            .static_object_field(field, b"Ljavax/microedition/lcdui/Image;")
            .expect("rendered image field");
        let surface = runtime
            .session()
            .scheduler()
            .image(img_handle)
            .unwrap()
            .surface();
        assert_eq!(surface.dimensions(), (64, 64));

        let px = |x: usize, y: usize| surface.pixels()[y * 64 + x];
        // Background clear color at corner.
        assert_eq!(px(0, 0), 0xff10_2030, "corner mismatch for {field:?}");
        // Lit red near submesh at center (hidden blue mesh did NOT draw).
        assert_eq!(px(32, 32), 0xfff0_1414, "center mismatch for {field:?}");
        // Far green submesh visible outside the near submesh.
        assert_eq!(px(12, 32), 0xff20_c830, "mid-left mismatch for {field:?}");
    }
}
