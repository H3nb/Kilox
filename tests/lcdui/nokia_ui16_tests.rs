// SPDX-License-Identifier: GPL-3.0-only

use std::io::Write;

use kilox::execution::{SchedulerRunStop, Value};
use kilox::session::{DeviceProfile, KeyInput, MidletRuntime, MidletState, TimedInput};
use kilox::surface::Surface;

const PROBE_CLASS: &[u8] = b"NokiaUi16CategoryBarProbe";
const LIFECYCLE_PROBE_CLASS: &[u8] = b"NokiaUi16LifecycleOrientationProbe";
const FRAME_ANIMATOR_PROBE_CLASS: &[u8] = b"NokiaUi16FrameAnimatorProbe";

fn build_category_bar_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 CategoryBar Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 CategoryBar Probe, , NokiaUi16CategoryBarProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16CategoryBarProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16CategoryBarProbe.class").as_slice(),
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

fn static_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(PROBE_CLASS, field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected field {}: {other:?}",
            String::from_utf8_lossy(field)
        ),
    }
}

#[test]
fn nokia_ui_1_6_element_listener_icon_command_and_category_bar() {
    let jar = build_category_bar_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);

    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    assert_eq!(static_int(&vm, b"completed"), 1);
    assert_eq!(static_int(&vm, b"elementListenerBack"), -1);
    assert_eq!(static_int(&vm, b"iconCommandOk"), 1);
    assert_eq!(static_int(&vm, b"formAddCommandOk"), 1);
    assert_eq!(static_int(&vm, b"categoryBarArraysOk"), 1);
    assert_eq!(static_int(&vm, b"categoryBarIconsOk"), 1);
    assert_eq!(static_int(&vm, b"categoryBarValidationOk"), 1);
}

fn build_lifecycle_orientation_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 Lifecycle Orientation Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 Lifecycle Orientation Probe, , NokiaUi16LifecycleOrientationProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16LifecycleOrientationProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16LifecycleOrientationProbe.class")
                .as_slice(),
        ),
        (
            "NokiaUi16LifecycleCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16LifecycleCanvas.class").as_slice(),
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

fn lifecycle_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(LIFECYCLE_PROBE_CLASS, field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected lifecycle field {}: {other:?}",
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
    vm.drive(dt, 200_000).unwrap();
}

