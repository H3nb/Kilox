// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    classfile::parse_class,
    execution::{HostObjectHandle, SchedulerRunStop, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("fixtures/canvas-scene-45_3.jar");

fn open() -> MidletRuntime {
    from_jar(JAR)
}

fn from_jar(jar: &[u8]) -> MidletRuntime {
    MidletRuntime::new(
        jar,
        b"CanvasSceneMidlet",
        Surface::new(3, 2, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn changed_jar(mut change: impl FnMut(&str, &mut Vec<u8>) -> Option<String>) -> Vec<u8> {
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

fn rename_utf8(bytes: &mut Vec<u8>, old: &[u8], new: &[u8]) {
    let at = bytes
        .windows(old.len())
        .position(|part| part == old)
        .unwrap();
    assert_eq!(&bytes[at - 2..at], (old.len() as u16).to_be_bytes());
    let mut replacement = (new.len() as u16).to_be_bytes().to_vec();
    replacement.extend_from_slice(new);
    bytes.splice(at - 2..at + old.len(), replacement);
}

fn replace_code(bytes: &mut Vec<u8>, name: &[u8], instructions: &[u8], max_stack: u16) {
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

fn scene(vm: &MidletRuntime) -> HostObjectHandle {
    let scheduler = vm.session().scheduler();
    scheduler
        .instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"canvas",
            b"LCanvasScene;",
        )
        .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm
        .session()
        .scheduler()
        .instance_field(scene(vm), name, b"I")
    else {
        panic!("field");
    };
    value
}

fn reference(vm: &MidletRuntime, name: &[u8]) -> HostObjectHandle {
    vm.session()
        .scheduler()
        .instance_object_field(scene(vm), name, b"Ljavax/microedition/lcdui/Graphics;")
        .unwrap()
}

fn started() -> MidletRuntime {
    let mut vm = open();
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    vm
}

fn input(vm: &mut MidletRuntime, key: KeyInput) {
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = vm.checkpoint().unwrap();
        let mut restored = open();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        assert!(restored.session().presented_surface().is_none());
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), vm.checkpoint().unwrap());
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
fn canvas_reference_checks_keep_ui_wire_state_with_the_newer_semantic_profile() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let core = source.session().scheduler().checkpoint().unwrap();
        assert_eq!(&core[8..12], &[0, 10, 0, 24]);
        #[cfg(feature = "legacy-checkpoint")]
        let image = source.checkpoint().unwrap();
        let mut restored = from_jar(&jar);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = pending();
    source.drive(10, 1_000).unwrap();
    restored.drive(10, 1_000).unwrap();
    assert_eq!(field(&restored, b"marker"), 42);
    assert_eq!(restored.session().surface(), source.session().surface());
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), source.checkpoint().unwrap());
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let suspended = vm.checkpoint().unwrap();
        let mut restored = open();
        restored.restore_checkpoint(&suspended).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    #[cfg(feature = "legacy-checkpoint")]
    let queued = restored.checkpoint().unwrap();
    assert_eq!(restored.run(0).unwrap(), SchedulerRunStop::BudgetExhausted);
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), queued);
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
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    assert_eq!(vm.drive(100, 1_000).unwrap(), SchedulerRunStop::Paused);
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert_eq!(vm.checkpoint().unwrap(), image);
    }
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
fn default_empty_callback_is_prepared_and_restored_without_a_guest_override() {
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
            #[cfg(feature = "legacy-checkpoint")]
            let mut target = {
                #[cfg(feature = "legacy-checkpoint")]
                let image = source.checkpoint().unwrap();
                let mut target = from_jar(&jar);
                target.restore_checkpoint(&image).unwrap();
                target
            };
            #[cfg(not(feature = "legacy-checkpoint"))]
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
fn get_display_null_fault_keeps_the_guest_invocation_pc_and_can_be_restored() {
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
            #[cfg(feature = "legacy-checkpoint")]
            {
                let image = vm.checkpoint().unwrap();
                let mut restored = from_jar(&jar);
                restored.restore_checkpoint(&image).unwrap();
                assert_eq!(restored.checkpoint().unwrap(), image);
            }
            return;
        }
    }
    panic!("getDisplay(null) did not throw at its invocation");
}

