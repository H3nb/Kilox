// SPDX-License-Identifier: GPL-3.0-only

use std::io::Write;
use std::sync::{Arc, Mutex};

use kilox::execution::{SchedulerRunStop, Value};
use kilox::host::{DeviceFeedback, HostClipboard, MultiPointerInput, Point, PointerInput};
use kilox::session::{DeviceProfile, MidletRuntime, MidletState};
use kilox::surface::Surface;

const CLASS: &[u8] = b"NokiaUi20Probe";

fn build_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 2.0 Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 2.0 Probe, , NokiaUi20Probe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi20Probe.class",
            include_bytes!("../fixtures/compiled/NokiaUi20Probe.class").as_slice(),
        ),
        (
            "NokiaUi20Canvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi20Canvas.class").as_slice(),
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

#[derive(Default, Debug)]
struct FeedbackLog {
    lights: Vec<(u8, u8)>,
    flashes: Vec<u64>,
    vibras: Vec<(u8, u64)>,
    stops: usize,
    allow_vibra: bool,
}

struct RecordingFeedback(Arc<Mutex<FeedbackLog>>);

impl DeviceFeedback for RecordingFeedback {
    fn set_lights(&self, light: u8, level: u8) {
        self.0.lock().unwrap().lights.push((light, level));
    }

    fn flash_lights(&self, duration_ms: u64) {
        self.0.lock().unwrap().flashes.push(duration_ms);
    }

    fn start_vibra(&self, frequency: u8, duration_ms: u64) -> bool {
        let mut log = self.0.lock().unwrap();
        log.vibras.push((frequency, duration_ms));
        log.allow_vibra
    }

    fn stop_vibra(&self) {
        self.0.lock().unwrap().stops += 1;
    }
}

struct RecordingClipboard(Arc<Mutex<Vec<String>>>);

impl HostClipboard for RecordingClipboard {
    fn copy_text(&self, text: &str) {
        self.0.lock().unwrap().push(text.to_owned());
    }
}

fn static_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(CLASS, field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected field {}: {other:?}",
            String::from_utf8_lossy(field)
        ),
    }
}

#[test]
fn nokia_ui_1_to_2_non_os_graphics_sound_feedback_clipboard_and_text_editor() {
    let jar = build_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);

    let feedback_log = Arc::new(Mutex::new(FeedbackLog {
        allow_vibra: true,
        ..FeedbackLog::default()
    }));
    let clipboard_log = Arc::new(Mutex::new(Vec::new()));
    vm.set_device_feedback(RecordingFeedback(Arc::clone(&feedback_log)));
    vm.set_clipboard(RecordingClipboard(Arc::clone(&clipboard_log)));

    // Advance virtual time 3 seconds before startApp so inactivity time reads 3s before reset.
    vm.drive(3_000_000_000, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    for field in [
        b"directGraphicsOk".as_slice(),
        b"directFontOk".as_slice(),
        b"soundOk".as_slice(),
        b"deviceFeedbackOk".as_slice(),
        b"clipboardOk".as_slice(),
        b"textEditorOk".as_slice(),
        b"osStubsOk".as_slice(),
    ] {
        assert_eq!(
            static_int(&vm, field),
            42,
            "failed check: {}",
            String::from_utf8_lossy(field)
        );
    }

    // Verify DeviceControl inactivity timer driven by virtual clock.
    assert_eq!(static_int(&vm, b"inactivityBeforeReset"), 3);
    assert_eq!(static_int(&vm, b"inactivityAfterReset"), 0);

    // Verify DeviceFeedback and HostClipboard host callbacks received guest calls.
    let fb = feedback_log.lock().unwrap();
    assert_eq!(fb.lights, vec![(0, 80)]);
    assert_eq!(fb.flashes, vec![250]);
    assert_eq!(fb.vibras, vec![(60, 120)]);
    assert_eq!(fb.stops, 1);
    assert_eq!(vm.session().backlight_level(), Some(80));
    drop(fb);

    let clip = clipboard_log.lock().unwrap();
    assert_eq!(*clip, vec!["Kilox Nokia 2.0".to_owned()]);
    drop(clip);

    // Non-touch NokiaS40 must honestly report 0 pointers, unsupported gestures, and reject registration.
    assert_eq!(static_int(&vm, b"capabilityMaxPointers"), 0);
    assert_eq!(static_int(&vm, b"capabilityGesturesSupported"), 0);
    assert_eq!(static_int(&vm, b"gestureRegisteredOk"), 0);
}

