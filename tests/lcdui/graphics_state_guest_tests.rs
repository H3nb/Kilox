// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, Step, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/graphics-state-45_3.jar");
const CANVAS_JAR: &[u8] = include_bytes!("../fixtures/graphics-state-canvas-45_3.jar");

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            JAR,
            b"GraphicsStateProof",
            entry,
            b"()I",
            &super::midp_fixture_bundles(),
        )
        .unwrap(),
    )
}

fn image_pixels(vm: &IntMachine) -> &[u32] {
    let Some(Value::Object(image)) = vm.static_field(b"image", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("image");
    };
    vm.image(image).unwrap().surface().pixels()
}

fn expected_pixels(canvas: bool) -> [u32; 12] {
    let mut pixels = [if canvas { 0xff00_0000 } else { 0xffff_ffff }; 12];
    for index in [1, 2, 5, 6] {
        pixels[index] = 0xff0a_141e;
    }
    if !canvas {
        pixels[11] = 0xff4d_4d4d;
    }
    pixels
}

#[test]
fn guest_state_queries_color_errors_and_clipping_produce_exact_image_pixels() {
    let mut vm = prepare(b"run");
    assert_eq!(vm.run(10_000), Some(42));
    assert_eq!(image_pixels(&vm), expected_pixels(false));
    let mut nulls = prepare(b"nullFailures");
    assert_eq!(nulls.run(1_000), Some(3));
    let mut gray = prepare(b"unsupportedGray");
    assert_eq!(gray.run(1_000), Some(0));
}

#[test]
fn guest_strokes_keep_the_dot_phase_at_the_clip_and_draw_rounded_outlines() {
    let mut vm = prepare(b"strokeOutline");
    assert_eq!(vm.run(1_000), Some(42));
    let black = 0xff00_0000;
    let mut expected = [0xffff_ffff; 54];
    for x in [2, 4, 6] {
        expected[x] = black;
    }
    for x in 2..=6 {
        expected[9 + x] = black;
        expected[45 + x] = black;
    }
    for y in 2..=4 {
        expected[9 * y + 1] = black;
        expected[9 * y + 7] = black;
    }
    assert_eq!(image_pixels(&vm), expected);
}

#[test]
fn state_queries_observe_retained_color_translation_and_clip() {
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
    assert_eq!(image_pixels(&source), &[0xffff_ffff; 12]);
    let mut restored = source.fork_detached();
    assert_eq!(source.run(10_000), Some(42));
    assert_eq!(restored.run(10_000), Some(42));
    assert_eq!(image_pixels(&restored), expected_pixels(false));
    assert_eq!(image_pixels(&restored), image_pixels(&source));
}

fn open_canvas() -> MidletRuntime {
    MidletRuntime::new(
        CANVAS_JAR,
        b"GraphicsStateMidlet",
        Surface::new(4, 3, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn started_canvas() -> MidletRuntime {
    let mut vm = open_canvas();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(canvas_result(&vm), 42);
    assert_eq!(vm.session().surface().pixels(), &[0xff00_0000; 12]);
    vm
}

fn canvas_result(vm: &MidletRuntime) -> i32 {
    let scheduler = vm.session().scheduler();
    let Some(Value::Int(value)) =
        scheduler.instance_field(scheduler.current_canvas().unwrap(), b"result", b"I")
    else {
        panic!("Canvas result");
    };
    value
}

fn finish_canvas(vm: &mut MidletRuntime) {
    vm.drive(10, 10_000).unwrap();
    assert_eq!(canvas_result(vm), 42);
    assert_eq!(vm.session().surface().pixels(), expected_pixels(true));
}

#[test]
fn active_paint_state_retains_values_and_expired_access_fails() {
    let mut source = started_canvas();
    let mut restored = {
        let mut vm = started_canvas();
        vm.pause();
        vm
    };
    assert!(restored.session().is_paused());
    restored.resume();
    finish_canvas(&mut source);
    finish_canvas(&mut restored);
    for key in [KeyInput::Pressed(1), KeyInput::Released(1)] {
        let mut target = {
            let mut vm = started_canvas();
            finish_canvas(&mut vm);
            vm
        };
        target
            .enqueue_input(TimedInput { at_nanos: 10, key })
            .unwrap();
        assert_eq!(target.run(1_000).unwrap(), SchedulerRunStop::Complete);
        assert_eq!(target.session().surface().pixels(), expected_pixels(true));
    }
}