fn repaint_region_reference(bytes: &[u8]) -> u16 {
    use kilox::classfile::Constant;
    let class = parse_class(bytes).unwrap();
    let name_and_type = class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(i, c)| match c {
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } if class.utf8_bytes(*name_index) == Some(b"repaint")
                && class.utf8_bytes(*descriptor_index) == Some(b"(IIII)V") =>
            {
                Some(i as u16)
            }
            _ => None,
        })
        .unwrap();
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(i, c)| {
            matches!(c, Constant::Methodref { name_and_type_index, .. } if *name_and_type_index == name_and_type)
                .then_some(i as u16)
        })
        .unwrap()
}

#[test]
fn service_repaints_waits_for_paint_from_key_callback() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();

    input(&mut vm, KeyInput::Pressed(52));
    input(&mut vm, KeyInput::Released(52));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"keyValue"), 52);
    assert_eq!(field(&vm, b"log"), 12_343);
    assert_eq!(field(&vm, b"paintCount"), 2);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);
    assert_eq!(vm.session().surface().pixels()[0], 0xff12_3456);
    assert_eq!(
        vm.session().presented_surface().unwrap().pixels()[0],
        0xff34_5678
    );

    vm.drive(10, 1_000).unwrap();
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 2);
    assert_eq!(field(&vm, b"log"), 12_3435);
    assert_eq!(vm.session().surface().pixels()[0], 0xff34_5678);
}

#[test]
fn service_repaints_inside_synchronized_paint_defers_the_new_repaint() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();

    input(&mut vm, KeyInput::Pressed(53));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"paintCount"), 2);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);

    vm.drive(10, 1_000).unwrap();
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 2);
    for _ in 0..2 {
        vm.drive(10, 1_000).unwrap();
    }
    assert_eq!(field(&vm, b"paintCount"), 4);
    assert!(!vm.session().is_painting());
}

#[test]
fn service_repaints_waits_for_an_already_running_paint() {
    let open_race = || {
        MidletRuntime::new(
            include_bytes!("fixtures/canvas-service-race.jar"),
            b"CanvasServiceRace",
            Surface::new(3, 2, 0xff00_0000).unwrap(),
        )
        .unwrap()
    };
    let count =
        |vm: &MidletRuntime, field: &[u8]| vm.session().scheduler().static_field(field, b"I");
    let pending = || {
        let mut vm = open_race();
        vm.run(1_000).unwrap();
        vm.request_start().unwrap();
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        vm.drive(10, 1_000).unwrap();
        input(&mut vm, KeyInput::Pressed(55));
        assert_eq!(vm.run(3_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(count(&vm, b"paintsStarted"), Some(Value::Int(2)));
        assert!(vm.session().is_painting());

        assert_eq!(vm.drive(1, 3_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(
            count(&vm, b"paintsCompletedAtServiceReturn"),
            Some(Value::Int(0))
        );
        assert_eq!(
            vm.session().presented_surface().unwrap().pixels()[0],
            0xff34_5678
        );
        vm
    };
    let mut vm = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let checkpoint = vm.checkpoint().unwrap();
        let mut restored = open_race();
        restored.restore_checkpoint(&checkpoint).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = pending();
    vm.drive(9, 3_000).unwrap();
    restored.drive(9, 3_000).unwrap();
    assert_eq!(count(&vm, b"paintsStarted"), Some(Value::Int(2)));
    assert_eq!(
        count(&vm, b"paintsCompletedAtServiceReturn"),
        Some(Value::Int(2))
    );
    assert!(!vm.session().is_painting());
    assert!(!restored.session().is_painting());
    assert_eq!(restored.session().surface(), vm.session().surface());
    assert_eq!(count(&restored, b"paintsStarted"), Some(Value::Int(2)));
    assert_eq!(
        count(&restored, b"paintsCompletedAtServiceReturn"),
        Some(Value::Int(2))
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), vm.checkpoint().unwrap());
}

#[test]
fn service_repaints_returns_immediately_when_no_repaint_is_pending() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();
    input(&mut vm, KeyInput::Pressed(54));

    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"paintCount"), 1);
    assert_eq!(field(&vm, b"serviceReturnPaintCount"), 1);
    assert_eq!(field(&vm, b"log"), 1_234);
}

