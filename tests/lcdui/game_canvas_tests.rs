// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{HostObjectHandle, Value},
    session::{KeyInput, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};

const WHITE: u32 = 0xffff_ffff;
const RED: u32 = 0xffff_0000;
const BLACK: u32 = 0xff00_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("../fixtures/lcdui-game-canvas-45_3.jar"),
        b"GameCanvasMidlet",
        Surface::new(4, 1, BLACK).unwrap(),
    )
    .unwrap()
}

fn canvas(vm: &MidletRuntime) -> HostObjectHandle {
    vm.session().scheduler().current_canvas().unwrap()
}

fn integer_field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .instance_field(canvas(vm), name, b"I")
    {
        Some(Value::Int(value)) => value,
        _ => panic!("missing GameCanvas field {name:?}"),
    }
}

fn keys(vm: &mut MidletRuntime, events: &[KeyInput]) {
    let at_nanos = vm.session().timeline().now_nanos();
    for &key in events {
        vm.enqueue_input(TimedInput { at_nanos, key }).unwrap();
    }
    vm.run(2_000).unwrap();
}

fn initial_frame(vm: &MidletRuntime) {
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.session().surface().pixels(), &[WHITE, RED, BLACK, WHITE]);
    assert_eq!(integer_field(vm, b"paintCalls"), 1);
    assert_eq!(integer_field(vm, b"keyPressedCalls"), 0);
    let vm_scheduler = vm.session().scheduler();
    let handle = |name| {
        vm_scheduler
            .instance_object_field(canvas(vm), name, b"Ljavax/microedition/lcdui/Graphics;")
            .unwrap()
    };
    assert_ne!(handle(b"firstGraphics"), handle(b"secondGraphics"));
}

fn finish(vm: &mut MidletRuntime) {
    initial_frame(vm);
    keys(vm, &[KeyInput::Pressed(i32::from(b'1'))]);
    assert_eq!(integer_field(vm, b"firstKeyStates"), 0x100);
    assert_eq!(integer_field(vm, b"secondKeyStates"), 0);
    assert_eq!(integer_field(vm, b"keyPressedCalls"), 1);
    assert_eq!(vm.session().surface().pixels(), &[WHITE, RED, BLACK, GREEN]);

    keys(vm, &[KeyInput::Pressed(i32::from(b'*'))]);
    assert_eq!(vm.session().surface().pixels(), &[BLUE, RED, BLACK, GREEN]);
    assert_eq!(integer_field(vm, b"paintCalls"), 1);

    keys(vm, &[KeyInput::Pressed(i32::from(b'#'))]);
    assert_eq!(vm.session().surface().pixels(), &[BLUE, RED, BLACK, GREEN]);
    assert_eq!(integer_field(vm, b"paintCalls"), 2);
}

#[test]
fn game_canvas_blits_buffer_and_keeps_latched_key() {
    let mut vm = runtime();
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    keys(
        &mut vm,
        &[
            KeyInput::Pressed(i32::from(b'5')),
            KeyInput::Released(i32::from(b'5')),
        ],
    );
    finish(&mut vm);
}

#[test]
fn canvas_game_actions_agree_with_game_canvas_polling() {
    use std::io::Write;

    let entries: &[(&str, &[u8])] = &[
        (
            "CanvasKeysMidlet.class",
            include_bytes!("../fixtures/compiled/CanvasKeysMidlet.class"),
        ),
        (
            "GameKeysCanvas.class",
            include_bytes!("../fixtures/compiled/GameKeysCanvas.class"),
        ),
    ];
    let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
    for &(name, data) in entries {
        let (entry, config) = zip.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(data).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = zip.finish().unwrap();
    let open = || {
        MidletRuntime::new(
            &suite,
            b"CanvasKeysMidlet",
            Surface::new(4, 1, BLACK).unwrap(),
        )
        .unwrap()
    };
    let ready = || {
        let mut vm = open();
        vm.run(2_000).unwrap();
        vm.request_start().unwrap();
        vm.run(2_000).unwrap();
        assert_eq!(vm.state(), Some(MidletState::Active));
        assert_eq!(
            vm.session().scheduler().static_field(b"verified", b"I"),
            Some(Value::Int(1))
        );
        keys(
            &mut vm,
            &[KeyInput::Pressed(-1), KeyInput::Pressed(i32::from(b'2'))],
        );
        assert_eq!(integer_field(&vm, b"action"), 1);
        assert_eq!(integer_field(&vm, b"mask"), 1 << 1);
        vm
    };
    let mut vm = ready();
    let mut restored = ready();
    let scheduler = restored.session().scheduler();
    for name in [b"badAction".as_slice(), b"badKey"] {
        let error = scheduler
            .static_object_field(name, b"Ljava/lang/IllegalArgumentException;")
            .unwrap();
        assert_eq!(
            scheduler.exception_class_name(error),
            Some("java.lang.IllegalArgumentException")
        );
    }

    for runtime in [&mut vm, &mut restored] {
        keys(runtime, &[KeyInput::Released(-1)]);
        assert_eq!(integer_field(runtime, b"action"), 1);
        assert_eq!(integer_field(runtime, b"mask"), 1 << 1);
        keys(runtime, &[KeyInput::Released(i32::from(b'2'))]);
        assert_eq!(integer_field(runtime, b"action"), 1);
        assert_eq!(integer_field(runtime, b"mask"), 0);
        keys(runtime, &[KeyInput::Pressed(i32::from(b'0'))]);
        assert_eq!(integer_field(runtime, b"action"), 0);
        assert_eq!(integer_field(runtime, b"mask"), 0);
    }
}
