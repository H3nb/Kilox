// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{HostObjectHandle, SchedulerRunStop, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("../fixtures/canvas-scene-45_3.jar");

pub(super) fn open() -> MidletRuntime {
    from_jar(JAR)
}

pub(super) fn from_jar(jar: &[u8]) -> MidletRuntime {
    MidletRuntime::new(
        jar,
        b"CanvasSceneMidlet",
        Surface::new(3, 2, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

pub(super) fn changed_jar(mut change: impl FnMut(&str, &mut Vec<u8>) -> Option<String>) -> Vec<u8> {
    let archive = PackageArchive::open(JAR).unwrap();
    let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
    for name in archive.names() {
        let mut bytes = archive.read(name).unwrap().unwrap().into_owned();
        let renamed = change(name, &mut bytes);
        let (entry, config) = writer
            .new_file(renamed.as_deref().unwrap_or(name))
            .start()
            .unwrap();
        let mut content = config.wrap(entry);
        content.write_all(&bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    writer.finish().unwrap()
}

pub(super) fn rename_utf8(bytes: &mut Vec<u8>, old: &[u8], new: &[u8]) {
    let at = bytes
        .windows(old.len())
        .position(|part| part == old)
        .unwrap();
    assert_eq!(&bytes[at - 2..at], (old.len() as u16).to_be_bytes());
    let mut replacement = (new.len() as u16).to_be_bytes().to_vec();
    replacement.extend_from_slice(new);
    bytes.splice(at - 2..at + old.len(), replacement);
}

pub(super) fn replace_code(bytes: &mut Vec<u8>, name: &[u8], instructions: &[u8], max_stack: u16) {
    let class = parse_class(bytes).unwrap();
    let code = class
        .methods
        .iter()
        .find(|m| class.utf8_bytes(m.name_index) == Some(name))
        .unwrap()
        .code
        .as_ref()
        .unwrap();
    assert!(code.exceptions.is_empty() && code.attributes.is_empty());
    let offset = code.instructions.as_ptr() as usize - bytes.as_ptr() as usize;
    let old_len = code.instructions.len();
    let mut body = max_stack.to_be_bytes().to_vec();
    body.extend_from_slice(&code.max_locals.to_be_bytes());
    body.extend_from_slice(&(instructions.len() as u32).to_be_bytes());
    body.extend_from_slice(instructions);
    body.extend_from_slice(&[0; 4]);
    bytes[offset - 12..offset - 8].copy_from_slice(&(body.len() as u32).to_be_bytes());
    bytes.splice(offset - 8..offset + old_len + 4, body);
}

pub(super) fn scene(vm: &MidletRuntime) -> HostObjectHandle {
    let scheduler = vm.session().scheduler();
    scheduler
        .instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"canvas",
            b"LCanvasScene;",
        )
        .unwrap()
}

pub(super) fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm
        .session()
        .scheduler()
        .instance_field(scene(vm), name, b"I")
    else {
        panic!("field");
    };
    value
}

pub(super) fn reference(vm: &MidletRuntime, name: &[u8]) -> HostObjectHandle {
    vm.session()
        .scheduler()
        .instance_object_field(scene(vm), name, b"Ljavax/microedition/lcdui/Graphics;")
        .unwrap()
}

pub(super) fn started() -> MidletRuntime {
    let mut vm = open();
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    vm
}

pub(super) fn input(vm: &mut MidletRuntime, key: KeyInput) {
    vm.enqueue_input(TimedInput {
        at_nanos: vm.session().timeline().now_nanos(),
        key,
    })
    .unwrap();
}

#[test]
fn inherited_canvas_callbacks_paint_the_canonical_screen_across_timer_suspension() {
    let pending = || {
        let mut vm = open();
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
        vm.request_start().unwrap();
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(field(&vm, b"initialWidth"), 3);
        assert_eq!(field(&vm, b"initialHeight"), 2);
        assert_eq!(field(&vm, b"log"), 123);
        assert_eq!(field(&vm, b"shownDuringPaint"), 1);
        assert_eq!(vm.session().surface().pixels(), &[0xff12_3456; 6]);
        assert_eq!(
            vm.session().presented_surface().unwrap().pixels(),
            &[0xff00_0000; 6]
        );
        vm
    };
    let mut vm = pending();
    let mut restored = pending();
    assert_eq!(
        restored.drive(10, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(vm.drive(10, 1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"marker"), 42);
    assert_eq!(field(&vm, b"paintCount"), 1);
    assert_eq!(
        vm.session().surface().pixels(),
        &[
            0xff34_5678,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456
        ]
    );
    assert_eq!(
        vm.session().presented_surface(),
        Some(vm.session().surface())
    );
    assert_eq!(
        restored.session().presented_surface(),
        vm.session().presented_surface()
    );
}

#[test]
fn canvas_reference_casts_preserve_timed_paint_and_pixels() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneBase.class" {
            let class = parse_class(bytes).unwrap();
            let paint = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"paint"))
                .unwrap()
                .code
                .as_ref()
                .unwrap();
            // Prefix this original fixture's paint with an identity-preserving cast.
            let mut code = vec![0x2a, 0xc0];
            code.extend_from_slice(&class.this_class.to_be_bytes());
            code.push(0x57);
            code.extend_from_slice(paint.instructions);
            let max_stack = paint.max_stack;
            replace_code(bytes, b"paint", &code, max_stack);
        }
        None
    });
    let pending = || {
        let mut source = from_jar(&jar);
        source.run(1_000).unwrap();
        source.request_start().unwrap();
        assert_eq!(source.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        source
    };
    let mut source = pending();
    let mut restored = pending();
    source.drive(10, 1_000).unwrap();
    restored.drive(10, 1_000).unwrap();
    assert_eq!(field(&restored, b"marker"), 42);
    assert_eq!(restored.session().surface(), source.session().surface());
}