#[test]
fn continuously_dirty_paint_and_pending_keys_both_make_progress() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneBase.class" {
            let repaint = repaint_region_reference(bytes);
            let class = parse_class(bytes).unwrap();
            let paint = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"paint"))
                .unwrap()
                .code
                .as_ref()
                .unwrap();
            let code = paint.instructions;
            let end = code.len() - 7;
            assert_eq!(&code[end..end + 4], &[0x2b, 0x04, 0x03, 0xb6]);
            let mut instructions = code[..end].to_vec();
            instructions.extend_from_slice(&[
                0x2a,
                0x03,
                0x03,
                0x04,
                0x04,
                0xb6,
                (repaint >> 8) as u8,
                repaint as u8,
                0xb1,
            ]);
            replace_code(bytes, b"paint", &instructions, paint.max_stack);
        }
        None
    });
    let mut vm = from_jar(&jar);
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    for code in [7, 8, 9] {
        input(&mut vm, KeyInput::Pressed(code));
    }
    for (code, paints) in [(7, 2), (8, 3), (9, 4)] {
        let mut stop = vm.drive(10, 1).unwrap();
        for _ in 0..1_000 {
            if stop != SchedulerRunStop::BudgetExhausted {
                break;
            }
            stop = vm.run(1).unwrap();
        }
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        assert_eq!(field(&vm, b"keyValue"), code);
        assert_eq!(field(&vm, b"paintCount"), paints);
        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = vm.checkpoint().unwrap();
            let mut restored = from_jar(&jar);
            restored.restore_checkpoint(&image).unwrap();
            vm = restored;
        }
    }
}

#[test]
fn constructor_selection_waits_for_ams_start_and_preserves_the_startup_phase_on_restore() {
    let jar = changed_jar(|name, bytes| {
        if name == "CanvasSceneMidlet.class" {
            let class = parse_class(bytes).unwrap();
            let start = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"startApp"))
                .unwrap()
                .code
                .as_ref()
                .unwrap();
            let stack = start.max_stack;
            let mut constructor = class
                .methods
                .iter()
                .find(|m| class.utf8_bytes(m.name_index) == Some(b"<init>"))
                .unwrap()
                .code
                .as_ref()
                .unwrap()
                .instructions[..4]
                .to_vec();
            constructor.extend_from_slice(start.instructions);
            replace_code(bytes, b"<init>", &constructor, stack);
            replace_code(bytes, b"startApp", &[0xb1], 0);
        }
        None
    });
    let mut vm = from_jar(&jar);
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&vm, b"initialWidth"), 3);
    assert_eq!(field(&vm, b"initialHeight"), 2);
    assert_eq!(field(&vm, b"log"), 0);
    assert!(!vm.session().scheduler().canvas_is_shown(scene(&vm)));
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = vm.checkpoint().unwrap();
        let mut restored = from_jar(&jar);
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = vm;
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&restored, b"log"), 0);
    restored.request_start().unwrap();
    assert_eq!(restored.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&restored, b"log"), 123);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn raw_session_restore_cannot_acquire_the_lifecycle_controllers_foreground_grant() {
    let mut source = started();
    source.drive(10, 1_000).unwrap();
    source.set_foreground(false).unwrap();
    source.run(1_000).unwrap();
    let canvas = scene(&source);
    assert!(!source.session().scheduler().canvas_is_shown(canvas));
    let image = source.session().checkpoint().unwrap();
    let mut target = kilox::session::HeadlessSession::new_for_midlet(
        JAR,
        b"CanvasSceneMidlet",
        Surface::new(3, 2, 0xff00_0000).unwrap(),
    )
    .unwrap();
    target.restore_checkpoint(&image).unwrap();
    let fresh_canvas = target.scheduler().current_canvas().unwrap();
    assert_eq!(fresh_canvas.logical_id(), canvas.logical_id());
    assert_ne!(fresh_canvas, canvas);
    let canvas = fresh_canvas;
    assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
    assert!(!target.scheduler().canvas_is_shown(canvas));
    assert_eq!(
        target
            .scheduler()
            .instance_field(canvas, b"paintCount", b"I"),
        Some(Value::Int(1))
    );
    target.set_foreground(true).unwrap();
    assert_eq!(target.run(1_000), SchedulerRunStop::Quiescent);
    assert!(target.scheduler().canvas_is_shown(canvas));
    assert_eq!(
        target
            .scheduler()
            .instance_field(canvas, b"paintCount", b"I"),
        Some(Value::Int(2))
    );
}

