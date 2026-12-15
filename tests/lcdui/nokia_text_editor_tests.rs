// SPDX-License-Identifier: GPL-3.0-only

use std::io::Write;

use kilox::execution::{SchedulerRunStop, Value};
use kilox::host::{Point, PointerInput};
use kilox::session::{DeviceProfile, KeyInput, MidletRuntime, MidletState, TimedInput};
use kilox::surface::Surface;

const CLASS: &[u8] = b"NokiaUi16TextEditorProbe";

fn build_text_editor_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 TextEditor Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 TextEditor Probe, , NokiaUi16TextEditorProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16TextEditorProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16TextEditorProbe.class").as_slice(),
        ),
        (
            "NokiaUi16TextEditorCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16TextEditorCanvas.class").as_slice(),
        ),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(payload).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap()
}

fn start_probe_runtime() -> MidletRuntime {
    let jar = build_text_editor_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaTouch);
    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

fn probe_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(CLASS, field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected probe field {}: {other:?}",
            String::from_utf8_lossy(field)
        ),
    }
}

fn press_key(vm: &mut MidletRuntime, at_ns: u64, key_code: i32) {
    vm.enqueue_input(TimedInput {
        at_nanos: at_ns,
        key: KeyInput::Pressed(key_code),
    })
    .unwrap();
    let dt = at_ns.saturating_sub(vm.session().timeline().now_nanos());
    vm.drive(dt, 400_000).unwrap();
}

fn tap_point(vm: &mut MidletRuntime, at_ns: u64, x: i32, y: i32) {
    vm.enqueue_pointer(at_ns, PointerInput::Pressed(Point { x, y }))
        .unwrap();
    let dt = at_ns.saturating_sub(vm.session().timeline().now_nanos());
    vm.drive(dt, 400_000).unwrap();
    vm.enqueue_pointer(at_ns + 10_000_000, PointerInput::Released(Point { x, y }))
        .unwrap();
    vm.drive(10_000_000, 400_000).unwrap();
}

fn pixel_at(vm: &MidletRuntime, x: u32, y: u32) -> u32 {
    let surface = vm.session().surface();
    let (w, _) = surface.dimensions();
    surface.pixels()[(y * w + x) as usize]
}

