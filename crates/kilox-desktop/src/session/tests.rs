// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::path::PathBuf;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[cfg(feature = "gui")]
#[test]
fn speed_scaling_and_quick_checkpoint_rewind_virtual_time() {
    let jar_path = fixture_path("android-embedding.jar");
    let jar_bytes = fs::read(&jar_path).expect("fixture jar should exist");
    let runtime = open_runtime(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: None,
        jar_display_name: "android-embedding.jar",
        midlet_number: 1,
        main_class: None,
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::SonyEricssonK800i,
    })
    .expect("fixture runtime should open");

    let mut session = DesktopSession::from_runtime(runtime, false);
    session.boot(50_000).expect("fixture should boot");

    let t0 = session.runtime().session().timeline().now_nanos();
    session.set_speed_multiplier(2.0);
    session
        .drive_scaled(10_000_000, 50_000)
        .expect("scaled drive should succeed");
    let t1 = session.runtime().session().timeline().now_nanos();
    assert_eq!(t1 - t0, 20_000_000);

    let saved_len = session
        .save_quick_checkpoint()
        .expect("checkpoint save should succeed");
    assert!(saved_len > 32);

    session
        .drive_scaled(10_000_000, 50_000)
        .expect("post-checkpoint drive should succeed");
    assert!(session.runtime().session().timeline().now_nanos() > t1);

    let restored = session
        .restore_quick_checkpoint(None)
        .expect("checkpoint restore should succeed");
    assert!(restored);
    assert_eq!(session.runtime().session().timeline().now_nanos(), t1);

    let telemetry = session.telemetry();
    assert_eq!(telemetry.virtual_time_ms, t1 / 1_000_000);
    assert!(telemetry.object_count > 0);
    assert!(telemetry.executed_steps > 0);
}

#[test]
fn constructor_clock_advances_while_polling_and_wakes_a_worker() {
    use kilox::execution::Value;

    let jar = fs::read(fixture_path("constructor-clock-48_0.jar")).unwrap();
    let mut runtime = MidletRuntime::new(
        &jar,
        b"ConstructorClockMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    boot_midlet_detailed(&mut runtime, 500, 123_456).unwrap();
    let session = runtime.session();
    assert_eq!(runtime.state(), Some(kilox::session::MidletState::Active));
    assert_eq!(
        session.scheduler().static_field(b"initial", b"J"),
        Some(Value::Long(123_456))
    );
    let elapsed = session.timeline().now_nanos() / 1_000_000;
    assert!(elapsed >= 36);
    assert_eq!(
        session.scheduler().static_field(b"elapsed", b"J"),
        Some(Value::Long(elapsed as i64))
    );
    assert_eq!(session.wall_clock_millis(), Some(123_456 + elapsed as i64));
}

#[test]
fn constructor_clock_preserves_initial_time_and_instruction_limit() {
    let jar = fs::read(fixture_path("wall-clock-midlet.jar")).unwrap();
    let mut fast =
        MidletRuntime::new(&jar, b"WallClockMidlet", Surface::new(32, 32, 0).unwrap()).unwrap();
    boot_midlet_detailed(&mut fast, 50_000, 123_456).unwrap();
    assert_eq!(fast.session().timeline().now_nanos(), 0);
    assert_eq!(fast.session().wall_clock_millis(), Some(123_456));

    let jar = fs::read(fixture_path("embedding-budget-48_0.jar")).unwrap();
    let mut busy = MidletRuntime::new(
        &jar,
        b"EmbeddingBudgetMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    let fault = boot_midlet_detailed(&mut busy, 1, 123_456).unwrap_err();
    assert_eq!(
        fault.exception_class.as_deref(),
        Some("ConstructorBudgetExceeded")
    );
    assert_eq!(
        busy.session().scheduler().executed_steps(),
        u64::from(STARTUP_TICKS_LIMIT)
    );
    assert_eq!(busy.state(), None);
}

#[test]
fn write_png_emits_valid_png_signature_and_dimensions() {
    let surface = Surface::new(8, 6, 0xff11_2233).expect("valid surface");
    let out_path =
        std::env::temp_dir().join(format!("kilox-desktop-png-test-{}.png", std::process::id()));
    write_png(&out_path, &surface).expect("PNG write should succeed");
    let bytes = fs::read(&out_path).expect("PNG file should exist");
    let _ = fs::remove_file(&out_path);
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(
        u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        8
    );
    assert_eq!(
        u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        6
    );
}

#[test]
fn budgeted_frame_driver_executes_multiple_slices_for_busy_midlet() {
    let jar_path = fixture_path("embedding-budget-48_0.jar");
    let jar_bytes = fs::read(&jar_path).expect("budget fixture should exist");
    let runtime = open_runtime(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: None,
        jar_display_name: "embedding-budget-48_0.jar",
        midlet_number: 1,
        main_class: None,
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::SonyEricssonK800i,
    })
    .expect("budget runtime should open");

    let mut session = DesktopSession::from_runtime(runtime, false);
    session.boot(50_000).expect("budget fixture should boot");

    // With a tiny per-slice step budget (500 steps) and a 10 ms frame budget,
    // drive_frame_budgeted must loop past BudgetExhausted instead of stopping at 1 slice.
    let mut last_tick = Instant::now() - Duration::from_millis(16);
    let steps = session
        .drive_frame_budgeted(500, &mut last_tick, Duration::from_millis(10))
        .expect("budgeted frame drive should succeed");
    assert!(
        steps > 500,
        "expected budgeted frame driver to execute multiple slices (got {steps} steps)"
    );
}

#[test]
fn drive_scaled_executes_multi_slice_budget_with_single_clock_advance() {
    let jar_path = fixture_path("embedding-budget-48_0.jar");
    let jar_bytes = fs::read(&jar_path).expect("budget fixture should exist");
    let runtime = open_runtime(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: None,
        jar_display_name: "embedding-budget-48_0.jar",
        midlet_number: 1,
        main_class: None,
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::SonyEricssonK800i,
    })
    .expect("budget runtime should open");

    let mut session = DesktopSession::from_runtime(runtime, false);
    session.boot(1_000).expect("budget fixture should boot");
    let t0 = session.runtime().session().timeline().now_nanos();
    let s0 = session.runtime().session().scheduler().executed_steps();
    let _ = session
        .drive_scaled(16_666_667, 250_000)
        .expect("multi-slice drive should succeed");
    let t1 = session.runtime().session().timeline().now_nanos();
    let s1 = session.runtime().session().scheduler().executed_steps();
    assert_eq!(t1 - t0, 16_666_667);
    assert!(
        s1 - s0 > kilox::execution::MAX_RUN_STEPS as u64,
        "expected multi-slice drive to exceed single MAX_RUN_STEPS slice (ran {} steps)",
        s1 - s0
    );
}