#[test]
fn host_background_denial_survives_restore_and_is_not_a_guest_foreground_request() {
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let source = started();
        #[cfg(feature = "legacy-checkpoint")]
        let image = source.checkpoint().unwrap();
        let mut target = open();
        target.run(1_000).unwrap();
        target.pause();
        target.set_foreground(false).unwrap();
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let mut vm = started();
        vm.pause();
        vm.set_foreground(false).unwrap();
        vm
    };
    target.resume();
    assert_eq!(target.drive(10, 1_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(field(&target, b"log"), 1236);
    assert!(!target.session().scheduler().canvas_is_shown(scene(&target)));
    target.request_pause().unwrap();
    target.run(1_000).unwrap();
    target.request_start().unwrap(); // startApp requests the non-null Canvas again.
    target.run(1_000).unwrap();
    assert_eq!(field(&target, b"paintCount"), 1);
    assert!(!target.session().scheduler().canvas_is_shown(scene(&target)));
    target.set_foreground(true).unwrap();
    assert_eq!(target.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&target, b"paintCount"), 2);
}

#[cfg(feature = "legacy-checkpoint")]
fn screen_offset(image: &[u8]) -> usize {
    let mut pattern = Vec::new();
    for word in [3u32, 2, 6].into_iter().chain([0xff12_3456; 6]) {
        pattern.extend_from_slice(&word.to_be_bytes());
    }
    let offsets = image
        .windows(pattern.len())
        .enumerate()
        .filter_map(|(i, p)| (p == pattern).then_some(i))
        .collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1);
    offsets[0]
}