#[test]
fn nokia_touch_multitouch_and_gestures_tap_long_press_drag_drop_flick_and_pinch() {
    let jar = build_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaTouch);

    vm.run(100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    // NokiaTouch reports 4 simultaneous pointers and full gesture support.
    assert_eq!(static_int(&vm, b"capabilityMaxPointers"), 4);
    assert_eq!(static_int(&vm, b"capabilityGesturesSupported"), 1);
    assert_eq!(static_int(&vm, b"gestureRegisteredOk"), 1);

    let mut now = 10_000_000u64; // 10 ms
    let send = |vm: &mut MidletRuntime, at_ns: u64, pointer_id: i32, pointer: PointerInput| {
        vm.enqueue_multi_pointer(
            at_ns,
            MultiPointerInput {
                pointer_id,
                pointer,
            },
        )
        .unwrap();
        let cur = vm.session().timeline().now_nanos();
        let dt = at_ns.saturating_sub(cur);
        vm.drive(dt, 200_000).unwrap();
    };

    // 1. Tap at (20, 20) -> quick release at 50 ms.
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 20, y: 20 }),
    );
    now += 40_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 21, y: 20 }),
    );
    assert_eq!(
        static_int(&vm, b"tapCount"),
        1,
        "multipoint={}, canvas={}, start={}, end={}, p0=({}, {}, {})",
        static_int(&vm, b"multipointEvents"),
        static_int(&vm, b"canvasPointerEvents"),
        static_int(&vm, b"startRecogCount"),
        static_int(&vm, b"endRecogCount"),
        static_int(&vm, b"lastP0State"),
        static_int(&vm, b"lastP0X"),
        static_int(&vm, b"lastP0Y"),
    );
    assert_eq!(static_int(&vm, b"canvasPointerEvents"), 2);

    // 2. Long press at (30, 30) held for 600 ms (> 500 ms interval).
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 30, y: 30 }),
    );
    now += 600_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 30, y: 30 }),
    );
    assert_eq!(static_int(&vm, b"longPressCount"), 1);

    // 3. Slow drag + drop (> 500 ms so not a flick).
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 10, y: 10 }),
    );
    now += 300_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Dragged(Point { x: 40, y: 10 }),
    );
    now += 300_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 45, y: 10 }),
    );
    assert!(static_int(&vm, b"dragCount") >= 1);
    assert_eq!(static_int(&vm, b"dropCount"), 1);

    // 4. Fast flick: 100 px in 100 ms = 1000 px/s (>= 250 px/s threshold).
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 10, y: 50 }),
    );
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Dragged(Point { x: 60, y: 50 }),
    );
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 110, y: 50 }),
    );
    assert_eq!(static_int(&vm, b"flickCount"), 1);
    assert!(static_int(&vm, b"flickSpeed") >= 900);

    // 5. Two-finger pinch & MultipointTouch live coordinates!
    // Pointer 0 at (40, 100), Pointer 1 at (60, 100) -> starting distance 20, center (50, 100).
    // Drag Pointer 1 to (100, 100) -> current distance 60, delta +40, center (70, 100).
    let canvas_events_before_pinch = static_int(&vm, b"canvasPointerEvents");
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 40, y: 100 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        1,
        PointerInput::Pressed(Point { x: 60, y: 100 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        1,
        PointerInput::Dragged(Point { x: 100, y: 100 }),
    );

    // Verify MultipointTouch live states & coordinates for BOTH fingers simultaneously.
    assert_eq!(static_int(&vm, b"lastP0State"), 1); // POINTER_PRESSED
    assert_eq!(static_int(&vm, b"lastP0X"), 40);
    assert_eq!(static_int(&vm, b"lastP0Y"), 100);
    assert_eq!(static_int(&vm, b"lastP1State"), 3); // POINTER_DRAGGED
    assert_eq!(static_int(&vm, b"lastP1X"), 100);
    assert_eq!(static_int(&vm, b"lastP1Y"), 100);

    // Verify pinch gesture event metrics.
    assert_eq!(static_int(&vm, b"pinchCount"), 1);
    assert_eq!(static_int(&vm, b"pinchStartDist"), 20);
    assert_eq!(static_int(&vm, b"pinchCurrentDist"), 60);
    assert_eq!(static_int(&vm, b"pinchDeltaDist"), 40);
    assert_eq!(static_int(&vm, b"pinchCenterX"), 70);
    assert_eq!(static_int(&vm, b"pinchCenterY"), 100);

    // Release both fingers.
    now += 20_000_000;
    send(
        &mut vm,
        now,
        1,
        PointerInput::Released(Point { x: 100, y: 100 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 40, y: 100 }),
    );

    assert_eq!(static_int(&vm, b"lastP0State"), 2); // POINTER_RELEASED
    assert_eq!(static_int(&vm, b"lastP1State"), 2); // POINTER_RELEASED
                                                    // Only pointer 0 (press + release = 2 events) triggered Canvas.pointer*, NOT pointer 1!
    assert_eq!(
        static_int(&vm, b"canvasPointerEvents"),
        canvas_events_before_pinch + 2
    );
    assert!(static_int(&vm, b"startRecogCount") >= 6);
    assert_eq!(
        static_int(&vm, b"startRecogCount"),
        static_int(&vm, b"endRecogCount")
    );
}

