// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, Step, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/graphics-drawing-45_3.jar");
const CANVAS_JAR: &[u8] = include_bytes!("../fixtures/graphics-drawing-canvas-45_3.jar");
const WHITE: u32 = 0xffff_ffff;
const RECT: u32 = 0xff44_5566;
const ROUND: u32 = 0xff66_7788;
const TRIANGLE: u32 = 0xff77_8899;
const DIAGONAL: u32 = 0xffaa_bbcc;
const SQUARE_POLICY: u32 = 0xff12_3456;
const OVAL: u32 = 0xffab_cdef;

fn first_pixels() -> [u32; 42] {
    [
        WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, ROUND, ROUND, ROUND, ROUND, RECT,
        WHITE, WHITE, ROUND, ROUND, ROUND, ROUND, ROUND, WHITE, WHITE, ROUND, ROUND, ROUND, ROUND,
        ROUND, WHITE, WHITE, ROUND, ROUND, ROUND, ROUND, ROUND, WHITE, WHITE, WHITE, WHITE, WHITE,
        WHITE, WHITE, WHITE,
    ]
}

fn final_pixels() -> [u32; 42] {
    [
        WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, DIAGONAL, TRIANGLE, ROUND, ROUND,
        RECT, WHITE, WHITE, TRIANGLE, DIAGONAL, TRIANGLE, TRIANGLE, TRIANGLE, WHITE, WHITE, ROUND,
        TRIANGLE, DIAGONAL, TRIANGLE, ROUND, WHITE, WHITE, ROUND, TRIANGLE, ROUND, DIAGONAL,
        TRIANGLE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE, WHITE,
    ]
}

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            JAR,
            b"GraphicsDrawingProof",
            entry,
            b"()I",
            &super::midp_fixture_bundles(),
        )
        .unwrap(),
    )
}

fn pixels(vm: &IntMachine) -> &[u32] {
    let Some(Value::Object(image)) = vm.static_field(b"image", b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("image");
    };
    vm.image(image).unwrap().surface().pixels()
}

#[test]
fn guest_line_rectangles_and_triangle_use_exact_arguments_and_target_pixels() {
    let mut vm = prepare(b"run");
    assert_eq!(vm.run(10_000), Some(42));
    assert_eq!(pixels(&vm), final_pixels());
    let mut extreme = prepare(b"extremeTriangle");
    assert_eq!(extreme.run(1_000), Some(42));
    assert_eq!(pixels(&extreme), &[0xff12_3456; 4]);
    let mut nulls = prepare(b"nullFailures");
    assert_eq!(nulls.run(1_000), Some(3));
}

#[test]
fn guest_round_rect_normalizes_diameters_and_preserves_empty_extents() {
    let mut vm = prepare(b"roundedNormalization");
    assert_eq!(vm.run(1_000), Some(42));
    assert_eq!(
        pixels(&vm),
        &[
            SQUARE_POLICY,
            SQUARE_POLICY,
            SQUARE_POLICY,
            WHITE,
            OVAL,
            OVAL,
            WHITE,
            SQUARE_POLICY,
            SQUARE_POLICY,
            SQUARE_POLICY,
            OVAL,
            OVAL,
            OVAL,
            OVAL,
            SQUARE_POLICY,
            SQUARE_POLICY,
            SQUARE_POLICY,
            OVAL,
            OVAL,
            OVAL,
            OVAL,
            SQUARE_POLICY,
            SQUARE_POLICY,
            SQUARE_POLICY,
            WHITE,
            OVAL,
            OVAL,
            WHITE,
        ]
    );
}

#[test]
fn image_drawing_resumes_from_retained_state() {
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
    let mut restored = source.fork_detached();
    assert_eq!(source.run(10_000), Some(42));
    assert_eq!(restored.run(10_000), Some(42));
    assert_eq!(pixels(&restored), final_pixels());
    assert_eq!(pixels(&restored), pixels(&source));
}

fn open() -> MidletRuntime {
    MidletRuntime::new(
        CANVAS_JAR,
        b"GraphicsDrawingMidlet",
        Surface::new(7, 6, 0xff00_0000).unwrap(),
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
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(result(&vm), 1);
    assert_eq!(vm.session().surface().pixels(), first_pixels());
    vm
}

fn finish(vm: &mut MidletRuntime) {
    vm.drive(10, 10_000).unwrap();
    assert_eq!(result(vm), 42);
    assert_eq!(vm.session().surface().pixels(), final_pixels());
}

#[test]
fn screen_drawing_preserves_pause_and_rejects_all_three_expired_operations() {
    let mut source = started();
    let mut restored = {
        let mut vm = started();
        vm.pause();
        vm
    };
    assert_eq!(restored.drive(10, 1_000).unwrap(), SchedulerRunStop::Paused);
    assert_eq!(restored.session().surface().pixels(), first_pixels());
    assert_eq!(restored.session().timeline().now_nanos(), 0);
    restored.resume();
    finish(&mut restored);
    finish(&mut source);
    for key in [1, 2, 3] {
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