#[cfg(feature = "legacy-checkpoint")]
fn repair_checksums(image: &mut [u8]) {
    let session = image.windows(8).position(|p| p == b"J2MSES\0\0").unwrap();
    let core = session + 54;
    assert_eq!(&image[core..core + 8], b"J2MECP\0\0");
    let core_len =
        u32::from_be_bytes(image[session + 42..session + 46].try_into().unwrap()) as usize;
    let crc =
        rawzip::crc32(&[&image[core..core + 16], &image[core + 20..core + core_len]].concat());
    image[core + 16..core + 20].copy_from_slice(&crc.to_be_bytes());
    let end = image.len() - usize::from(session != 0) * 4;
    let crc = rawzip::crc32(&image[session..end - 4]);
    image[end - 4..end].copy_from_slice(&crc.to_be_bytes());
    if session != 0 {
        let crc = rawzip::crc32(&image[..end]);
        image[end..].copy_from_slice(&crc.to_be_bytes());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn invalid_screen_identity_visibility_lease_and_profiles_restore_atomically() {
    let source = started();
    #[cfg(feature = "legacy-checkpoint")]
    let image = source.checkpoint().unwrap();
    let screen = screen_offset(&image);
    let tail = screen + 36;
    // This fixture has one Canvas, no next dirty region, and one suspended paint.
    assert_eq!(&image[tail + 4..tail + 9], &[0, 1, 1, 0, 1]);
    assert_eq!(&image[tail + 11..tail + 15], &[1, 1, 0, 1]);
    let mut target = open();
    target.run(1_000).unwrap();
    target.pause();
    target.set_speed_percent(200).unwrap();
    let before = target.checkpoint().unwrap();
    let session = image.windows(8).position(|p| p == b"J2MSES\0\0").unwrap();
    let core = session + 54;
    for (offset, value) in [
        (screen + 12, 0), // Screen alpha must remain opaque.
        (screen + 3, 0),  // Zero width.
        (screen + 11, 7), // Pixel count mismatch.
        (tail + 1, 0),    // Display ID absent while heap Display exists.
        (tail + 3, 0),    // Current ID no longer selects the active Canvas.
        (tail + 10, 0),   // Missing Canvas metadata identity.
        (tail + 12, 0),   // Paint cannot target a hidden Canvas.
        (tail + 22, 1),   // Lease refers to a fixed/absent context.
        (tail + 25, 3),   // Paint Graphics attached to a key activation.
        (tail + 27, 0),   // Active Graphics identity missing.
        (session + 9, 3), // Legacy envelope cannot omit a UI-owned raster.
        (core + 9, 9),    // Legacy heap layout cannot carry screen targets.
        (core + 11, 21),  // UI state requires its semantic profile.
    ] {
        let mut invalid = image.clone();
        invalid[offset] = value;
        repair_checksums(&mut invalid);
        assert!(
            target.restore_checkpoint(&invalid).is_err(),
            "offset {offset}"
        );
        assert_eq!(target.checkpoint().unwrap(), before);
        assert!(target.session().is_paused());
        assert_eq!(target.session().speed_percent(), 200);
    }
}

struct Ids {
    seed: u8,
    calls: usize,
}
impl kilox::execution::HostIdentityProvider for Ids {
    fn reserve_owner(
        &mut self,
    ) -> Result<kilox::execution::HostIdentity, kilox::execution::HostIdentityError> {
        self.calls += 1;
        Ok(kilox::execution::HostIdentity::new([self.seed; 16]))
    }
    fn reserve_activation(
        &mut self,
        _: kilox::execution::HostIdentity,
    ) -> Result<kilox::execution::HostIdentity, kilox::execution::HostIdentityError> {
        self.calls += 1;
        Ok(kilox::execution::HostIdentity::new(
            [self.seed.wrapping_add(self.calls as u8); 16],
        ))
    }
}

#[test]
fn host_suspended_paint_serializes_input_and_validates_ui_before_reserving_host_authority() {
    use kilox::{
        execution::{CallbackArgument, SchedulerActivationError},
        session::HeadlessSession,
    };
    // Retarget the original private probe, preserving its (I)I stack shape.
    let jar = changed_jar(|name, bytes| {
        if matches!(
            name,
            "CanvasSceneBase.class" | "org/j2mevm/probe/SessionClock.class"
        ) {
            rename_utf8(
                bytes,
                b"org/j2mevm/probe/SessionClock",
                b"org/j2mevm/probe/SessionHost",
            );
            rename_utf8(bytes, b"delayNanos", b"echo");
        }
        (name == "org/j2mevm/probe/SessionClock.class")
            .then(|| "org/j2mevm/probe/SessionHost.class".to_owned())
    });
    let open = || {
        HeadlessSession::new_for_midlet(&jar, b"CanvasSceneMidlet", Surface::new(3, 2, 0).unwrap())
            .unwrap()
    };
    let suspended = |seed| {
        let mut source = open();
        assert!(source.surface_mut().is_none());
        assert_eq!(source.surface().pixels(), &[0xff00_0000; 6]);
        source.run(1_000);
        source.set_foreground(true).unwrap();
        source.bind_host(&mut Ids { seed, calls: 0 }).unwrap();
        let midlet = source.scheduler().launch_receiver().unwrap();
        source
            .activate_typed_callback(0, midlet, b"startApp", CallbackArgument::None)
            .unwrap();
        assert_eq!(source.run(1_000), SchedulerRunStop::Quiescent);
        source
            .enqueue_input(TimedInput {
                at_nanos: 0,
                key: KeyInput::Pressed(49),
            })
            .unwrap();
        source
    };
    let mut source = suspended(10);
    let canvas = source.scheduler().current_canvas().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let image = source.checkpoint().unwrap();
    assert_eq!(
        source.activate_callback(0, canvas, b"keyPressed", Some(49)),
        Err(SchedulerActivationError::InvalidContext)
    );
    assert_eq!(
        source.spawn_callback(canvas, b"keyPressed", Some(49)),
        Err(SchedulerActivationError::InvalidContext)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), image);
    let old_token = source
        .scheduler()
        .pending_host_requests()
        .next()
        .unwrap()
        .1
        .token;
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let mut target = open();
        target.run(1_000);
        target.set_foreground(true).unwrap();
        target.pause();
        let before = target.checkpoint().unwrap();
        let mut invalid = image.clone();
        let offset = screen_offset(&invalid) + 12;
        invalid[offset] = 0;
        repair_checksums(&mut invalid);
        let mut ids = Ids { seed: 50, calls: 0 };
        assert!(target
            .restore_checkpoint_with_provider(&invalid, &mut ids)
            .is_err());
        assert_eq!(ids.calls, 0);
        assert_eq!(target.checkpoint().unwrap(), before);
        target
            .restore_checkpoint_with_provider(&image, &mut ids)
            .unwrap();
        assert_eq!(ids.calls, 2);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let mut vm = suspended(50);
        vm.pause();
        vm
    };
    let fresh_canvas = target.scheduler().current_canvas().unwrap();
    assert_eq!(fresh_canvas.logical_id(), canvas.logical_id());
    assert_ne!(fresh_canvas, canvas);
    let canvas = fresh_canvas;
    target.resume();
    assert!(target.complete_host_request(old_token, 10).is_err());
    assert_eq!(target.run(1_000), SchedulerRunStop::Quiescent);
    assert_eq!(
        target.scheduler().instance_field(canvas, b"log", b"I"),
        Some(Value::Int(123))
    );
    for session in [&mut source, &mut target] {
        for _ in 0..2 {
            let token = session
                .scheduler()
                .pending_host_requests()
                .next()
                .unwrap()
                .1
                .token;
            session.complete_host_request(token, 10).unwrap();
            session.run(1_000);
        }
    }
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
    assert_eq!(
        target
            .scheduler()
            .instance_field(canvas, b"paintCount", b"I"),
        Some(Value::Int(2))
    );
}

