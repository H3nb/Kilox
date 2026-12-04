// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end guest Java test for Phase C1 JSR-184 M3G 1.1 immediate-mode rendering.

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;

const JAR: &[u8] = include_bytes!("fixtures/m3g-immediate.jar");
const CLASS: &[u8] = b"m3gprobe/M3gImmediateProof";

fn static_int(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = runtime.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

fn runtime() -> MidletRuntime {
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
    runtime
}

#[test]
fn guest_m3g_immediate_mode_renders_lit_textured_and_depth_occluded_quads() {
    let mut runtime = runtime();
    assert_eq!(runtime.run(50_000), Ok(SchedulerRunStop::Complete));
    assert_rendered(&runtime);
}

#[test]
fn guest_m3g_bound_pass_survives_scheduler_slices() {
    let mut runtime = runtime();
    #[cfg(feature = "legacy-checkpoint")]
    let mut observed_bound_slice = false;
    let mut observed_budget_slice = false;
    for _ in 0..4_000 {
        match runtime.run(31).unwrap() {
            SchedulerRunStop::BudgetExhausted => {
                observed_budget_slice = true;
                #[cfg(feature = "legacy-checkpoint")]
                if !observed_bound_slice {
                    observed_bound_slice = matches!(
                        runtime.session().scheduler().checkpoint(),
                        Err(CheckpointError::UnsupportedWhileActive)
                    );
                }
            }
            SchedulerRunStop::Complete => {
                #[cfg(feature = "legacy-checkpoint")]
                assert!(observed_bound_slice);
                #[cfg(feature = "legacy-checkpoint")]
                assert!(runtime.session().scheduler().checkpoint().is_ok());
                assert!(observed_budget_slice);
                assert_rendered(&runtime);
                return;
            }
            other => panic!("unexpected scheduler stop {other:?}"),
        }
    }
    panic!("fixture did not complete within the slice limit");
}

fn assert_rendered(runtime: &MidletRuntime) {
    assert_eq!(static_int(runtime, b"propsOk"), 42);
    assert_eq!(static_int(runtime, b"transformOk"), 42);
    assert_eq!(static_int(runtime, b"image2dTargetOk"), 42);
    assert_eq!(static_int(runtime, b"viewportOk"), 42);

    let img_handle = runtime
        .session()
        .scheduler()
        .static_object_field(b"rendered", b"Ljavax/microedition/lcdui/Image;")
        .expect("rendered image field");
    let surface = runtime
        .session()
        .scheduler()
        .image(img_handle)
        .unwrap()
        .surface();
    assert_eq!(surface.dimensions(), (64, 64));

    let px = |x: usize, y: usize| surface.pixels()[y * 64 + x];
    // Corner stays background clear color (0xff102030).
    assert_eq!(px(0, 0), 0xff10_2030);
    // Center shows lit, red-textured near quad (0xfff01414) occluding the far green quad.
    assert_eq!(px(32, 32), 0xfff0_1414);
    // Mid-left outside near quad shows far green quad (0xff20c830).
    assert_eq!(px(12, 32), 0xff20_c830);

    let scheduler = runtime.session().scheduler();
    for (field, color) in [
        (b"afterSet".as_slice(), 0xff14_f014),
        (b"afterTarget", 0xff14_14f0),
        // s=0.8, r=1, q=1+r. Projected s=0.4 lies in the first texel.
        (b"projectiveTexture", 0xffff_0000),
    ] {
        let handle = scheduler
            .static_object_field(field, b"Ljavax/microedition/lcdui/Image;")
            .unwrap();
        assert_eq!(
            scheduler.image(handle).unwrap().surface().pixels()[32 * 64 + 32],
            color
        );
    }

    let clipped = runtime
        .session()
        .scheduler()
        .static_object_field(b"clipped", b"Ljavax/microedition/lcdui/Image;")
        .expect("clipped image field");
    let surface = runtime
        .session()
        .scheduler()
        .image(clipped)
        .unwrap()
        .surface();
    let px = |x: usize, y: usize| surface.pixels()[y * 32 + x];
    assert_eq!(px(8, 8), 0xff00_0044);
    assert_eq!(px(9, 8), 0xff00_5500);
    assert_eq!(px(11, 10), 0xff66_0000);
    assert_eq!(px(13, 10), 0xff00_5500);
    assert_eq!(px(19, 10), 0xff00_0044);
}