#[test]
fn queued_keys_repaint_with_fresh_state_and_background_keeps_the_current_scene() {
    let mut vm = started();
    let canvas = scene(&vm);
    let display = vm.session().scheduler().display_object().unwrap();
    input(&mut vm, KeyInput::Pressed(49));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"log"), 123);
    assert_eq!(field(&vm, b"keyValue"), 0);
    vm.drive(10, 1_000).unwrap();
    assert_eq!(field(&vm, b"log"), 12343);
    assert_eq!(field(&vm, b"paintCount"), 2);
    assert_ne!(
        reference(&vm, b"retained"),
        reference(&vm, b"firstGraphics")
    );
    assert_eq!(vm.session().surface().pixels(), &[0xff12_3456; 6]);
    input(&mut vm, KeyInput::Released(49));
    input(&mut vm, KeyInput::Pressed(50));
    let mut restored = vm;
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&restored, b"log"), 12343);
    assert_eq!(
        restored.drive(10, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(field(&restored, b"log"), 12343546);
    assert_eq!(field(&restored, b"keyValue"), 50);
    assert_eq!(
        restored
            .session()
            .scheduler()
            .current_canvas()
            .map(|handle| handle.logical_id()),
        Some(canvas.logical_id())
    );
    assert_eq!(
        restored
            .session()
            .scheduler()
            .display_object()
            .map(|handle| handle.logical_id()),
        Some(display.logical_id())
    );
    assert!(!restored
        .session()
        .scheduler()
        .canvas_is_shown(scene(&restored)));
    restored.set_foreground(true).unwrap();
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&restored, b"paintCount"), 3);
    assert_eq!(restored.session().surface().pixels(), &[0xff12_3456; 6]);
    assert_eq!(
        restored.drive(10, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    let pixels = restored.session().surface().pixels().to_vec();
    input(&mut restored, KeyInput::Pressed(51));
    assert_eq!(restored.run(0).unwrap(), SchedulerRunStop::BudgetExhausted);
    // Retained screen Graphics calls from key callbacks are permitted for MIDP
    // game compatibility (real handsets do not terminate the MIDlet).
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Complete);
    let _ = pixels;
}

#[test]
fn foreground_and_keys_wait_for_paint_and_emulator_pause_preserves_scaled_time() {
    let mut vm = started();
    let canvas = scene(&vm);
    vm.set_speed_percent(200).unwrap();
    vm.pause();
    input(&mut vm, KeyInput::Pressed(49));
    assert_eq!(vm.drive(100, 1_000).unwrap(), SchedulerRunStop::Paused);
    vm.resume();
    vm.set_foreground(false).unwrap();
    assert_eq!(vm.drive(4, 1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(vm.session().timeline().now_nanos(), 8);
    assert_eq!(field(&vm, b"log"), 123);
    assert!(vm.session().scheduler().canvas_is_shown(canvas));
    assert_eq!(vm.drive(1, 1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"log"), 1236);
    assert_eq!(field(&vm, b"keyValue"), 0);
    assert!(!vm.session().scheduler().canvas_is_shown(canvas));
    assert_eq!(vm.session().timeline().now_nanos(), 10);
    assert!(vm.session().timeline().ready_input().is_none());
}

#[test]
fn default_empty_callback_runs_without_a_guest_override() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneBase.class" {
            rename_utf8(bytes, b"showNotify", b"unusedShow");
        }
        None
    });
    let mut source = from_jar(&jar);
    source.run(1_000).unwrap();
    source.request_start().unwrap();
    for _ in 0..1_000 {
        if matches!(
            source.step().unwrap(),
            kilox::execution::SchedulerStep::ReturnedVoid { pc: 0, .. }
        ) {
            assert_eq!(field(&source, b"log"), 1);
            let mut target = source;
            assert_eq!(target.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
            assert_eq!(field(&target, b"log"), 13);
            assert_eq!(target.drive(10, 1_000).unwrap(), SchedulerRunStop::Complete);
            assert_eq!(field(&target, b"marker"), 42);
            return;
        }
    }
    panic!("default callback was not entered");
}

#[test]
fn get_display_null_fault_keeps_the_guest_invocation_pc() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneMidlet.class" {
            let class = parse_class(bytes).unwrap();
            let code = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"startApp"))
                .unwrap()
                .code
                .as_ref()
                .unwrap()
                .instructions;
            assert_eq!(&code[8..10], &[0x2a, 0xb8]);
            let offset = code.as_ptr() as usize - bytes.as_ptr() as usize;
            bytes[offset + 8] = 0x01; // Original fixture: pass null instead of this.
        }
        None
    });
    let mut vm = from_jar(&jar);
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    for _ in 0..1_000 {
        if matches!(vm.step().unwrap(), kilox::execution::SchedulerStep::Uncaught { pc: 9, object, .. }
            if vm.session().scheduler().exception_class_name(object) == Some("java.lang.NullPointerException"))
        {
            return;
        }
    }
    panic!("getDisplay(null) did not throw at its invocation");
}