#[test]
fn repeated_paint_collects_unreachable_graphics_without_recycling_retained_ids() {
    let mut vm = started();
    vm.drive(10, 1_000).unwrap();
    let first = reference(&vm, b"firstGraphics");
    for _ in 0..512 {
        input(&mut vm, KeyInput::Pressed(49));
        assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        vm.drive(10, 1_000).unwrap();
        assert!(vm.session().scheduler().object_count() <= 64);
    }
    assert_eq!(reference(&vm, b"firstGraphics"), first);
    let latest = reference(&vm, b"retained");
    assert!(latest.logical_id() > 512);
    assert_ne!(latest, first);
    #[cfg(feature = "legacy-checkpoint")]
    let core = vm.session().scheduler().checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(&core[8..12], &[0, 11, 0, 25]);
    input(&mut vm, KeyInput::Pressed(51));
    assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Complete);
}

fn process_phase(phase: &str) -> MidletRuntime {
    let mut vm = started();
    match phase {
        "timer" => {}
        "clipped" => {
            vm.drive(10, 1_000).unwrap();
            input(&mut vm, KeyInput::Pressed(49));
            assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        }
        "collected" => {
            vm.drive(10, 1_000).unwrap();
            for index in 0..128 {
                input(&mut vm, KeyInput::Pressed(49));
                assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
                if index < 127 {
                    vm.drive(10, 1_000).unwrap();
                }
            }
        }
        "foreground" => {
            vm.drive(10, 1_000).unwrap();
            input(&mut vm, KeyInput::Pressed(50));
            vm.run(1_000).unwrap();
            vm.set_foreground(true).unwrap();
            assert_eq!(vm.run(1_000).unwrap(), SchedulerRunStop::Quiescent);
        }
        "service" => {
            input(&mut vm, KeyInput::Pressed(53));
            assert_eq!(vm.drive(10, 1_000).unwrap(), SchedulerRunStop::Quiescent);
            assert_eq!(field(&vm, b"log"), 12_343);
            assert_eq!(field(&vm, b"paintCount"), 2);
            assert_eq!(field(&vm, b"serviceInPaint"), 2);
            assert_eq!(field(&vm, b"serviceReturnPaintCount"), 0);
        }
        _ => panic!("unknown phase"),
    }
    vm
}

