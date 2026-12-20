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
    let open = || {
        open_runtime(&OpenRuntimeParams {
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
        .expect("fixture runtime should open")
    };

    let mut runtime = open();
    let partial = runtime.save_snapshot().unwrap();
    runtime.run(50_000).unwrap();
    let mut session = DesktopSession::from_runtime(runtime, false);
    assert!(session.save_snapshot_bytes().is_err());
    session.engine.request_midlet_start().unwrap();
    assert!(session.runtime().state().is_some());
    assert!(session.save_snapshot_bytes().is_err());
    let mut legacy_runtime = open();
    legacy_runtime.restore_snapshot(&partial).unwrap();
    legacy_runtime.set_wall_clock_millis(1234);
    legacy_runtime.run(50_000).unwrap();
    legacy_runtime.request_start().unwrap();
    legacy_runtime.run(50_000).unwrap();
    let legacy = legacy_runtime.save_snapshot().unwrap();
    let mut session = DesktopSession::from_runtime(open(), false);
    session
        .boot_detailed(50_000, 1234)
        .expect("fixture should boot");
    let ready = session.save_snapshot_bytes().unwrap();
    assert_ne!(ready, legacy);
    assert!(session
        .restore_snapshot_bytes(&partial)
        .unwrap_err()
        .contains("IncompatibleBootPhase"));
    assert_eq!(session.save_snapshot_bytes().unwrap(), ready);
    session.drive_scaled(1_000_000, 50_000).unwrap();
    session.restore_snapshot_bytes(&legacy).unwrap();
    assert_eq!(session.save_snapshot_bytes().unwrap(), ready);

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
        .restore_quick_checkpoint()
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
    let runtime = MidletRuntime::new(
        &jar,
        b"ConstructorClockMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(runtime, false);
    boot_midlet_detailed(&mut engine, 500, 123_456).unwrap();
    let runtime = engine.inspection();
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
    let fast =
        MidletRuntime::new(&jar, b"WallClockMidlet", Surface::new(32, 32, 0).unwrap()).unwrap();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(fast, false);
    boot_midlet_detailed(&mut engine, 50_000, 123_456).unwrap();
    let fast = engine.inspection();
    assert_eq!(fast.session().timeline().now_nanos(), 0);
    assert_eq!(fast.session().wall_clock_millis(), Some(123_456));

    let jar = fs::read(fixture_path("embedding-budget-48_0.jar")).unwrap();
    let busy = MidletRuntime::new(
        &jar,
        b"EmbeddingBudgetMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(busy, false);
    let fault = boot_midlet_detailed(&mut engine, 1, 123_456).unwrap_err();
    let busy = engine.inspection();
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

    let err = match open_runtime_detailed(&OpenRuntimeParams {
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
        Err(err) => err.message,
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
    let invalid_zip_err = match open_runtime_detailed(&OpenRuntimeParams {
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
        Err(err) => err.message,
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

#[test]
fn lifecycle_exception_and_fault_summary_include_linkage_detail_message() {
    let encode_class =
        |this_name: &str, super_name: &str, iface: Option<&str>, start_target: Option<&str>| {
            let mut cp: Vec<Vec<u8>> = Vec::new();
            let push_utf8 = |cp: &mut Vec<Vec<u8>>, s: &str| -> u16 {
                let mut e = vec![1u8];
                e.extend_from_slice(&(s.len() as u16).to_be_bytes());
                e.extend_from_slice(s.as_bytes());
                cp.push(e);
                cp.len() as u16
            };
            let push_class = |cp: &mut Vec<Vec<u8>>, s: &str| -> u16 {
                let n = push_utf8(cp, s);
                let mut e = vec![7u8];
                e.extend_from_slice(&n.to_be_bytes());
                cp.push(e);
                cp.len() as u16
            };
            let push_nat = |cp: &mut Vec<Vec<u8>>, n: &str, d: &str| -> u16 {
                let ni = push_utf8(cp, n);
                let di = push_utf8(cp, d);
                let mut e = vec![12u8];
                e.extend_from_slice(&ni.to_be_bytes());
                e.extend_from_slice(&di.to_be_bytes());
                cp.push(e);
                cp.len() as u16
            };
            let push_mref = |cp: &mut Vec<Vec<u8>>, cls: u16, n: &str, d: &str| -> u16 {
                let nat = push_nat(cp, n, d);
                let mut e = vec![10u8];
                e.extend_from_slice(&cls.to_be_bytes());
                e.extend_from_slice(&nat.to_be_bytes());
                cp.push(e);
                cp.len() as u16
            };
            let push_fref = |cp: &mut Vec<Vec<u8>>, cls: u16, n: &str, d: &str| -> u16 {
                let nat = push_nat(cp, n, d);
                let mut e = vec![9u8];
                e.extend_from_slice(&cls.to_be_bytes());
                e.extend_from_slice(&nat.to_be_bytes());
                cp.push(e);
                cp.len() as u16
            };
            let this_cls = push_class(&mut cp, this_name);
            let super_cls = push_class(&mut cp, super_name);
            let super_init = push_mref(&mut cp, super_cls, "<init>", "()V");
            let code_attr = push_utf8(&mut cp, "Code");
            let init_name = push_utf8(&mut cp, "<init>");
            let void_desc = push_utf8(&mut cp, "()V");
            let iface_idx = iface.map(|i| push_class(&mut cp, i));

            let mut fields_out = Vec::new();
            let mut field_count = 0u16;
            let mut methods: Vec<(u16, u16, u16, u16, u16, Vec<u8>)> = vec![(
                0x0001,
                init_name,
                void_desc,
                1,
                1,
                vec![0x2a, 0xb7, (super_init >> 8) as u8, super_init as u8, 0xb1],
            )];
            if let Some(target) = start_target {
                let g_name = push_utf8(&mut cp, "g");
                let i_desc = push_utf8(&mut cp, "I");
                fields_out.extend_from_slice(&0x0009u16.to_be_bytes());
                fields_out.extend_from_slice(&g_name.to_be_bytes());
                fields_out.extend_from_slice(&i_desc.to_be_bytes());
                fields_out.extend_from_slice(&0u16.to_be_bytes());
                field_count = 1;
                let g_ref = push_fref(&mut cp, this_cls, "g", "I");
                let target_cls = push_class(&mut cp, target);
                let start_name = push_utf8(&mut cp, "startApp");
                let pause_name = push_utf8(&mut cp, "pauseApp");
                let destroy_name = push_utf8(&mut cp, "destroyApp");
                let bool_void = push_utf8(&mut cp, "(Z)V");
                let mut start_code = vec![0xb2];
                start_code.extend_from_slice(&g_ref.to_be_bytes());
                start_code.extend_from_slice(&[0x9a, 0x00, 0x07, 0xbb]);
                start_code.extend_from_slice(&target_cls.to_be_bytes());
                start_code.extend_from_slice(&[0x57, 0xb1]);
                methods.push((0x0004, start_name, void_desc, 2, 1, start_code));
                methods.push((0x0004, pause_name, void_desc, 0, 1, vec![0xb1]));
                methods.push((0x0004, destroy_name, bool_void, 0, 2, vec![0xb1]));
            }

            let mut out = Vec::new();
            out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
            out.extend_from_slice(&0u16.to_be_bytes());
            out.extend_from_slice(&47u16.to_be_bytes());
            out.extend_from_slice(&((cp.len() + 1) as u16).to_be_bytes());
            for entry in cp {
                out.extend_from_slice(&entry);
            }
            out.extend_from_slice(&0x0021u16.to_be_bytes());
            out.extend_from_slice(&this_cls.to_be_bytes());
            out.extend_from_slice(&super_cls.to_be_bytes());
            if let Some(idx) = iface_idx {
                out.extend_from_slice(&1u16.to_be_bytes());
                out.extend_from_slice(&idx.to_be_bytes());
            } else {
                out.extend_from_slice(&0u16.to_be_bytes());
            }
            out.extend_from_slice(&field_count.to_be_bytes());
            out.extend_from_slice(&fields_out);
            out.extend_from_slice(&(methods.len() as u16).to_be_bytes());
            for (flags, name, desc, max_stack, max_locals, code) in methods {
                out.extend_from_slice(&flags.to_be_bytes());
                out.extend_from_slice(&name.to_be_bytes());
                out.extend_from_slice(&desc.to_be_bytes());
                out.extend_from_slice(&1u16.to_be_bytes()); // Code attr
                out.extend_from_slice(&code_attr.to_be_bytes());
                out.extend_from_slice(&((12 + code.len()) as u32).to_be_bytes());
                out.extend_from_slice(&max_stack.to_be_bytes());
                out.extend_from_slice(&max_locals.to_be_bytes());
                out.extend_from_slice(&(code.len() as u32).to_be_bytes());
                out.extend_from_slice(&code);
                out.extend_from_slice(&0u16.to_be_bytes()); // exceptions
                out.extend_from_slice(&0u16.to_be_bytes()); // code attrs
            }
            out.extend_from_slice(&0u16.to_be_bytes()); // class attrs
            out
        };

    let midlet_bytes = encode_class(
        "LinkageFaultMidlet",
        "javax/microedition/midlet/MIDlet",
        None,
        Some("Code"),
    );
    let dropped_bytes = encode_class(
        "Code",
        "java/lang/Object",
        Some("com/vendor/MissingListener"),
        None,
    );
    let jar = stored_zip(&[
        ("LinkageFaultMidlet.class", &midlet_bytes),
        ("Code.class", &dropped_bytes),
    ]);
    let runtime = MidletRuntime::new(
        &jar,
        b"LinkageFaultMidlet",
        Surface::new(32, 32, 0).unwrap(),
    )
    .expect("midlet opens");

    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(runtime, false);
    let fault = boot_midlet_detailed(&mut engine, 50_000, 0).unwrap_err();
    let runtime = engine.inspection();
    let expected_detail = "Code (missing interface com/vendor/MissingListener)";
    let expected_msg =
        format!("MIDlet startApp() failed: java/lang/NoClassDefFoundError: {expected_detail}");
    let cause = runtime
        .lifecycle_exception()
        .expect("lifecycle exception recorded");
    assert_eq!(
        cause.exception_class.as_deref(),
        Some("java/lang/NoClassDefFoundError")
    );
    assert_eq!(cause.exception_message.as_deref(), Some(expected_detail));
    assert_eq!(
        fault.exception_class.as_deref(),
        Some("java/lang/NoClassDefFoundError")
    );
    assert_eq!(fault.exception_message.as_deref(), Some(expected_detail));
    assert_eq!(fault.message, expected_msg);

    let err = engine.advance(0).unwrap_err();
    assert_eq!(
        format_runtime_error("MIDlet stopped with fault", &err, engine.inspection()),
        expected_msg
    );
}
#[cfg(feature = "gui")]
#[test]
#[ignore = "run via python tools/test_snapshot_exchange.py"]
fn desktop_snapshot_exchange() {
    let dir = PathBuf::from(std::env::var_os("KILOX_EXCHANGE").unwrap());
    let runtime = open_runtime(&OpenRuntimeParams {
        jar_bytes: include_bytes!("../../../../tests/fixtures/android-embedding.jar"),
        jad_bytes: None,
        jar_display_name: "android-embedding.jar",
        midlet_number: 1,
        main_class: None,
        width: 240,
        height: 320,
        limits: kilox::session::MidletLimits::frontend_defaults(),
        device_profile: kilox::session::DeviceProfile::SonyEricssonK800i,
    })
    .unwrap();
    let mut runtime = runtime;
    let slot =
        kilox::session::RecordSlot::open_with_limits(&dir, runtime.session().records().limits())
            .unwrap();
    let returning = dir.join("retro").exists();
    assert_eq!(runtime.attach_record_slot(slot).unwrap(), returning);
    let mut session = DesktopSession::from_runtime(runtime, false);
    if returning {
        assert_eq!(
            session.runtime().session().records().get("launches", 1),
            Some([2].as_slice())
        );
    }
    session.boot_detailed(500_000, 1234).unwrap();
    if dir.join("retro").exists() {
        for name in ["retro", "ffi"] {
            let payload = fs::read(dir.join(name)).unwrap();
            session.restore_snapshot_bytes(&payload).unwrap();
            assert_eq!(session.save_snapshot_bytes().unwrap(), payload);
            session.drive_scaled(16_666_667, 500_000).unwrap();
            assert_eq!(
                session.save_snapshot_bytes().unwrap(),
                fs::read(dir.join("next")).unwrap()
            );
        }
    } else {
        session.enqueue_key(KeyInput::Pressed(53));
        fs::write(dir.join("desktop"), session.save_snapshot_bytes().unwrap()).unwrap();
        session.drive_scaled(16_666_667, 500_000).unwrap();
        fs::write(dir.join("next"), session.save_snapshot_bytes().unwrap()).unwrap();
        let pixels = session
            .runtime()
            .session()
            .presented_surface()
            .unwrap()
            .pixels();
        assert!(pixels.iter().any(|&p| p & 0xffffff != 0));
        assert!(pixels.iter().any(|&p| p & 0xffffff == 0xeabe33));
        fs::write(
            dir.join("pixels"),
            pixels
                .iter()
                .flat_map(|p| p.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
