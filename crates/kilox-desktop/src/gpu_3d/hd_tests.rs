// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, Instant};

use kilox::{
    execution::{last_runtime_error_detail, SchedulerRunStop, Value},
    session::{MidletLimits, MidletRuntime, PointerInput},
    surface::{Point, Surface},
};
use kilox_wgpu::WgpuRenderer3d;

use super::tests::renderer_at_scale;

const WIDTH: u32 = 240;
const HEIGHT: u32 = 320;
const POINTER: Point = Point { x: 64, y: 100 };

fn start(renderer: Option<WgpuRenderer3d>) -> MidletRuntime {
    let mut runtime = MidletRuntime::new_with_limits(
        include_bytes!("../../../../tests/fixtures/m3g-hd-screen.jar"),
        b"m3gprobe/HdScreenProof",
        Surface::new(WIDTH, HEIGHT, 0xff00_0000).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    if let Some(renderer) = renderer {
        runtime.set_renderer_3d(Box::new(renderer));
    }
    assert_eq!(runtime.run(2_000), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    drive(&mut runtime);
    assert!(field(&runtime, b"frames") > 0);
    runtime
}

fn drive(runtime: &mut MidletRuntime) {
    let result = runtime.drive(16_666_667, 50_000);
    assert!(
        matches!(
            result,
            Ok(SchedulerRunStop::Complete | SchedulerRunStop::Quiescent)
        ),
        "{result:?} ({:?})",
        last_runtime_error_detail()
    );
}

fn field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(value)) => value,
        other => panic!("guest static field {name:?}: {other:?}"),
    }
}

fn frame(runtime: &mut MidletRuntime) {
    let before = field(runtime, b"frames");
    let now = runtime.session().timeline().now_nanos();
    runtime
        .enqueue_pointer(now, PointerInput::Pressed(POINTER))
        .unwrap();
    runtime
        .enqueue_pointer(now, PointerInput::Released(POINTER))
        .unwrap();
    drive(runtime);
    assert_eq!(field(runtime, b"frames") - before, 1);
}

#[test]
fn hd_guest_keeps_canvas_viewport_pointer_and_ui_logical() {
    let Some(renderer) = renderer_at_scale(4) else {
        return;
    };
    let mut software = start(None);
    let mut hd = start(Some(renderer));
    for runtime in [&mut software, &mut hd] {
        frame(runtime);
        assert_eq!(field(runtime, b"logicalWidth"), WIDTH as i32);
        assert_eq!(field(runtime, b"viewportWidth"), 128);
        assert_eq!(field(runtime, b"viewportHeight"), 128);
        assert_eq!(field(runtime, b"pointerX"), POINTER.x);
        assert_eq!(field(runtime, b"pointerY"), POINTER.y);
        let surface = runtime.session().surface();
        assert_eq!(surface.dimensions(), (WIDTH, HEIGHT));
        let pixel = |x, y| surface.pixels()[y * WIDTH as usize + x];
        assert_eq!(pixel(15usize, 24usize), 0xff10_2030);
        assert_eq!(pixel(16, 24), 0xff30_50e0);
        assert_eq!(pixel(21, 29), 0xfff0_8020);
        assert_eq!(pixel(64, 100), 0xff80_e030);
        assert_eq!(pixel(144, 151), 0xff10_2030);
    }
    assert_eq!(
        field(&software, b"logicalHeight"),
        field(&hd, b"logicalHeight")
    );
    assert_eq!(software.session().surface(), hd.session().surface());
}

#[test]
#[ignore = "release-mode 3D timing on the selected adapter"]
fn hd_screen_frame_cost() {
    for (label, scale) in [("software", 1u32), ("GPU", 1), ("GPU", 2), ("GPU", 4)] {
        let renderer = if label == "GPU" {
            let Some(renderer) = renderer_at_scale(scale) else {
                return;
            };
            Some(renderer)
        } else {
            None
        };
        let mut runtime = start(renderer);
        for _ in 0..20 {
            frame(&mut runtime);
        }
        let mut samples = [Duration::ZERO; 120];
        for sample in &mut samples {
            let start = Instant::now();
            frame(&mut runtime);
            *sample = start.elapsed();
        }
        samples.sort_unstable();
        let mean = samples.iter().map(Duration::as_secs_f64).sum::<f64>() / samples.len() as f64;
        let bytes = u64::from(WIDTH * HEIGHT * scale * scale) * 8;
        eprintln!(
            "{label} {scale}x: {bytes} color+depth bytes; frame median {:.3} ms, p95 {:.3} ms, mean {:.3} ms",
            samples[60].as_secs_f64() * 1_000.0,
            samples[113].as_secs_f64() * 1_000.0,
            mean * 1_000.0,
        );
    }
}