fn count_color_in_rect(vm: &MidletRuntime, x0: u32, y0: u32, w: u32, h: u32, color: u32) -> usize {
    let surface = vm.session().surface();
    let (sw, _) = surface.dimensions();
    let pixels = surface.pixels();
    let mut count = 0;
    for y in y0..(y0 + h) {
        let row = (y * sw) as usize;
        for x in x0..(x0 + w) {
            if pixels[row + x as usize] == color {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn nokia_text_editor_overlay_pixels_z_order_selection_caret_and_visibility() {
    let mut vm = start_probe_runtime();
    assert_eq!(probe_int(&vm, b"gettersOk"), 1);

    // Canvas outside editors is solid green; primary editor (10..130, 10..58) has white bg & black text.
    assert_eq!(pixel_at(&vm, 200, 200), 0xff00_ff00);
    assert_eq!(pixel_at(&vm, 125, 50), 0xffff_ffff);
    let initial_black = count_color_in_rect(&vm, 10, 10, 120, 48, 0xff00_0000);
    assert!(
        initial_black > 20,
        "expected rendered text pixels in primary TextEditor, found {initial_black}"
    );

    // Focus primary editor via tap at end of text -> focus border & caret bar appear.
    let mut now = 20_000_000u64;
    tap_point(&mut vm, now, 120, 18);
    assert_eq!(probe_int(&vm, b"primaryFocused"), 1);
    assert_eq!(pixel_at(&vm, 10, 10), 0xffff_ff00); // highlight bg used for focus border
    let focused_black = count_color_in_rect(&vm, 10, 10, 120, 48, 0xff00_0000);
    assert!(
        focused_black > initial_black,
        "expected caret bar to add foreground pixels ({focused_black} vs {initial_black})"
    );

    // Select "BC" via control key -7 -> yellow highlight bg (0xFFFFFF00) and red highlight fg (0xFFCC0000).
    now += 30_000_000;
    press_key(&mut vm, now, -7);
    let yellow_sel = count_color_in_rect(&vm, 12, 12, 110, 20, 0xffff_ff00);
    let red_sel_text = count_color_in_rect(&vm, 12, 12, 110, 20, 0xffcc_0000);
    assert!(
        yellow_sel > 20,
        "expected selection highlight background pixels, found {yellow_sel}"
    );
    assert!(
        red_sel_text > 5,
        "expected selection highlight foreground text pixels, found {red_sel_text}"
    );

    // Z-order stage 1: show blue upperOverlay (z=5) over primary (z=2).
    now += 30_000_000;
    press_key(&mut vm, now, -6);
    assert_eq!(pixel_at(&vm, 70, 30), 0xff00_00ff);

    // Z-order stage 2: raise primary (z=10) above upperOverlay (z=5).
    now += 30_000_000;
    press_key(&mut vm, now, -6);
    assert_eq!(pixel_at(&vm, 70, 30), 0xffff_ffff);

    // Z-order stage 3: hide both via setVisible(false) -> green Canvas shows through.
    now += 30_000_000;
    press_key(&mut vm, now, -6);
    assert_eq!(pixel_at(&vm, 70, 30), 0xff00_ff00);
    assert_eq!(pixel_at(&vm, 15, 15), 0xff00_ff00);

    // Z-order stage 4: translucent blue (0x800000FF) background blends over green Canvas.
    now += 30_000_000;
    press_key(&mut vm, now, -6);
    let blended = pixel_at(&vm, 110, 45);
    let r = (blended >> 16) & 0xff;
    let g = (blended >> 8) & 0xff;
    let b = blended & 0xff;
    assert_eq!(
        r, 0,
        "unexpected red channel in blended pixel {blended:#010x}"
    );
    assert!(
        (100..=155).contains(&g) && (100..=155).contains(&b),
        "expected blended green+blue pixel, got {blended:#010x}"
    );
}

#[test]
fn nokia_text_editor_interactive_pointer_keys_constraints_and_uneditable() {
    let mut vm = start_probe_runtime();
    let mut now = 20_000_000u64;

    // 1. Tap near left edge of primary editor -> focuses it, moves caret to 0, consumes pointer.
    tap_point(&mut vm, now, 12, 18);
    assert_eq!(probe_int(&vm, b"primaryFocused"), 1);
    assert_eq!(probe_int(&vm, b"primaryCaret"), 0);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 0);

    // 2. Tap near right edge of primary editor -> moves caret to end (4), still consumed.
    now += 30_000_000;
    tap_point(&mut vm, now, 120, 18);
    assert_eq!(probe_int(&vm, b"primaryCaret"), 4);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 0);

    // 3. Type 'X' and '2' (verifying '2' inserts digit rather than acting as UP arrow), then backspace.
    let black_before = count_color_in_rect(&vm, 10, 10, 120, 48, 0xff00_0000);
    now += 30_000_000;
    press_key(&mut vm, now, 'X' as i32);
    now += 20_000_000;
    press_key(&mut vm, now, '2' as i32);
    assert_eq!(probe_int(&vm, b"primaryLen"), 6);
    assert_eq!(probe_int(&vm, b"primaryC4"), 'X' as i32);
    assert_eq!(probe_int(&vm, b"primaryC5"), '2' as i32);
    assert_eq!(probe_int(&vm, b"primaryCaret"), 6);
    assert_eq!(probe_int(&vm, b"canvasKeyCount"), 0);
    let black_after_type = count_color_in_rect(&vm, 10, 10, 120, 48, 0xff00_0000);
    assert!(black_after_type > black_before);

    // Backspace (-8) deletes '2'.
    now += 20_000_000;
    press_key(&mut vm, now, -8);
    assert_eq!(probe_int(&vm, b"primaryLen"), 5);
    assert_eq!(probe_int(&vm, b"primaryCaret"), 5);
    assert_eq!(probe_int(&vm, b"canvasKeyCount"), 0);
    let expected_mask = 1 | 4 | 32; // ACTION_CONTENT_CHANGE | ACTION_CARET_MOVE | ACTION_PAINT_REQUEST
    assert_eq!(probe_int(&vm, b"actionMask") & expected_mask, expected_mask);

    // 4. Arrow navigation & traverse-out actions.
    now += 20_000_000;
    press_key(&mut vm, now, -3); // LEFT
    assert_eq!(probe_int(&vm, b"primaryCaret"), 4);
    now += 20_000_000;
    press_key(&mut vm, now, -4); // RIGHT
    assert_eq!(probe_int(&vm, b"primaryCaret"), 5);
    now += 20_000_000;
    press_key(&mut vm, now, -1); // UP on top line -> ACTION_TRAVERSE_OUT_SCROLL_UP
    assert!(probe_int(&vm, b"traverseUpCount") >= 1);
    now += 20_000_000;
    press_key(&mut vm, now, -2); // DOWN on bottom line -> ACTION_TRAVERSE_OUT_SCROLL_DOWN
    assert!(probe_int(&vm, b"traverseDownCount") >= 1);

    // Multiline newline insertion.
    now += 20_000_000;
    press_key(&mut vm, now, '\n' as i32);
    assert_eq!(probe_int(&vm, b"primaryLen"), 6);
    assert_eq!(probe_int(&vm, b"primaryC5"), '\n' as i32);

    // 5. Numeric editor rejects 'a' and accepts '7'.
    now += 30_000_000;
    tap_point(&mut vm, now, 80, 92);
    assert_eq!(probe_int(&vm, b"primaryFocused"), 0);
    assert_eq!(probe_int(&vm, b"numericFocused"), 1);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 0);
    now += 20_000_000;
    press_key(&mut vm, now, 'a' as i32);
    assert_eq!(probe_int(&vm, b"numericLen"), 1);
    assert_eq!(probe_int(&vm, b"canvasKeyCount"), 0);
    now += 20_000_000;
    press_key(&mut vm, now, '7' as i32);
    assert_eq!(probe_int(&vm, b"numericLen"), 2);
    assert_eq!(probe_int(&vm, b"numericC0"), '1' as i32);
    assert_eq!(probe_int(&vm, b"numericC1"), '7' as i32);

    // 6. Uneditable editor rejects edits.
    now += 30_000_000;
    tap_point(&mut vm, now, 50, 130);
    assert_eq!(probe_int(&vm, b"readonlyFocused"), 1);
    now += 20_000_000;
    press_key(&mut vm, now, 'Z' as i32);
    assert_eq!(probe_int(&vm, b"readonlyLen"), 4);

    // 7. Tap outside all editors unfocuses and forwards pointer to Canvas.
    now += 30_000_000;
    tap_point(&mut vm, now, 200, 200);
    assert_eq!(probe_int(&vm, b"primaryFocused"), 0);
    assert_eq!(probe_int(&vm, b"numericFocused"), 0);
    assert_eq!(probe_int(&vm, b"readonlyFocused"), 0);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 1);
    assert_eq!(probe_int(&vm, b"lastCanvasPointerX"), 200);
    assert_eq!(probe_int(&vm, b"lastCanvasPointerY"), 200);
}

