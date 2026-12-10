// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end clean-room regression tests for MIDP 2.0 `TextBox`, `Gauge`,
//! `DateField`, and `CustomItem` wired into `Display`/`Form` rendering and input.

use kilox::execution::midp::*;
use kilox::{
    execution::{
        last_prepare_error_detail, last_runtime_error_detail, HostObjectHandle,
        SchedulerActivationError, Value,
    },
    session::{
        KeyInput, MidletError, MidletHeapProfile, MidletRuntime, MidletState, PointerInput,
        TimedInput,
    },
    surface::{Point, Surface},
};

const WIDGETS_JAR: &[u8] = include_bytes!("../fixtures/lcdui-widgets-48_0.jar");
const WHITE: u32 = 0xffff_ffff;
const GAUGE_FILL_INTERACTIVE: u32 = 0xff00_54a6;
const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn boot_probe(width: u32, height: u32) -> MidletRuntime {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        WIDGETS_JAR,
        None,
        1,
        Surface::new(width, height, WHITE).unwrap(),
        MidletHeapProfile::Large,
    )
    .unwrap_or_else(|err| panic!("{err:?}, {:?}", last_prepare_error_detail()));
    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(50_000)
        .unwrap_or_else(|err| panic!("{err:?}, {:?}", last_runtime_error_detail()));
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

fn activate_named_command(vm: &mut MidletRuntime, short_label: &str) {
    let target = units(short_label);
    let displayable = vm.session().scheduler().current_displayable().unwrap();
    let command = vm
        .session()
        .scheduler()
        .visible_commands()
        .find(|c| c.short_label == target.as_slice())
        .unwrap_or_else(|| panic!("missing command {short_label}"))
        .handle;
    vm.activate_command(displayable, command).unwrap();
    vm.run(50_000)
        .unwrap_or_else(|err| panic!("{err:?}, {:?}", last_runtime_error_detail()));
}

fn screen(vm: &MidletRuntime) -> &Surface {
    vm.session().presented_surface().unwrap()
}

fn count_color(surface: &Surface, color: u32) -> usize {
    surface.pixels().iter().filter(|&&p| p == color).count()
}

fn static_int(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(v)) => v,
        other => panic!(
            "expected int static field {:?}, got {other:?}",
            String::from_utf8_lossy(name)
        ),
    }
}

fn static_long(vm: &MidletRuntime, name: &[u8]) -> i64 {
    match vm.session().scheduler().static_field(name, b"J") {
        Some(Value::Long(v)) => v,
        other => panic!(
            "expected long static field {:?}, got {other:?}",
            String::from_utf8_lossy(name)
        ),
    }
}

fn instance_handle(vm: &MidletRuntime, name: &[u8], descriptor: &[u8]) -> HostObjectHandle {
    let scheduler = vm.session().scheduler();
    scheduler
        .instance_object_field(scheduler.launch_receiver().unwrap(), name, descriptor)
        .unwrap_or_else(|| {
            panic!(
                "missing instance object {:?}",
                String::from_utf8_lossy(name)
            )
        })
}

