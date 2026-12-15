// SPDX-License-Identifier: GPL-3.0-only

use std::io::Write;
use std::sync::{Arc, Mutex};

use kilox::execution::{SchedulerRunStop, Value};
use kilox::host::{DeviceFeedback, Point, PointerInput};
use kilox::session::{DeviceProfile, KeyInput, MidletRuntime, MidletState, TimedInput};
use kilox::surface::Surface;

const CLASS: &[u8] = b"NokiaUi16CategoryTactileProbe";

fn build_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 CategoryBar & TactileFeedback Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: CategoryTactileProbe, , NokiaUi16CategoryTactileProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16CategoryTactileProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16CategoryTactileProbe.class").as_slice(),
        ),
        (
            "NokiaUi16CategoryTactileCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16CategoryTactileCanvas.class").as_slice(),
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

type VibraLog = Arc<Mutex<Vec<(u8, u64)>>>;

struct RecordingFeedback(VibraLog);

impl DeviceFeedback for RecordingFeedback {
    fn start_vibra(&self, frequency: u8, duration_ms: u64) -> bool {
        self.0.lock().unwrap().push((frequency, duration_ms));
        true
    }
}

fn start_probe_runtime(profile: DeviceProfile, feedback: Option<VibraLog>) -> MidletRuntime {
    let jar = build_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(profile);
    if let Some(log) = feedback {
        vm.set_device_feedback(RecordingFeedback(log));
    }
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
fn nokia_tactile_feedback_support_direct_pulses_priority_areas_and_removal() {
    // 1. Without a host DeviceFeedback adapter, isTouchFeedbackSupported() returns false
    //    and directFeedback() is a safe no-op that still validates styles.
    let mut no_fb = start_probe_runtime(DeviceProfile::NokiaTouch, None);
    assert_eq!(probe_int(&no_fb, b"tactileSupported"), 0);
    assert_eq!(probe_int(&no_fb, b"tactileValidationOk"), 1);
    press_key(&mut no_fb, 20_000_000, '1' as i32);
    assert_eq!(probe_int(&no_fb, b"directValidationOk"), 1);

    // 2. Non-touch NokiaS40 honestly reports false even with a host DeviceFeedback adapter.
    let s40_log = Arc::new(Mutex::new(Vec::new()));
    let s40 = start_probe_runtime(DeviceProfile::NokiaS40, Some(Arc::clone(&s40_log)));
    assert_eq!(probe_int(&s40, b"tactileSupported"), 0);
    assert_eq!(probe_int(&s40, b"propCategoryBarState"), 0);

    // 3. NokiaTouch with DeviceFeedback adapter reports true and records distinct haptic pulses.
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut vm = start_probe_runtime(DeviceProfile::NokiaTouch, Some(Arc::clone(&log)));
    assert_eq!(probe_int(&vm, b"tactileSupported"), 1);
    assert_eq!(probe_int(&vm, b"tactileValidationOk"), 1);

    let mut now = 20_000_000u64;
    press_key(&mut vm, now, '1' as i32);
    assert_eq!(probe_int(&vm, b"directValidationOk"), 1);
    {
        let mut events = log.lock().unwrap();
        assert_eq!(*events, vec![(100, 25), (50, 12)]);
        events.clear();
    }

    // Tap inside Area 1 only (30, 100) -> BASIC pulse, AND pointerPressed delivered to Canvas!
    now += 30_000_000;
    tap_point(&mut vm, now, 30, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 1);
    assert_eq!(probe_int(&vm, b"lastPointerX"), 30);
    assert_eq!(probe_int(&vm, b"lastPointerY"), 100);
    assert_eq!(*log.lock().unwrap(), vec![(100, 25)]);
    log.lock().unwrap().clear();

    // Tap inside overlap of Area 1 & Area 2 (80, 100) -> Area 1 (BASIC) has initial priority.
    now += 30_000_000;
    tap_point(&mut vm, now, 80, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 2);
    assert_eq!(*log.lock().unwrap(), vec![(100, 25)]);
    log.lock().unwrap().clear();

    // Move Area 2 to first priority (key '2') -> overlap tap now triggers SENSITIVE pulse!
    now += 30_000_000;
    press_key(&mut vm, now, '2' as i32);
    now += 30_000_000;
    tap_point(&mut vm, now, 80, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 3);
    assert_eq!(probe_int(&vm, b"lastPointerX"), 80);
    assert_eq!(*log.lock().unwrap(), vec![(50, 12)]);
    log.lock().unwrap().clear();

    // Move Area 1 back to first priority (key '3') -> overlap tap triggers BASIC pulse again!
    now += 30_000_000;
    press_key(&mut vm, now, '3' as i32);
    now += 30_000_000;
    tap_point(&mut vm, now, 80, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 4);
    assert_eq!(*log.lock().unwrap(), vec![(100, 25)]);
    log.lock().unwrap().clear();

    // Unregister Area 1 (key '4') -> (30, 100) no longer pulses; (80, 100) falls through to Area 2.
    now += 30_000_000;
    press_key(&mut vm, now, '4' as i32);
    now += 30_000_000;
    tap_point(&mut vm, now, 30, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 5);
    assert!(log.lock().unwrap().is_empty());

    now += 30_000_000;
    tap_point(&mut vm, now, 80, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 6);
    assert_eq!(*log.lock().unwrap(), vec![(50, 12)]);
    log.lock().unwrap().clear();

    // Remove all feedback areas for Canvas (key '5') -> neither Area 2 nor Area 3 fires.
    now += 30_000_000;
    press_key(&mut vm, now, '5' as i32);
    now += 30_000_000;
    tap_point(&mut vm, now, 80, 100);
    now += 30_000_000;
    tap_point(&mut vm, now, 190, 100);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 8);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn nokia_category_bar_visual_overlay_touch_selection_back_key_and_visibility() {
    let mut vm = start_probe_runtime(DeviceProfile::NokiaTouch, None);

    // Honest capability reporting & positive static metrics on NokiaTouch.
    assert_eq!(probe_int(&vm, b"propCategoryBarState"), 1);
    assert!(probe_int(&vm, b"maxElements") > 0);
    assert_eq!(probe_int(&vm, b"bboxX"), 0);
    assert_eq!(probe_int(&vm, b"bboxY"), 0);
    assert_eq!(probe_int(&vm, b"bboxW"), 240);
    assert_eq!(probe_int(&vm, b"bboxH"), 36);
    assert_eq!(probe_int(&vm, b"bgBestW"), 240);
    assert_eq!(probe_int(&vm, b"bgBestH"), 36);
    assert!(probe_int(&vm, b"iconBestW") > 0);
    assert!(probe_int(&vm, b"iconBestH") > 0);
    assert_eq!(probe_int(&vm, b"barMetricsValidationOk"), 1);

    // Initially hidden: top region is pure Canvas green, and Back softkey (-7) reaches Canvas.
    assert_eq!(probe_int(&vm, b"barVisible"), 0);
    assert_eq!(
        count_color_in_rect(&vm, 0, 0, 240, 36, 0xff00_ff00),
        240 * 36
    );
    let mut now = 20_000_000u64;
    press_key(&mut vm, now, -7);
    assert_eq!(probe_int(&vm, b"canvasKeyCount"), 1);
    assert_eq!(probe_int(&vm, b"lastCanvasKey"), -7);
    assert_eq!(probe_int(&vm, b"listenerCount"), 0);

    // Show CategoryBar (key '6'): distinct highlight, background, icon, and label pixels appear.
    now += 30_000_000;
    press_key(&mut vm, now, '6' as i32);
    assert_eq!(probe_int(&vm, b"barVisible"), 1);
    assert_eq!(probe_int(&vm, b"barSelectedIndex"), 0);
    // Canvas area below the bar remains solid green.
    assert_eq!(pixel_at(&vm, 120, 60), 0xff00_ff00);
    // Cell 0 (0..80) has highlight blue, selected yellow icon, and white label pixels.
    assert!(count_color_in_rect(&vm, 0, 0, 80, 35, 0xff22_66ee) > 500);
    assert_eq!(count_color_in_rect(&vm, 0, 0, 80, 35, 0xffff_ff00), 100);
    assert!(count_color_in_rect(&vm, 0, 0, 80, 35, 0xffff_ffff) > 10);
    // Cell 1 (80..160) has navy background, unselected cyan icon, and white label pixels.
    assert!(count_color_in_rect(&vm, 80, 0, 80, 35, 0xff10_2040) > 500);
    assert_eq!(count_color_in_rect(&vm, 80, 0, 80, 35, 0xff00_ffff), 100);
    assert!(count_color_in_rect(&vm, 80, 0, 80, 35, 0xffff_ffff) > 10);

    // Tap element 1 at (120, 18): updates selection, repaints highlight & icons,
    // fires ElementListener.notifyElementSelected(bar, 1), and consumes pointer event.
    now += 30_000_000;
    tap_point(&mut vm, now, 120, 18);
    assert_eq!(probe_int(&vm, b"barSelectedIndex"), 1);
    assert_eq!(probe_int(&vm, b"listenerCount"), 1);
    assert_eq!(probe_int(&vm, b"lastSelectedIndex"), 1);
    assert_eq!(probe_int(&vm, b"lastBarMatched"), 1);
    assert_eq!(probe_int(&vm, b"canvasPointerCount"), 0);
    // Highlight moved from cell 0 to cell 1, and icons swapped between selected/unselected.
    assert!(count_color_in_rect(&vm, 80, 0, 80, 35, 0xff22_66ee) > 500);
    assert_eq!(count_color_in_rect(&vm, 80, 0, 80, 35, 0xffff_8800), 100);
    assert!(count_color_in_rect(&vm, 0, 0, 80, 35, 0xff10_2040) > 500);
    assert_eq!(count_color_in_rect(&vm, 0, 0, 80, 35, 0xffff_0000), 100);

    // Back softkey (-7) while visible fires notifyElementSelected(bar, ElementListener.BACK)
    // and is consumed without leaking to Canvas.keyPressed.
    let keys_before_back = probe_int(&vm, b"canvasKeyCount");
    now += 30_000_000;
    press_key(&mut vm, now, -7);
    assert_eq!(probe_int(&vm, b"listenerCount"), 2);
    assert_eq!(probe_int(&vm, b"lastSelectedIndex"), -1);
    assert_eq!(probe_int(&vm, b"lastBarMatched"), 1);
    assert_eq!(probe_int(&vm, b"canvasKeyCount"), keys_before_back);

    // Showing another CategoryBar hides the first bar automatically (key '8').
    now += 30_000_000;
    press_key(&mut vm, now, '8' as i32);
    assert_eq!(probe_int(&vm, b"firstBarHiddenBySecond"), 1);
    assert_eq!(probe_int(&vm, b"barVisible"), 1);

    // Hide CategoryBar (key '7'): top region reverts cleanly to Canvas green.
    now += 30_000_000;
    press_key(&mut vm, now, '7' as i32);
    assert_eq!(probe_int(&vm, b"barVisible"), 0);
    assert_eq!(
        count_color_in_rect(&vm, 0, 0, 240, 36, 0xff00_ff00),
        240 * 36
    );
}

#[test]
fn nokia_category_bar_and_tactile_feedback_snapshot_roundtrip() {
    let jar = build_probe_jar();
    let initial_log = Arc::new(Mutex::new(Vec::new()));
    let mut vm = start_probe_runtime(DeviceProfile::NokiaTouch, Some(Arc::clone(&initial_log)));

    let mut now = 20_000_000u64;
    // Show CategoryBar, select element 1, and move TactileFeedback Area 2 to first priority.
    press_key(&mut vm, now, '6' as i32);
    now += 30_000_000;
    tap_point(&mut vm, now, 120, 18);
    now += 30_000_000;
    press_key(&mut vm, now, '2' as i32);

    assert_eq!(probe_int(&vm, b"barVisible"), 1);
    assert_eq!(probe_int(&vm, b"barSelectedIndex"), 1);
    let saved_pixels = vm.session().surface().pixels().to_vec();
    let snapshot = vm.save_snapshot().unwrap();

    // Restore into a brand-new runtime with a fresh DeviceFeedback observer.
    let restored_log = Arc::new(Mutex::new(Vec::new()));
    let mut restored = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    restored.set_device_profile(DeviceProfile::NokiaTouch);
    restored.set_device_feedback(RecordingFeedback(Arc::clone(&restored_log)));
    restored.restore_snapshot(&snapshot).unwrap();

    assert_eq!(
        restored.session().surface().pixels(),
        saved_pixels.as_slice()
    );
    assert_eq!(probe_int(&restored, b"barVisible"), 1);
    assert_eq!(probe_int(&restored, b"barSelectedIndex"), 1);

    // Tap element 2 (200, 18) after restore -> bar updates pixels & dispatches listener, consumes tap.
    now += 30_000_000;
    tap_point(&mut restored, now, 200, 18);
    assert_eq!(probe_int(&restored, b"barSelectedIndex"), 2);
    assert_eq!(probe_int(&restored, b"lastSelectedIndex"), 2);
    assert_eq!(probe_int(&restored, b"canvasPointerCount"), 0);
    assert!(count_color_in_rect(&restored, 160, 0, 80, 35, 0xff22_66ee) > 500);
    assert_eq!(
        count_color_in_rect(&restored, 160, 0, 80, 35, 0xff88_ff00),
        100
    );
    assert!(restored_log.lock().unwrap().is_empty());

    // Tap tactile overlap region (80, 100) after restore -> Area 2 SENSITIVE fires passively
    // AND Canvas receives pointerPressed(80, 100).
    now += 30_000_000;
    tap_point(&mut restored, now, 80, 100);
    assert_eq!(*restored_log.lock().unwrap(), vec![(50, 12)]);
    assert_eq!(probe_int(&restored, b"canvasPointerCount"), 1);
    assert_eq!(probe_int(&restored, b"lastPointerX"), 80);
    assert_eq!(probe_int(&restored, b"lastPointerY"), 100);
}