#[test]
fn open_runtime_error_reports_failing_class_filename_and_avoids_stale_detail() {
    let mut bad_class =
        include_bytes!("../../../../tests/fixtures/compiled/MinimalClass.class").to_vec();
    bad_class[4..6].copy_from_slice(&8195u16.to_be_bytes());
    bad_class[6..8].copy_from_slice(&8237u16.to_be_bytes());
    let jar_bytes = stored_zip(&[("broken/Bad.class", &bad_class)]);

    let err = match open_runtime(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: None,
        jar_display_name: "broken.jar",
        midlet_number: 1,
        main_class: Some("broken/Bad"),
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::Generic,
    }) {
        Ok(_) => panic!("corrupt class file must fail to load"),
        Err(err) => err,
    };
    assert!(
        err.contains("broken/Bad.class"),
        "expected failing class filename in error, got: {err}"
    );
    assert!(
        err.contains("UnsupportedVersion"),
        "expected parse error kind in error, got: {err}"
    );

    // A subsequent non-prepare load error on the same thread must not reuse stale detail.
    let invalid_zip_err = match open_runtime(&OpenRuntimeParams {
        jar_bytes: b"not-a-zip",
        jad_bytes: None,
        jar_display_name: "invalid.jar",
        midlet_number: 1,
        main_class: None,
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::Generic,
    }) {
        Ok(_) => panic!("invalid zip must fail to load"),
        Err(err) => err,
    };
    assert!(
        !invalid_zip_err.contains("broken/Bad.class"),
        "stale prepare detail leaked into unrelated load error: {invalid_zip_err}"
    );
}

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = kilox::snapshot::crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(feature = "gui")]
#[test]
fn desktop_icons_keep_portrait_artwork_alpha_and_unambiguous_names() {
    use crate::library::decode_jar_icon;
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 240, 320);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut pixels = [10, 35, 200, 255].repeat(240 * 320);
        pixels[..4].copy_from_slice(&[255, 255, 0, 0]);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
    let jar = stored_zip(&[("Icon.png", &png_bytes)]);
    let decode = |jar: &[u8], name: &str| {
        let archive =
            kilox::archive::PackageArchive::open_with_limits(jar, Default::default()).unwrap();
        decode_jar_icon(
            &archive,
            &SuiteMetadata {
                icon_path: Some(name.into()),
                ..Default::default()
            },
        )
    };
    for name in ["/Icon.png", "icon.PNG"] {
        let image = decode(&jar, name).unwrap();
        assert_eq!((image.width, image.height), (48, 64));
        assert_eq!(image.rgba.len(), 48 * 64 * 4);
        assert_eq!(&image.rgba[..8], &[10, 35, 200, 245, 10, 35, 200, 255]);
    }
    let ambiguous = stored_zip(&[("Icon.png", &png_bytes), ("ICON.PNG", b"bad image")]);
    assert!(decode(&ambiguous, "Icon.png").is_some());
    assert!(decode(&ambiguous, "icon.png").is_none());
    assert!(decode(&ambiguous, "ICON.PNG").is_none());
    assert!(decode(&jar, "missing.png").is_none());

    let jar = stored_zip(&[
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\nMIDlet-Icon: /missing.png\r\nMIDlet-1: Demo, /Icon.png, Demo\r\n\r\n"),
        ("Icon.png", &png_bytes),
    ]);
    let archive =
        kilox::archive::PackageArchive::open_with_limits(&jar, Default::default()).unwrap();
    let icon = decode_jar_icon(&archive, &metadata_from_archive(&archive)).unwrap();
    assert_eq!((icon.width, icon.height), (48, 64));
}
