// SPDX-License-Identifier: GPL-3.0-only

use std::io::Write;

use kilox::execution::{SchedulerRunStop, Value};
use kilox::graphics::text::BitmapFont;
use kilox::graphics::{Graphics, GraphicsState};
use kilox::session::{DeviceProfile, KeyInput, MidletRuntime, MidletState, TimedInput};
use kilox::surface::{Point, Surface};

const PROBE_CLASS: &[u8] = b"NokiaUi16FreeFontProbe";

fn build_free_font_probe_jar() -> Vec<u8> {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: Nokia UI 1.6 Free Font Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: Nokia UI 1.6 Free Font Probe, , NokiaUi16FreeFontProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "NokiaUi16FreeFontProbe.class",
            include_bytes!("../fixtures/compiled/NokiaUi16FreeFontProbe.class").as_slice(),
        ),
        (
            "NokiaUi16FreeFontCanvas.class",
            include_bytes!("../fixtures/compiled/NokiaUi16FreeFontCanvas.class").as_slice(),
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

fn probe_int(vm: &MidletRuntime, field: &[u8]) -> i32 {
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

/// Returns `(width, height, darkest_channel)` of non-white ink pixels in `[y0..y1)`.
fn ink_bounds_in_band(surface: &Surface, y0: u32, y1: u32) -> (u32, u32, u8) {
    let (w, h) = surface.dimensions();
    let mut min_x = u32::MAX;
    let mut max_x = 0u32;
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut darkest = 255u8;
    for y in y0..y1.min(h) {
        for x in 0..w {
            let px = surface.pixels()[(y * w + x) as usize];
            if px != 0xffff_ffff {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                darkest = darkest.min((px & 0xff) as u8);
            }
        }
    }
    assert!(
        min_x <= max_x && min_y <= max_y,
        "no ink in band {y0}..{y1}"
    );
    (max_x - min_x + 1, max_y - min_y + 1, darkest)
}

#[test]
fn bitmap_font_free_heights_scale_ink_boxes_monotonically() {
    let text: Vec<u16> = "Kilox".encode_utf16().collect();
    let mut prev_w = 0u32;
    let mut prev_h = 0u32;
    let mut prev_measure = 0u32;
    for height in [10u8, 18, 28, 40] {
        let font = BitmapFont::with_appearance(height, false, 0);
        assert_eq!(font.height(), u32::from(height));
        assert!(font.baseline() > 0 && font.baseline() <= font.height());
        let measured = font.measure(&text).unwrap();
        assert!(measured > prev_measure);
        prev_measure = measured;

        let mut surface = Surface::new(240, 80, 0xffff_ffff).unwrap();
        let mut state = GraphicsState::new(&surface);
        Graphics::bind(&mut surface, &mut state)
            .unwrap()
            .draw_text(font, &text, Point { x: 8, y: 10 }, 0)
            .unwrap();
        let (ink_w, ink_h, _) = ink_bounds_in_band(&surface, 10, 10 + u32::from(height));
        assert!(ink_w > prev_w, "ink width did not grow at {height}px");
        assert!(ink_h > prev_h, "ink height did not grow at {height}px");
        prev_w = ink_w;
        prev_h = ink_h;
    }
}

#[test]
fn nokia_direct_utils_get_font_metrics_clamping_validation_and_canvas_scaling() {
    let jar = build_free_font_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xffff_ffff).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);

    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));

    for field in [
        b"metricsOk".as_slice(),
        b"styleLightOk".as_slice(),
        b"clampOk".as_slice(),
        b"validationOk".as_slice(),
    ] {
        assert_eq!(
            probe_int(&vm, field),
            42,
            "failed check: {}",
            String::from_utf8_lossy(field)
        );
    }
    assert!(probe_int(&vm, b"paintCount") >= 1);

    let surface = vm.session().surface();
    let (w10, h10, _) = ink_bounds_in_band(surface, 8, 22);
    let (w28, h28, _) = ink_bounds_in_band(surface, 40, 72);
    assert!(
        w28 > w10 * 2 && h28 > h10 * 2,
        "expected 28px ink ({w28}x{h28}) visibly larger than 10px ink ({w10}x{h10})"
    );

    let (_, _, light_darkest) = ink_bounds_in_band(surface, 90, 114);
    let (_, _, plain_darkest) = ink_bounds_in_band(surface, 130, 154);
    assert!(
        light_darkest > plain_darkest,
        "expected STYLE_LIGHT ({light_darkest}) lighter than STYLE_PLAIN ({plain_darkest})"
    );
}

#[test]
fn nokia_free_sized_font_survives_snapshot_roundtrip_with_metrics_and_rendering() {
    let jar = build_free_font_probe_jar();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xffff_ffff).unwrap(),
    )
    .unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);

    vm.drive(0, 100_000).unwrap();
    vm.request_start().unwrap();
    assert_eq!(vm.run(500_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(probe_int(&vm, b"liveHeight28"), 28);
    let expected_width28 = probe_int(&vm, b"liveWidth28");
    let expected_baseline28 = probe_int(&vm, b"liveBaseline28");
    let expected_pixels = vm.session().surface().pixels().to_vec();

    let snapshot = vm.save_snapshot().unwrap();

    // Restore into a brand-new MidletRuntime and trigger a re-query + repaint via KEY_NUM1.
    let mut restored = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(240, 320, 0xffff_ffff).unwrap(),
    )
    .unwrap();
    restored.set_device_profile(DeviceProfile::NokiaS40);
    restored.restore_snapshot(&snapshot).unwrap();

    let before_paints = probe_int(&restored, b"paintCount");
    let at_ns = restored.session().timeline().now_nanos() + 10_000_000;
    restored
        .enqueue_input(TimedInput {
            at_nanos: at_ns,
            key: KeyInput::Pressed(49), // Canvas.KEY_NUM1
        })
        .unwrap();
    restored.drive(20_000_000, 300_000).unwrap();

    assert!(probe_int(&restored, b"paintCount") > before_paints);
    assert_eq!(probe_int(&restored, b"liveHeight28"), 28);
    assert_eq!(probe_int(&restored, b"liveWidth28"), expected_width28);
    assert_eq!(probe_int(&restored, b"liveBaseline28"), expected_baseline28);
    assert_eq!(probe_int(&restored, b"liveLightHeight20"), 20);
    assert_eq!(probe_int(&restored, b"liveLightStyle20"), 64);
    assert_eq!(
        restored.session().surface().pixels(),
        expected_pixels.as_slice()
    );
}
