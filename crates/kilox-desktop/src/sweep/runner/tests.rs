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
    fs::write(&jar, b"broken").unwrap();
    let changed = run();
    assert_eq!(changed.entries[0].status, SweepStatus::LoadError);
    let diff = SweepDiff::compare(&baseline, &changed);
    assert!(diff.regressions.is_empty());
    assert_eq!(diff.comparison.different, ["same.jar"]);
    fs::remove_dir_all(dir).unwrap();
}