#[test]
fn nokia_ui_1_6_lcdui_utils_display_state_listener_and_foreground_availability() {
    let jar = build_lifecycle_orientation_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);

    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    // Initial show delivers displayActive(display) with isDisplayActive == true.
    assert_eq!(lifecycle_int(&vm, b"displayActiveCount"), 1);
    assert_eq!(lifecycle_int(&vm, b"displayInactiveCount"), 0);
    assert_eq!(lifecycle_int(&vm, b"displayRefMatched"), 1);
    assert_eq!(lifecycle_int(&vm, b"lastActiveCheckInActiveCb"), 1);

    // Key '1': verify LCDUIUtils.isDisplayActive(display) == true and setCurrentNoWaitForForeground succeeds.
    let mut now = 10_000_000u64;
    press_key(&mut vm, now, 49);
    assert_eq!(lifecycle_int(&vm, b"isActiveAfterShow"), 1);
    assert_eq!(lifecycle_int(&vm, b"setCurrentNoWaitForegroundOk"), 1);

    // Background + pause: displayInactive fires, isDisplayActive == false,
    // and setCurrentNoWaitForForeground throws ForegroundUnavailableException.
    vm.set_foreground(false).unwrap();
    vm.run(500_000).unwrap();
    assert_eq!(lifecycle_int(&vm, b"displayInactiveCount"), 1);
    assert_eq!(lifecycle_int(&vm, b"lastActiveCheckInInactiveCb"), 0);

    vm.request_pause().unwrap();
    vm.run(500_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(lifecycle_int(&vm, b"isActiveWhenBackgrounded"), 0);
    assert_eq!(lifecycle_int(&vm, b"setCurrentNoWaitBackgroundThrew"), 1);

    // Resume foreground + startApp: displayActive fires again and isDisplayActive == true.
    vm.set_foreground(true).unwrap();
    vm.request_start().unwrap();
    vm.run(500_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(lifecycle_int(&vm, b"displayActiveCount"), 2);

    // Key '5': verify isDisplayActive == true after resume.
    now += 20_000_000;
    press_key(&mut vm, now, 53);
    assert_eq!(lifecycle_int(&vm, b"isActiveAfterResume"), 1);

    // Key '2': Display.setCurrent(null) transitions active -> inactive and fires displayInactive.
    now += 20_000_000;
    press_key(&mut vm, now, 50);
    assert_eq!(lifecycle_int(&vm, b"displayInactiveCount"), 2);
    assert_eq!(lifecycle_int(&vm, b"lastActiveCheckInInactiveCb"), 0);
}

#[test]
fn nokia_ui_1_6_orientation_dimensions_resize_listener_and_snapshot_roundtrip() {
    let jar = build_lifecycle_orientation_probe_jar();

    // 1. Initial 320x240 session reports ORIENTATION_LANDSCAPE (3).
    let mut landscape_vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(320, 240, 0xff00_0000).unwrap(),
    )
    .unwrap();
    landscape_vm.set_device_profile(DeviceProfile::NokiaS40);
    landscape_vm.drive(0, 100_000).unwrap();
    landscape_vm.request_start().unwrap();
    assert_eq!(
        landscape_vm.run(500_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(lifecycle_int(&landscape_vm, b"initialOrientation"), 3);
    assert_eq!(lifecycle_int(&landscape_vm, b"initialAppOrientation"), 3);

    // 2. Initial 240x320 session reports ORIENTATION_PORTRAIT (1).
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);
    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(lifecycle_int(&vm, b"initialOrientation"), 1);
    assert_eq!(lifecycle_int(&vm, b"initialAppOrientation"), 1);
    assert_eq!(vm.session().surface().dimensions(), (240, 320));
    let initial_size_changes = lifecycle_int(&vm, b"sizeChangedCount");
    assert!(initial_size_changes >= 1);
    assert_eq!(lifecycle_int(&vm, b"lastSizeW"), 240);
    assert_eq!(lifecycle_int(&vm, b"lastSizeH"), 320);

    // 3. Key '3': setAppOrientation(ORIENTATION_LANDSCAPE) swaps to 320x240,
    //    delivers Canvas.sizeChanged(320, 240), and fires OrientationListener.
    let mut now = 10_000_000u64;
    press_key(&mut vm, now, 51);
    assert_eq!(vm.session().surface().dimensions(), (320, 240));
    assert_eq!(lifecycle_int(&vm, b"orientationAfterSet"), 3);
    assert_eq!(lifecycle_int(&vm, b"appOrientationAfterSet"), 3);
    assert_eq!(lifecycle_int(&vm, b"orientationChangedCount"), 1);
    assert_eq!(lifecycle_int(&vm, b"lastOrientationEvent"), 3);
    assert_eq!(
        lifecycle_int(&vm, b"sizeChangedCount"),
        initial_size_changes + 1
    );
    assert_eq!(lifecycle_int(&vm, b"lastSizeW"), 320);
    assert_eq!(lifecycle_int(&vm, b"lastSizeH"), 240);

    // 4. Save snapshot while rotated to 320x240, restore into a fresh 240x320 runtime,
    //    and verify landscape orientation & 320x240 dimensions survive cleanly!
    let saved = vm.save_snapshot().unwrap();
    let mut restored = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    restored.set_device_profile(DeviceProfile::NokiaS40);
    restored.restore_snapshot(&saved).unwrap();
    assert_eq!(restored.session().surface().dimensions(), (320, 240));
    now += 20_000_000;
    press_key(&mut restored, now, 53);
    assert_eq!(lifecycle_int(&restored, b"canvasWidth"), 320);
    assert_eq!(lifecycle_int(&restored, b"canvasHeight"), 240);
    assert_eq!(lifecycle_int(&restored, b"orientationAfterSet"), 3);
    assert_eq!(lifecycle_int(&restored, b"appOrientationAfterSet"), 3);

    // 5. Key '4': setAppOrientation(ORIENTATION_LANDSCAPE_180) keeps 320x240 dimensions
    //    (no extra sizeChanged), fires OrientationListener with 4, and invalid value throws IAE.
    let size_changes_before_180 = lifecycle_int(&restored, b"sizeChangedCount");
    now += 20_000_000;
    press_key(&mut restored, now, 52);
    assert_eq!(restored.session().surface().dimensions(), (320, 240));
    assert_eq!(lifecycle_int(&restored, b"orientationAfterSet"), 4);
    assert_eq!(lifecycle_int(&restored, b"appOrientationAfterSet"), 4);
    assert_eq!(lifecycle_int(&restored, b"orientationChangedCount"), 2);
    assert_eq!(lifecycle_int(&restored, b"lastOrientationEvent"), 4);
    assert_eq!(
        lifecycle_int(&restored, b"sizeChangedCount"),
        size_changes_before_180
    );
    assert_eq!(lifecycle_int(&restored, b"invalidOrientationThrew"), 1);
}

fn build_frame_animator_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 FrameAnimator Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 FrameAnimator Probe, , NokiaUi16FrameAnimatorProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16FrameAnimatorProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16FrameAnimatorProbe.class").as_slice(),
        ),
        (
            "NokiaUi16FrameAnimatorCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16FrameAnimatorCanvas.class").as_slice(),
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

