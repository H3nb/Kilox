// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::sync::atomic::AtomicUsize;

fn workspace_fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
}

#[test]
fn parallel_sweep_classifies_rendered_and_corrupt_jars_and_writes_report_and_thumbs() {
    let base_dir =
        std::env::temp_dir().join(format!("kilox-desktop-sweep-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base_dir);
    let roms_dir = base_dir.join("roms");
    let thumbs_dir = base_dir.join("thumbs");
    let report_path = base_dir.join("report.json");
    fs::create_dir_all(&roms_dir).expect("create roms dir");

    let fixtures = workspace_fixtures_dir();
    fs::copy(
        fixtures.join("android-embedding.jar"),
        roms_dir.join("01-rendered.jar"),
    )
    .expect("copy rendered fixture");
    fs::copy(
        fixtures.join("device-lights-45_3.jar"),
        roms_dir.join("02-blank.jar"),
    )
    .expect("copy blank fixture");
    fs::write(roms_dir.join("03-corrupt.jar"), b"not-a-valid-zip").expect("write corrupt jar");

    let config = SweepConfig {
        target: roms_dir.clone(),
        clock_ms: 123,
        recursive: false,
        filter: None,
        jobs: 2,
        ticks: 10,
        fps: 60,
        width: 240,
        height: 320,
        step_budget: 50_000,
        timeout_ms: 10_000,
        device_profile: DeviceProfile::SonyEricssonK800i,
        limits: MidletLimits::frontend_defaults(),
        input_macro_spec: Some("2:fire".to_owned()),
        input_macro: InputMacro::parse("2:fire").expect("valid macro"),
        report_path: Some(report_path.clone()),
        diff_path: None,
        diff_images_dir: None,
        thumbs_dir: Some(thumbs_dir.clone()),
    };

    let progress_hits = AtomicUsize::new(0);
    let report = run_sweep(&config, |_entry, _done, _total| {
        progress_hits.fetch_add(1, Ordering::Relaxed);
    })
    .expect("sweep should succeed");

    assert_eq!(progress_hits.load(Ordering::Relaxed), 3);
    assert_eq!(report.summary.total, 3);
    assert_eq!(report.entries.len(), 3);
    assert_eq!(report.entries[0].relative_path, "01-rendered.jar");
    assert_eq!(report.entries[0].status, SweepStatus::Rendered);
    assert!(report.entries[0].non_black_pixels > 0);
    let thumb_path = report.entries[0]
        .thumbnail_path
        .as_ref()
        .expect("rendered jar should have PNG thumbnail");
    assert!(Path::new(thumb_path).is_file());

    assert_eq!(report.entries[1].relative_path, "02-blank.jar");
    assert_eq!(report.entries[1].status, SweepStatus::Blank);

    assert_eq!(report.entries[2].relative_path, "03-corrupt.jar");
    assert_eq!(report.entries[2].status, SweepStatus::LoadError);
    assert_eq!(report.summary.rendered, 1);
    assert_eq!(report.summary.blank, 1);
    assert_eq!(report.summary.load_error, 1);

    report
        .write_json(&report_path)
        .expect("report json should write");
    let reloaded = SweepReport::read_json(&report_path).expect("report json should reload");
    assert_eq!(reloaded, report);

    let _ = fs::remove_dir_all(&base_dir);
}

#[test]
fn sweep_same_filename_different_bytes_is_not_a_regression() {
    let dir = std::env::temp_dir().join(format!("kilox-changed-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let jar = dir.join("same.jar");
    fs::copy(workspace_fixtures_dir().join("android-embedding.jar"), &jar).unwrap();
    let cfg = crate::sweep::config::parse_sweep_config(
        [jar.to_str().unwrap(), "--clock-ms", "123", "--ticks", "2"].map(str::to_owned),
    )
    .unwrap()
    .unwrap();
    let run = || run_sweep(&cfg, |_, _, _| {}).unwrap();
    let baseline = run();
    assert_eq!(baseline.metadata.conditions.as_ref().unwrap().clock_ms, 123);
    fs::write(
        jar.with_extension("jad"),
        "MIDlet-Name: wrong\nMIDlet-Name: duplicate\n",
    )
    .unwrap();
    let fallback = run();
    assert_eq!(
        SweepDiff::compare(&baseline, &fallback)
            .comparison
            .equivalent,
        1
    );
    let descriptor = |value| {
        format!("MIDlet-Name: Android Embedding Probe\nMIDlet-Vendor: Kilox\nMIDlet-Version: 1.0.0\nMIDlet-Jar-URL: same.jar\nMIDlet-Jar-Size: {}\nX-Option: {value}\n",fs::metadata(&jar).unwrap().len())
    };
    fs::write(jar.with_extension("jad"), descriptor(1)).unwrap();
    let paired = run();
    assert!(paired.entries[0]
        .package
        .as_ref()
        .unwrap()
        .jad_digest
        .is_some());
    fs::write(jar.with_extension("jad"), descriptor(2)).unwrap();
    assert_eq!(
        SweepDiff::compare(&paired, &run()).comparison.different,
        ["same.jar"]
    );
    fs::remove_file(jar.with_extension("jad")).unwrap();
    fs::write(&jar, b"broken").unwrap();
    let changed = run();
    assert_eq!(changed.entries[0].status, SweepStatus::LoadError);
    let diff = SweepDiff::compare(&baseline, &changed);
    assert!(diff.regressions.is_empty());
    assert_eq!(diff.comparison.different, ["same.jar"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sweep_keeps_lifecycle_outcomes_and_boot_frame_on_timeout() {
    let run = |jar: &str, class: Option<&str>, timeout| {
        let jar_path = workspace_fixtures_dir().join(jar);
        let mut config =
            crate::sweep::config::parse_sweep_config([jar_path.to_string_lossy().into_owned()])
                .unwrap()
                .unwrap();
        config.timeout_ms = timeout;
        let bytes = fs::read(&jar_path).unwrap();
        let (rt, _) = crate::session::open_runtime_detailed(&OpenRuntimeParams {
            jar_bytes: &bytes,
            jad_bytes: None,
            jar_display_name: jar,
            midlet_number: 1,
            main_class: class,
            width: config.width,
            height: config.height,
            limits: config.limits,
            device_profile: config.device_profile,
        })
        .unwrap();
        run_guest(
            &DiscoveredJar {
                jar_path,
                jad_path: None,
                relative_path: jar.into(),
            },
            &config,
            Instant::now(),
            Default::default(),
            rt,
        )
    };
    let clean = run(
        "midlet-notifications.jar",
        Some("MidletNotifyFailureProof"),
        10000,
    );
    assert_eq!(clean.status, SweepStatus::CleanExit);
    assert_eq!(clean.ticks_completed, 1);
    assert!(clean.exception_class.is_none());
    let failed = run("midlet-faults.jar", Some("MidletStartFaultProof"), 0);
    assert_eq!(failed.status, SweepStatus::RuntimeFault);
    assert_eq!(
        failed.exception_class.as_deref(),
        Some("MidletLifecycleFault")
    );
    let timed = run("android-embedding.jar", None, 0);
    assert_eq!(timed.status, SweepStatus::Timeout);
    assert_eq!(timed.ticks_completed, 0);
    assert_eq!(timed.first_non_black_tick, Some(0));
    assert!(timed.non_black_pixels > 0);
}