#[test]
fn nokia_ui_11_draw_polygon_copy_area_alpha_and_full_canvas_mode() {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.1 Fixes Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.1 Fixes Probe, , NokiaUi11FixesProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi11FixesProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi11FixesProbe.class").as_slice(),
        ),
        (
            "NokiaUi11FullCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi11FullCanvas.class").as_slice(),
        ),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(payload).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = archive.finish().unwrap();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);
    vm.run(100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    let scheduler = vm.session().scheduler();
    for field in [
        b"drawPolygonOk".as_slice(),
        b"copyAreaAlphaOk".as_slice(),
        b"fullCanvasModeOk".as_slice(),
        b"createImageBytesOk".as_slice(),
        b"bytePixelsOk".as_slice(),
    ] {
        assert_eq!(
            scheduler.static_field_for_class(b"NokiaUi11FixesProbe", field, b"I"),
            Some(Value::Int(42)),
            "failed check: {}",
            String::from_utf8_lossy(field)
        );
    }
}

#[test]
fn nokia_ui_16_gestures_default_zone_held_long_press_pinch_and_custom_item() {
    use kilox::session::{KeyInput, TimedInput};

    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 Gestures Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 Gestures Probe, , NokiaUi16GesturesProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16GesturesProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16GesturesProbe.class").as_slice(),
        ),
        (
            "NokiaUi16GesturesCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16GesturesCanvas.class").as_slice(),
        ),
        (
            "NokiaUi16GesturesCustomItem.class",
            include_bytes!("../fixtures/compiled/NokiaUi16GesturesCustomItem.class").as_slice(),
        ),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(payload).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = archive.finish().unwrap();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaTouch);
    vm.run(100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    let g_int = |vm: &MidletRuntime, field: &[u8]| match vm
        .session()
        .scheduler()
        .static_field_for_class(b"NokiaUi16GesturesProbe", field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("field {}: {other:?}", String::from_utf8_lossy(field)),
    };

    assert_eq!(g_int(&vm, b"mptVersionOk"), 1);
    assert_eq!(g_int(&vm, b"longPressRepeatedSupported"), 1);
    assert_eq!(g_int(&vm, b"defaultZonePresent"), 1);

    let mut now = 10_000_000u64;
    let send = |vm: &mut MidletRuntime, at_ns: u64, pointer_id: i32, pointer: PointerInput| {
        vm.enqueue_multi_pointer(
            at_ns,
            MultiPointerInput {
                pointer_id,
                pointer,
            },
        )
        .unwrap();
        let dt = at_ns.saturating_sub(vm.session().timeline().now_nanos());
        vm.drive(dt, 200_000).unwrap();
    };

    // 1. Default zone receives TAP without explicit register().
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 40, y: 40 }),
    );
    now += 40_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 40, y: 40 }),
    );
    assert_eq!(g_int(&vm, b"canvasTapCount"), 1);
    assert_eq!(g_int(&vm, b"canvasZoneWasDefault"), 1);

    // 2. Explicitly registering defaultZone must NOT cause duplicate TAP delivery.
    now += 20_000_000;
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(49),
    })
    .unwrap();
    let dt = now.saturating_sub(vm.session().timeline().now_nanos());
    vm.drive(dt, 200_000).unwrap();
    assert_eq!(g_int(&vm, b"defaultZoneExplicitRegisterOk"), 1);
    now += 20_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 45, y: 45 }),
    );
    now += 40_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 45, y: 45 }),
    );
    assert_eq!(g_int(&vm, b"canvasTapCount"), 2);

    // 3. Pinch press+release without prior drag must NOT emit a false GESTURE_TAP.
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 50, y: 80 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        1,
        PointerInput::Pressed(Point { x: 90, y: 80 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        1,
        PointerInput::Released(Point { x: 90, y: 80 }),
    );
    now += 20_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 50, y: 80 }),
    );
    assert_eq!(g_int(&vm, b"canvasTapCount"), 2);

    // 4. Held GESTURE_LONG_PRESS + GESTURE_LONG_PRESS_REPEATED fire BEFORE release.
    now += 50_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 60, y: 60 }),
    );
    now += 350_000_000; // > 300ms longPressTimeInterval
    vm.drive(350_000_000, 200_000).unwrap();
    assert_eq!(g_int(&vm, b"canvasLongPressCount"), 1);
    now += 350_000_000; // repeat interval while still held
    vm.drive(350_000_000, 200_000).unwrap();
    assert!(g_int(&vm, b"canvasLongPressRepeatedCount") >= 1);
    now += 20_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 60, y: 60 }),
    );
    // Release after held long-press must NOT emit TAP or a second LONG_PRESS.
    assert_eq!(g_int(&vm, b"canvasTapCount"), 2);
    assert_eq!(g_int(&vm, b"canvasLongPressCount"), 1);

    // 5. Switch to Form with CustomItem and verify gesture dispatch on CustomItem.
    now += 20_000_000;
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(50),
    })
    .unwrap();
    let dt = now.saturating_sub(vm.session().timeline().now_nanos());
    vm.drive(dt, 200_000).unwrap();
    now += 40_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Pressed(Point { x: 20, y: 20 }),
    );
    now += 40_000_000;
    send(
        &mut vm,
        now,
        0,
        PointerInput::Released(Point { x: 20, y: 20 }),
    );
    assert_eq!(g_int(&vm, b"customTapCount"), 1);
    assert!(g_int(&vm, b"customPointerEvents") >= 2);
}