fn animator_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(FRAME_ANIMATOR_PROBE_CLASS, field, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected frame animator field {}: {other:?}",
            String::from_utf8_lossy(field)
        ),
    }
}

#[test]
fn nokia_ui_1_6_frame_animator_lifecycle_drag_kinetic_and_stop() {
    let jar = build_frame_animator_probe_jar();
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

    // 1. Validation & FRAME_ANIMATOR_MAX_CONCURRENT checks.
    assert_eq!(animator_int(&vm, b"validationOk"), 1);
    assert_eq!(animator_int(&vm, b"concurrencyOk"), 1);
    assert_eq!(animator_int(&vm, b"unregisteredCountAfterCleanup"), 1);

    // 2. Key '1': drag(45, 70) from (10, 20) delivers animate with deltaX=35, deltaY=50, lastFrame=false.
    let mut now = 10_000_000u64;
    press_key(&mut vm, now, 49);
    assert_eq!(animator_int(&vm, b"callbackCount"), 1);
    assert_eq!(animator_int(&vm, b"animatorRefMatched"), 1);
    assert_eq!(animator_int(&vm, b"lastX"), 45);
    assert_eq!(animator_int(&vm, b"lastY"), 70);
    assert_eq!(animator_int(&vm, b"lastDeltaX"), 35);
    assert_eq!(animator_int(&vm, b"lastDeltaY"), 50);
    assert_eq!(animator_int(&vm, b"lastFrameFlag"), 0);

    // 3. Key '2': vertical kineticScroll decelerates monotonically and ends with lastFrame=true.
    now += 20_000_000;
    press_key(&mut vm, now, 50);
    assert!(vm.session().scheduler().next_timer_deadline().is_some());
    for _ in 0..35 {
        now += 33_000_000;
        vm.drive(33_000_000, 200_000).unwrap();
    }
    let finished_count = animator_int(&vm, b"callbackCount");
    assert!(
        finished_count >= 5,
        "expected multiple kinetic frames, got {finished_count}"
    );
    assert_eq!(animator_int(&vm, b"monotonicViolation"), 0);
    assert_eq!(animator_int(&vm, b"lastX"), 45);
    assert!(animator_int(&vm, b"lastY") > 120);
    assert!(animator_int(&vm, b"lastDelta") > 0);
    assert!(animator_int(&vm, b"firstPositiveDeltaY") >= animator_int(&vm, b"lastPositiveDeltaY"));
    assert_eq!(animator_int(&vm, b"lastFrameFlag"), 1);
    assert!(vm.session().scheduler().next_timer_deadline().is_none());

    // Advancing further after lastFrame produces no stray ticks.
    for _ in 0..10 {
        now += 33_000_000;
        vm.drive(33_000_000, 200_000).unwrap();
    }
    assert_eq!(animator_int(&vm, b"callbackCount"), finished_count);

    // 4. Key '3': horizontal kineticScroll, then Key '4': stop() halts cleanly.
    now += 20_000_000;
    press_key(&mut vm, now, 51);
    for _ in 0..4 {
        now += 33_000_000;
        vm.drive(33_000_000, 200_000).unwrap();
    }
    assert!(animator_int(&vm, b"callbackCount") >= 3);
    assert_eq!(animator_int(&vm, b"lastFrameFlag"), 0);
    assert!(animator_int(&vm, b"lastX") > 45);
    assert_eq!(animator_int(&vm, b"monotonicViolation"), 0);

    now += 20_000_000;
    press_key(&mut vm, now, 52);
    assert_eq!(animator_int(&vm, b"lastFrameFlag"), 1);
    assert_eq!(animator_int(&vm, b"lastDeltaX"), 0);
    assert_eq!(animator_int(&vm, b"lastDeltaY"), 0);
    let count_after_stop = animator_int(&vm, b"callbackCount");
    for _ in 0..10 {
        vm.drive(50_000_000, 200_000).unwrap();
    }
    assert_eq!(animator_int(&vm, b"callbackCount"), count_after_stop);
}