#[test]
fn nokia_virtual_keyboard_visibility_bounds_and_listener_notifications() {
    let mut vm = start_probe_runtime();
    let mut now = 20_000_000u64;

    // Initially hidden with zero bounds.
    assert_eq!(probe_int(&vm, b"vkbVisible"), 0);
    assert_eq!(probe_int(&vm, b"vkbX"), 0);
    assert_eq!(probe_int(&vm, b"vkbY"), 0);
    assert_eq!(probe_int(&vm, b"vkbW"), 0);
    assert_eq!(probe_int(&vm, b"vkbH"), 0);
    assert_eq!(probe_int(&vm, b"vkbShowCount"), 0);
    assert_eq!(probe_int(&vm, b"vkbHideCount"), 0);

    // Focusing an editable visible TextEditor shows VKB with valid bottom bounds & fires showNotify(SYSTEM_KEYBOARD).
    tap_point(&mut vm, now, 30, 20);
    assert_eq!(probe_int(&vm, b"vkbVisible"), 1);
    let x = probe_int(&vm, b"vkbX");
    let y = probe_int(&vm, b"vkbY");
    let w = probe_int(&vm, b"vkbW");
    let h = probe_int(&vm, b"vkbH");
    assert_eq!(x, 0);
    assert_eq!(w, 240);
    assert!(h > 0 && h <= 160, "unexpected VKB height {h}");
    assert_eq!(y + h, 320);
    assert_eq!(probe_int(&vm, b"vkbShowCount"), 1);
    assert_eq!(probe_int(&vm, b"vkbLastShowCat"), 2); // VirtualKeyboard.SYSTEM_KEYBOARD

    // Focusing UNEDITABLE TextEditor hides VKB and fires hideNotify(SYSTEM_KEYBOARD).
    now += 30_000_000;
    press_key(&mut vm, now, -10);
    assert_eq!(probe_int(&vm, b"readonlyFocused"), 1);
    assert_eq!(probe_int(&vm, b"vkbVisible"), 0);
    assert_eq!(probe_int(&vm, b"vkbW"), 0);
    assert_eq!(probe_int(&vm, b"vkbH"), 0);
    assert_eq!(probe_int(&vm, b"vkbHideCount"), 1);
    assert_eq!(probe_int(&vm, b"vkbLastHideCat"), 2);

    // Focusing editable TextEditor again shows VKB a second time.
    now += 30_000_000;
    tap_point(&mut vm, now, 30, 20);
    assert_eq!(probe_int(&vm, b"vkbVisible"), 1);
    assert_eq!(probe_int(&vm, b"vkbShowCount"), 2);

    // Tapping outside unfocuses and hides VKB.
    now += 30_000_000;
    tap_point(&mut vm, now, 200, 200);
    assert_eq!(probe_int(&vm, b"vkbVisible"), 0);
    assert_eq!(probe_int(&vm, b"vkbHideCount"), 2);
}