fn finish_phase(vm: &mut MidletRuntime, phase: &str) {
    let mut stop = vm.drive(10, 1_000).unwrap();
    if phase == "service" {
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        stop = vm.drive(10, 1_000).unwrap();
        assert_eq!(stop, SchedulerRunStop::Quiescent);
        stop = vm.drive(10, 1_000).unwrap();
    }
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert_eq!(field(vm, b"marker"), 42);
    assert_eq!(
        field(vm, b"paintCount"),
        if phase == "timer" {
            1
        } else if phase == "collected" {
            129
        } else if phase == "service" {
            4
        } else {
            2
        }
    );
    let expected_pixels = if phase == "service" {
        &[
            0xff34_5678,
            0xff34_5678,
            0xff34_5678,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
        ][..]
    } else {
        &[
            0xff34_5678,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
            0xff12_3456,
        ][..]
    };
    assert_eq!(vm.session().surface().pixels(), expected_pixels);
    if phase == "service" {
        assert_eq!(field(vm, b"log"), 1_234_333);
        assert_eq!(field(vm, b"serviceReturnPaintCount"), 2);
        assert_eq!(field(vm, b"serviceInPaint"), 3);
    }
}

#[test]
fn canvas_continuations_preserve_callbacks_fields_and_pixels() {
    for phase in ["timer", "clipped", "foreground", "collected", "service"] {
        finish_phase(&mut process_phase(phase), phase);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn canvas_process_probe() {
    let Ok(mode) = std::env::var("J2ME_UI_PROCESS_MODE") else {
        return;
    };
    let phase = std::env::var("J2ME_UI_PROCESS_PHASE").unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_UI_PROCESS_IMAGE").unwrap());
    let expected = path.with_extension("expected");
    let producer_pid = path.with_extension("pid");
    let mut vm = if mode == "produce" {
        let vm = process_phase(&phase);
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(&producer_pid, std::process::id().to_string()).unwrap();
        vm
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(producer_pid).unwrap(),
            std::process::id().to_string()
        );
        let mut vm = open();
        vm.restore_checkpoint(&std::fs::read(&path).unwrap())
            .unwrap();
        vm
    };
    finish_phase(&mut vm, &phase);
    let final_image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(expected, final_image).unwrap();
    } else {
        assert_eq!(final_image, std::fs::read(expected).unwrap());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn fresh_processes_restore_timer_clipped_repaint_foreground_and_service_continuations() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    for phase in ["timer", "clipped", "foreground", "collected", "service"] {
        let image = directory.join(format!("{phase}.image"));
        for mode in ["produce", "restore"] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "canvas_process_probe", "--nocapture"])
                .env("J2ME_UI_PROCESS_MODE", mode)
                .env("J2ME_UI_PROCESS_PHASE", phase)
                .env("J2ME_UI_PROCESS_IMAGE", &image)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{phase} {mode}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for path in [
            image.with_extension("expected"),
            image.with_extension("pid"),
            image,
        ] {
            std::fs::remove_file(path).unwrap();
        }
    }
    std::fs::remove_dir(directory).unwrap();
}
