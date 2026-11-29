// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end tests proving clean-room Java `classlib/` classes load on demand
//! and execute through Kilox's bytecode interpreter and generic NativeRegistry.

use kilox::{
    execution::{IntMachine, IntProgram, Step, Value},
    session::{KeyInput, MidletHeapProfile, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};

const CORE_PROOF_CLASS: &[u8] = include_bytes!("fixtures/compiled/ClasslibCoreProof.class");
const GAME_MIDLET_JAR: &[u8] = include_bytes!("fixtures/classlib-game-48_0.jar");

const BLACK: u32 = 0xff00_0000;
const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;

#[test]
fn classlib_runtime_and_date_execute_end_to_end() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[CORE_PROOF_CLASS],
        b"ClasslibCoreProof",
        b"verifyRuntimeAndDate",
        b"()I",
    )
    .expect("prepare bundle with on-demand Runtime and Date classlib classes");

    let mut machine = IntMachine::new(program);
    let mut returned = None;
    for _ in 0..20_000 {
        match machine.step() {
            Step::Returned(value) => {
                returned = Some(value);
                break;
            }
            Step::Advanced { .. } => {}
            other => panic!("unexpected VM step while executing classlib proof: {other:?}"),
        }
    }
    assert_eq!(returned, Some(42));
}

#[test]
fn classlib_tiled_layer_and_layer_manager_render_and_animate_pixels() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        GAME_MIDLET_JAR,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .expect("open MIDlet using on-demand TiledLayer and LayerManager");

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    // Confirm all in-Java API/bounds assertions passed.
    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1))
    );

    // Expected 4x4 frame:
    // Top-left 2x2 = RED (static tile 1)
    // Top-right 2x2 = GREEN (animated tile -1 -> tile 2)
    // Bottom-left 2x2 = BLACK (transparent tile 0)
    // Bottom-right 2x2 = BLUE (foreground Layer painted above background by LayerManager)
    #[rustfmt::skip]
    let expected_initial = [
        RED,   RED,   GREEN, GREEN,
        RED,   RED,   GREEN, GREEN,
        BLACK, BLACK, BLUE,  BLUE,
        BLACK, BLACK, BLUE,  BLUE,
    ];
    assert_eq!(vm.session().surface().pixels(), &expected_initial);

    // Press '1' to retarget animated tile -1 from GREEN (2) to RED (1) and repaint.
    let now = vm.session().timeline().now_nanos();
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(i32::from(b'1')),
    })
    .unwrap();
    vm.run(20_000).unwrap();

    #[rustfmt::skip]
    let expected_after_anim = [
        RED,   RED,   RED,  RED,
        RED,   RED,   RED,  RED,
        BLACK, BLACK, BLUE, BLUE,
        BLACK, BLACK, BLUE, BLUE,
    ];
    assert_eq!(vm.session().surface().pixels(), &expected_after_anim);
}