#[test]
fn text_box_renders_masks_edits_and_validates_constraints() {
    let mut vm = boot_probe(120, 120);

    let tb = vm
        .session()
        .scheduler()
        .visible_text_box()
        .expect("visible TextBox");
    assert_eq!(tb.label, Some(units("Name").as_slice()));
    assert_eq!(tb.text, Some(units("A").as_slice()));
    assert_eq!(tb.max_size, 6);
    let tb_handle = tb.handle;
    let initial_pixels = screen(&vm).pixels().to_vec();
    assert!(initial_pixels.iter().any(|&p| p != WHITE));

    // Direct keypad typing ('B', 'C', then Backspace) updates TextBox text & pixels.
    vm.enqueue_input(TimedInput {
        at_nanos: 1_000_000,
        key: KeyInput::Pressed(i32::from(b'B')),
    })
    .unwrap();
    vm.enqueue_input(TimedInput {
        at_nanos: 2_000_000,
        key: KeyInput::Pressed(i32::from(b'C')),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        Some(units("ABC").as_slice())
    );
    let after_abc = screen(&vm).pixels().to_vec();
    assert_ne!(after_abc, initial_pixels);

    vm.enqueue_input(TimedInput {
        at_nanos: 6_000_000,
        key: KeyInput::Pressed(8),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        Some(units("AB").as_slice())
    );

    // Host edit_text_box validates capacity and commits valid edits.
    assert!(matches!(
        vm.edit_text_box(tb_handle, &units("TOO_LONG")),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    ));
    assert_eq!(vm.edit_text_box(tb_handle, &units("KILOX")), Ok(true));
    assert_eq!(vm.edit_text_box(tb_handle, &units("KILOX")), Ok(false));
    vm.run(20_000).unwrap();
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        Some(units("KILOX").as_slice())
    );
    let plaintext_pixels = screen(&vm).pixels().to_vec();

    // PASSWORD masks rendered output and hides plaintext from visible_text_box().
    activate_named_command(&mut vm, "Mask");
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        None
    );
    let masked_pixels = screen(&vm).pixels().to_vec();
    assert_ne!(masked_pixels, plaintext_pixels);

    // NUMERIC | UNEDITABLE rejects both keypad input and host edit_text_box().
    activate_named_command(&mut vm, "Lock");
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        Some(units("123").as_slice())
    );
    assert!(matches!(
        vm.edit_text_box(tb_handle, &units("456")),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    ));
    vm.enqueue_input(TimedInput {
        at_nanos: 12_000_000,
        key: KeyInput::Pressed(i32::from(b'9')),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(
        vm.session().scheduler().visible_text_box().unwrap().text,
        Some(units("123").as_slice())
    );
    assert_eq!(static_int(&vm, b"commandCount"), 2);
}

#[test]
fn gauge_date_field_and_custom_item_render_interact_and_notify() {
    let mut vm = boot_probe(160, 240);
    // Switch from TextBox to Form containing Gauge, indefinite Gauge, DateField, and CustomItem.
    activate_named_command(&mut vm, "Switch");
    // Run additional pump slices so CustomItem showNotify -> measure -> Form paint -> CustomItem paint all complete.
    vm.run(50_000).unwrap();

    // --- CustomItem initial showNotify, measure, sizeChanged, clipped paint ---
    assert_eq!(static_int(&vm, b"showCount"), 1);
    assert_eq!(static_int(&vm, b"hideCount"), 0);
    assert_eq!(static_int(&vm, b"sizedW"), 40);
    assert_eq!(static_int(&vm, b"sizedH"), 24);
    assert!(static_int(&vm, b"paintCount") >= 1);
    // ColorBoxItem overdraws (-10, -10, w+20, h+20), so exactly 40 * 24 = 960 RED pixels proves strict slot clipping.
    assert_eq!(count_color(screen(&vm), RED), 40 * 24);

    // --- Gauge visual fill + keypad stepping + guest setValue dirtying + ItemStateListener ---
    let initial_fill = count_color(screen(&vm), GAUGE_FILL_INTERACTIVE);
    assert!(
        initial_fill > 0,
        "interactive Gauge value=2/10 should render filled bar pixels"
    );

    // Right (-4) steps interactive Gauge 2 -> 3 and fires ItemStateListener.
    vm.enqueue_input(TimedInput {
        at_nanos: 1_000_000,
        key: KeyInput::Pressed(-4),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(static_int(&vm, b"lastGaugeValue"), 3);
    let fill_at_3 = count_color(screen(&vm), GAUGE_FILL_INTERACTIVE);
    assert!(
        fill_at_3 > initial_fill,
        "Gauge fill should grow from 2/10 to 3/10"
    );

    // Left (-3) steps interactive Gauge 3 -> 2.
    vm.enqueue_input(TimedInput {
        at_nanos: 7_000_000,
        key: KeyInput::Pressed(-3),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(static_int(&vm, b"lastGaugeValue"), 2);

    // Guest Gauge.setValue(8) marks Form dirty via LcduiBridge.notifyItemDirty and repaints.
    activate_named_command(&mut vm, "G8");
    let fill_at_8 = count_color(screen(&vm), GAUGE_FILL_INTERACTIVE);
    assert!(
        fill_at_8 > fill_at_3 * 2,
        "Gauge fill at 8/10 should exceed 2x fill at 3/10"
    );

    // Host set_gauge_value updates interactive gauge and rejects non-interactive indefinite gauge.
    let g_handle = instance_handle(
        &vm,
        b"interactiveGauge",
        b"Ljavax/microedition/lcdui/Gauge;",
    );
    let ind_handle = instance_handle(&vm, b"indefiniteGauge", b"Ljavax/microedition/lcdui/Gauge;");
    assert!(matches!(
        vm.set_gauge_value(ind_handle, 1),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    ));
    assert_eq!(vm.set_gauge_value(g_handle, 9), Ok(true));
    vm.run(50_000).unwrap();
    assert_eq!(static_int(&vm, b"lastGaugeValue"), 9);

    // --- DateField rendering, guest setDate dirtying, and host edit_date_field ---
    let before_date_pixels = screen(&vm).pixels().to_vec();
    activate_named_command(&mut vm, "D0");
    let after_d0_pixels = screen(&vm).pixels().to_vec();
    assert_ne!(
        after_d0_pixels, before_date_pixels,
        "DateField.setDate(0) must repaint formatted timestamp"
    );

    let df_handle = instance_handle(&vm, b"dateField", b"Ljavax/microedition/lcdui/DateField;");
    assert_eq!(vm.edit_date_field(df_handle, Some(86_400_000)), Ok(true));
    vm.run(50_000).unwrap();
    assert_eq!(static_long(&vm, b"lastDateMillis"), 86_400_000);
    assert_eq!(static_int(&vm, b"dateWasNull"), 0);
    assert_ne!(screen(&vm).pixels(), after_d0_pixels.as_slice());

    assert_eq!(vm.edit_date_field(df_handle, None), Ok(true));
    vm.run(50_000).unwrap();
    assert_eq!(static_int(&vm, b"dateWasNull"), 1);

    // --- CustomItem keyPressed -> repaint() (green 40x24 = 960 pixels) ---
    vm.enqueue_input(TimedInput {
        at_nanos: 13_000_000,
        key: KeyInput::Pressed(53),
    })
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(static_int(&vm, b"lastKeyCode"), 53);
    assert_eq!(count_color(screen(&vm), RED), 0);
    assert_eq!(count_color(screen(&vm), GREEN), 40 * 24);

    // --- CustomItem pointerPressed -> local coordinate translation + invalidate() -> re-measure (40x30 = 1200 BLUE pixels) ---
    let (w, h) = screen(&vm).dimensions();
    let (slot_x, slot_y) = (0..h)
        .find_map(|y| {
            (0..w)
                .find(|&x| screen(&vm).pixels()[(y * w + x) as usize] == GREEN)
                .map(|x| (x as i32, y as i32))
        })
        .expect("CustomItem green rect on screen");
    vm.enqueue_pointer(
        20_000_000,
        PointerInput::Pressed(Point {
            x: slot_x + 5,
            y: slot_y + 7,
        }),
    )
    .unwrap();
    vm.drive(5_000_000, 50_000).unwrap();
    assert_eq!(static_int(&vm, b"lastPtrX"), 5);
    assert_eq!(static_int(&vm, b"lastPtrY"), 7);
    assert_eq!(static_int(&vm, b"sizedW"), 40);
    assert_eq!(static_int(&vm, b"sizedH"), 30);
    assert_eq!(count_color(screen(&vm), BLUE), 40 * 30);

    // --- Leaving Form triggers CustomItem.hideNotify() ---
    activate_named_command(&mut vm, "Switch");
    assert_eq!(static_int(&vm, b"hideCount"), 1);
}