#[test]
fn nokia_ui_1_6_frame_animator_snapshot_roundtrip_mid_kinetic_scroll() {
    let jar = build_frame_animator_probe_jar();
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

    // Start free-angle kineticScroll and advance partway.
    let now = 10_000_000u64;
    press_key(&mut vm, now, 53);
    for _ in 0..6 {
        vm.drive(33_000_000, 200_000).unwrap();
    }
    let count_mid = animator_int(&vm, b"callbackCount");
    let x_mid = animator_int(&vm, b"lastX");
    let y_mid = animator_int(&vm, b"lastY");
    assert!(
        count_mid >= 4,
        "expected >=4 frames before snapshot, got {count_mid}"
    );
    assert_eq!(animator_int(&vm, b"lastFrameFlag"), 0);
    assert!(x_mid > 10 && y_mid > 20);
    assert_eq!(animator_int(&vm, b"monotonicViolation"), 0);

    // Save snapshot mid-scroll and restore into a fresh runtime.
    let saved = vm.save_snapshot().unwrap();
    let mut restored = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    restored.set_device_profile(DeviceProfile::NokiaTouch);
    restored.restore_snapshot(&saved).unwrap();
    assert!(restored
        .session()
        .scheduler()
        .next_timer_deadline()
        .is_some());

    // Continue advancing virtual time until completion.
    for _ in 0..35 {
        restored.drive(33_000_000, 200_000).unwrap();
    }
    let final_count = animator_int(&restored, b"callbackCount");
    assert!(final_count > count_mid);
    assert!(animator_int(&restored, b"lastX") > x_mid);
    assert!(animator_int(&restored, b"lastY") > y_mid);
    assert_eq!(animator_int(&restored, b"monotonicViolation"), 0);
    assert_eq!(animator_int(&restored, b"lastFrameFlag"), 1);
    assert!(restored
        .session()
        .scheduler()
        .next_timer_deadline()
        .is_none());

    // No extra frames after completion.
    for _ in 0..8 {
        restored.drive(33_000_000, 200_000).unwrap();
    }
    assert_eq!(animator_int(&restored, b"callbackCount"), final_count);
}

#[test]
fn nokia_midlet_invocation_manager_and_listener_roundtrip() {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia MIDlet Invocation Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia MIDlet Invocation Probe, , NokiaMidletInvocationProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaMidletInvocationProbe.class",
            include_bytes!("../fixtures/compiled/NokiaMidletInvocationProbe.class").as_slice(),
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
    vm.run(100_000).unwrap();
    vm.request_start().unwrap();
    vm.run(100_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    let read = |field: &[u8]| match vm.session().scheduler().static_field_for_class(
        b"NokiaMidletInvocationProbe",
        field,
        b"I",
    ) {
        Some(Value::Int(v)) => v,
        other => panic!(
            "unexpected value for {}: {other:?}",
            String::from_utf8_lossy(field)
        ),
    };
    assert_eq!(read(b"initialNullOk"), 1);
    assert_eq!(read(b"registeredSameOk"), 1);
    assert_eq!(read(b"callbackCount"), 1);
    assert_eq!(read(b"clearedNullOk"), 1);
}
