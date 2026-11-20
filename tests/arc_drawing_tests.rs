// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, Value};
use kilox::graphics::{Graphics, GraphicsState, Region};
use kilox::surface::{Point, Surface};
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const WHITE: u32 = 0xffff_ffff;
const BLACK: u32 = 0xff00_0000;
const TRANSFER: &str = "KILOX_FILL_ARC_TRANSFER";

fn region(x: i32, y: i32, width: i32, height: i32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

fn pixel(target: &Surface, x: usize, y: usize) -> u32 {
    target.pixels()[y * target.dimensions().0 as usize + x]
}

#[test]
fn counterclockwise_clockwise_and_major_sweeps_use_ellipse_space() {
    let mut target = Surface::new(9, 5, BLACK).unwrap();
    let mut state = GraphicsState::new(&target);
    let render = |target: &mut Surface, state: &mut GraphicsState, start, sweep| {
        state.set_color(0xffffff);
        Graphics::bind(target, state)
            .unwrap()
            .fill_arc(region(0, 0, 9, 5), start, sweep);
    };
    render(&mut target, &mut state, 720, 45);
    assert_eq!(pixel(&target, 7, 1), WHITE);
    assert_eq!(pixel(&target, 5, 1), BLACK);
    assert_eq!(pixel(&target, 7, 3), BLACK);
    assert_eq!(pixel(&target, 4, 2), WHITE);
    let counterclockwise = target.clone();
    target = Surface::new(9, 5, BLACK).unwrap();
    render(&mut target, &mut state, 0, -45);
    for y in 0..5 {
        for x in 0..9 {
            assert_eq!(pixel(&target, x, y), pixel(&counterclockwise, x, 4 - y));
        }
    }
    target = Surface::new(9, 5, BLACK).unwrap();
    render(&mut target, &mut state, 45, 270);
    assert_eq!(pixel(&target, 7, 2), BLACK);
    assert_eq!(pixel(&target, 1, 2), WHITE);
    assert_eq!(pixel(&target, 4, 0), WHITE);
    assert_eq!(pixel(&target, 4, 4), WHITE);
    assert_eq!(pixel(&target, 0, 0), BLACK);
    target = Surface::new(9, 5, BLACK).unwrap();
    render(&mut target, &mut state, 24, 16);
    assert_eq!(pixel(&target, 7, 1), WHITE);
    assert_eq!(pixel(&target, 7, 2), BLACK);
    assert_eq!(pixel(&target, 5, 1), BLACK);
}

#[test]
fn wide_translated_arc_is_clipped_and_composites_once() {
    let blue = 0xff00_00ff;
    let mut target = Surface::new(4, 4, blue).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 1 }).unwrap();
    state.set_clip(region(0, 0, 2, 2));
    state.set_argb_color(0x80ff_0000);
    let before = state.clone();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    let left = -i32::MAX / 2;
    graphics.fill_arc(region(left, left, i32::MAX, i32::MAX), i32::MAX, i32::MIN);
    graphics.fill_arc(region(0, 0, 4, 4), 0, 0);
    graphics.fill_arc(region(0, 0, 0, 4), 0, 360);
    graphics.fill_arc(region(i32::MAX, i32::MAX, i32::MAX, i32::MAX), 24, 80);
    assert_eq!(state, before);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(
                pixel(&target, x, y),
                if (1..3).contains(&x) && (1..3).contains(&y) {
                    0xff80_007f
                } else {
                    blue
                }
            );
        }
    }
}

fn machine() -> IntMachine {
    let classes = [include_bytes!("fixtures/compiled/FillArcProof.class").as_slice()];
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&classes, b"FillArcProof", b"answer", b"()I")
            .unwrap();
    IntMachine::new(program)
}

fn resume(vm: &mut IntMachine) {
    assert_eq!(vm.run(2_000), Some(42));
    let Some(Value::Object(id)) = vm.static_field(b"pixels", b"[I") else {
        panic!("missing pixel readback");
    };
    let pixels = vm.int_array(id).unwrap();
    for (x, y, color) in [
        (7, 1, 0xffff_0000),
        (5, 1, WHITE),
        (7, 3, 0xff00_00ff),
        (5, 3, WHITE),
        (4, 2, 0xffff_0000),
        (8, 4, WHITE),
    ] {
        assert_eq!(pixels[y * 9 + x] as u32, color);
    }
}

#[test]
fn fill_arc_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    resume(&mut vm);
}

#[test]
fn guest_arc_keeps_pixels_translation_and_clip_after_process_exit() {
    let mut vm = machine();
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == Some((b"clockwise", b"()I")) {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_eq!(
        vm.frame_method_signature(1),
        Some((b"clockwise".as_slice(), b"()I".as_slice()))
    );
    let image = vm.checkpoint().unwrap();
    resume(&mut vm);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-fill-arc-{}-{nanos}", std::process::id()));
    fs::write(&path, image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fill_arc_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(&path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