#[test]
fn nokia_text_editor_snapshot_roundtrip_preserves_state_and_accepts_input() {
    let jar = build_text_editor_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaTouch);
    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);

    let mut now = 20_000_000u64;
    tap_point(&mut vm, now, 120, 18);
    now += 20_000_000;
    press_key(&mut vm, now, '!' as i32);
    assert_eq!(probe_int(&vm, b"primaryLen"), 5);
    assert_eq!(probe_int(&vm, b"primaryC4"), '!' as i32);
    assert_eq!(probe_int(&vm, b"primaryCaret"), 5);
    assert_eq!(probe_int(&vm, b"primaryFocused"), 1);
    assert_eq!(probe_int(&vm, b"vkbVisible"), 1);
    let saved_pixels = vm.session().surface().pixels().to_vec();

    let snapshot = vm.save_snapshot().unwrap();
    let mut restored = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    restored.set_device_profile(DeviceProfile::NokiaTouch);
    restored.restore_snapshot(&snapshot).unwrap();

    assert_eq!(
        restored.session().surface().pixels(),
        saved_pixels.as_slice()
    );
    assert_eq!(probe_int(&restored, b"primaryLen"), 5);
    assert_eq!(probe_int(&restored, b"primaryC4"), '!' as i32);
    assert_eq!(probe_int(&restored, b"primaryCaret"), 5);
    assert_eq!(probe_int(&restored, b"primaryFocused"), 1);
    assert_eq!(probe_int(&restored, b"vkbVisible"), 1);

    // Continue typing after restore -> editor still receives keys and updates overlay pixels.
    now += 30_000_000;
    press_key(&mut restored, now, '?' as i32);
    assert_eq!(probe_int(&restored, b"primaryLen"), 6);
    assert_eq!(probe_int(&restored, b"primaryC5"), '?' as i32);
    assert_eq!(probe_int(&restored, b"primaryCaret"), 6);
    assert_ne!(
        restored.session().surface().pixels(),
        saved_pixels.as_slice()
    );

    // Tap outside after restore -> unfocuses, hides VKB, forwards pointer to Canvas.
    now += 30_000_000;
    tap_point(&mut restored, now, 210, 210);
    assert_eq!(probe_int(&restored, b"primaryFocused"), 0);
    assert_eq!(probe_int(&restored, b"vkbVisible"), 0);
    assert_eq!(probe_int(&restored, b"vkbHideCount"), 1);
    assert_eq!(probe_int(&restored, b"canvasPointerCount"), 1);
}
