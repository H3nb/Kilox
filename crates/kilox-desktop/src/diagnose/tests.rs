// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::{Path, PathBuf};

use crate::replay::InputRecording;

use super::analysis::StallKind;
use super::*;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn diagnose_emits_api_audit_checkpoints_contact_sheet_and_json() {
    let out_dir = std::env::temp_dir().join(format!(
        "kilox-desktop-diagnose-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);

    let cfg = parse_diagnose_config([
        fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
        "--ticks".to_owned(),
        "6".to_owned(),
        "--frames-at".to_owned(),
        "1,3,6".to_owned(),
        "--out-dir".to_owned(),
        out_dir.to_string_lossy().into_owned(),
    ])
    .expect("diagnose config should parse")
    .expect("diagnose config should not be help");

    let report = run_diagnose(&cfg).expect("diagnose should run");
    assert_eq!(report.outcome, "rendered");
    assert!(report
        .package_audit
        .detected_apis
        .iter()
        .any(|api| api == "jsr184_m3g"));
    assert!(report.trace.enabled);
    assert!(report
        .trace
        .events
        .iter()
        .any(|ev| ev.category == "lcdui" && ev.summary.starts_with("Display.setCurrent(")));
    assert_eq!(report.checkpoints.len(), 3);
    let sheet = report
        .artifacts
        .contact_sheet_png
        .as_ref()
        .expect("contact sheet should be written");
    assert!(Path::new(sheet).is_file());
    let json_path = report
        .artifacts
        .report_json
        .as_ref()
        .expect("diagnosis.json should be written");
    assert!(Path::new(json_path).is_file());

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn diagnose_reports_granular_load_signature_when_manifest_is_missing() {
    let cfg = parse_diagnose_config([
        fixture_path("canvas-scene-45_3.jar")
            .to_string_lossy()
            .into_owned(),
        "--ticks".to_owned(),
        "5".to_owned(),
    ])
    .expect("config should parse")
    .expect("not help");

    let report = run_diagnose(&cfg).expect("diagnose should return load_error report");
    assert_eq!(report.outcome, "load_error");
    assert_eq!(report.stall_diagnosis.kind, StallKind::LoadFailed);
    let sig = report
        .failure_signature
        .as_deref()
        .expect("failure signature should be populated");
    assert!(
        sig.contains("MissingManifest"),
        "expected granular MissingManifest signature, got '{sig}'"
    );
}

#[test]
fn diagnose_replays_krec_json_and_verifies_golden_frame_hash() {
    let base_cfg = parse_diagnose_config([
        fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
        "--ticks".to_owned(),
        "6".to_owned(),
    ])
    .expect("base diagnose config")
    .expect("not help");
    let base_report = run_diagnose(&base_cfg).expect("base diagnose run");
    assert_eq!(base_report.outcome, "rendered");

    let replay_path = std::env::temp_dir().join(format!(
        "kilox-diagnose-replay-{}.krec.json",
        std::process::id()
    ));
    let recording = InputRecording {
        schema_version: 1,
        initial: None,
        jar_name: Some("m3g-world.jar".to_owned()),
        package_digest: None,
        width: 240,
        height: 320,
        fps: 60,
        total_ticks: 6,
        expected_final_frame_hash: Some(base_report.final_frame_hash),
        events: Vec::new(),
    };
    recording.save(&replay_path).expect("save replay");

    let replay_cfg = parse_diagnose_config([
        fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
        "--replay".to_owned(),
        replay_path.to_string_lossy().into_owned(),
    ])
    .expect("replay diagnose config")
    .expect("not help");
    assert_eq!(replay_cfg.ticks, 6);

    let replay_report = run_diagnose(&replay_cfg).expect("replay diagnose run");
    let _ = fs::remove_file(&replay_path);

    assert_eq!(replay_report.ticks_completed, 6);
    assert_eq!(replay_report.final_frame_hash, base_report.final_frame_hash);
    assert_eq!(replay_report.replay_hash_match, Some(true));
    let mut truncated = replay_cfg;
    truncated.ticks = 5;
    assert_eq!(run_diagnose(&truncated).unwrap().replay_hash_match, None);
}

#[test]
fn lifecycle_exit_uses_callback_outcome_even_without_trace() {
    for trace in ["none", "exceptions"] {
        let diagnose = |jar: &str, class: &str| {
            let cfg = parse_diagnose_config([
                fixture_path(jar).to_string_lossy().into_owned(),
                "--class".to_owned(),
                class.to_owned(),
                "--trace".to_owned(),
                trace.to_owned(),
            ])
            .unwrap()
            .unwrap();
            run_diagnose(&cfg).unwrap()
        };
        let clean = diagnose("midlet-notifications.jar", "MidletNotifyFailureProof");
        assert_eq!(clean.outcome, "clean_exit");
        assert_eq!(clean.ticks_completed, 1);
        assert!(clean.fault.is_none());
        assert!(clean.failure_signature.is_none());

        let failed = diagnose("midlet-faults.jar", "MidletStartFaultProof");
        assert_eq!(failed.outcome, "boot_fault");
        let fault = failed.fault.unwrap();
        assert_eq!(
            fault.exception_class.as_deref(),
            Some("MidletLifecycleFault")
        );
        assert!(fault.message.contains("startApp"));
        assert!(fault
            .top_frame
            .unwrap()
            .starts_with("MidletStartFaultProof.startApp()V@pc="));
        let ctor = diagnose("midlet-faults.jar", "MidletConstructorFaultProof");
        assert_eq!(ctor.outcome, "boot_fault");
        let fault = ctor.fault.unwrap();
        assert_eq!(
            fault.exception_class.as_deref(),
            Some("java/lang/RuntimeException")
        );
        assert!(fault.message.contains("constructor"));
        let normal = diagnose("midlet-notifications.jar", "MidletConstructorNotifyProof");
        assert_eq!(normal.outcome, "clean_exit");
        assert!(normal.fault.is_none());
    }
}

#[test]
fn start_failure_after_boot_is_a_runtime_fault() {
    let mut config = parse_diagnose_config([
        fixture_path("midlet-faults.jar")
            .to_string_lossy()
            .into_owned(),
        "--class".to_owned(),
        "MidletStartFaultProof".to_owned(),
        "--trace".to_owned(),
        "none".to_owned(),
    ])
    .unwrap()
    .unwrap();
    // Split the short fixture callback across slices without a synthetic busy loop.
    config.step_budget = 1;
    let report = run_diagnose(&config).unwrap();
    assert_eq!(report.outcome, "runtime_fault");
    assert!(report.ticks_completed > 0);
    let fault = report.fault.unwrap();
    assert_eq!(
        fault.exception_class.as_deref(),
        Some("MidletLifecycleFault")
    );
    assert!(fault.message.contains("startApp"));
    assert!(report
        .failure_signature
        .unwrap()
        .contains("MidletStartFaultProof.startApp()V@pc="));
}

#[test]
fn diagnose_replay_uses_recorded_clock_and_reads_once() {
    let path =
        std::env::temp_dir().join(format!("kilox-diagnose-clock-{}.json", std::process::id()));
    let jar = fixture_path("wall-clock-midlet.jar")
        .to_string_lossy()
        .into_owned();
    let cfg = crate::config::RunConfig::parse(
        [
            jar.as_str(),
            "--record",
            path.to_str().unwrap(),
            "--smoke-ticks",
            "6",
            "--width",
            "32",
            "--height",
            "32",
            "--fps",
            "30",
            "--budget",
            "45000",
        ]
        .map(str::to_owned),
    )
    .unwrap()
    .unwrap();
    crate::runner::run(&cfg).unwrap();
    let cfg = parse_diagnose_config([
        jar,
        "--replay".to_owned(),
        path.to_string_lossy().into_owned(),
    ])
    .unwrap()
    .unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(
        (cfg.width, cfg.height, cfg.fps, cfg.step_budget),
        (32, 32, 30, 45000)
    );
    assert_eq!(run_diagnose(&cfg).unwrap().replay_hash_match, Some(true));
}

#[test]
fn diagnose_populates_performance_summary_and_human_report() {
    let jar = fixture_path("wall-clock-midlet.jar")
        .to_string_lossy()
        .into_owned();
    let cfg = parse_diagnose_config([jar, "--ticks".to_owned(), "6".to_owned()])
        .unwrap()
        .unwrap();
    let report = run_diagnose(&cfg).unwrap();
    let perf = &report.performance;
    assert!(perf.hot_burst_entries > 0 || perf.slow_steps > 0);
    assert!(perf.slow_steps_per_1k >= 0.0 && perf.slow_steps_per_1k <= 1000.0);
    let human = super::analysis::format_human_report(&report);
    assert!(human.contains("Performance:"));
    assert!(human.contains("2D/3D: getRGB="));

    let synthetic = super::perf_summary::from_stats(
        kilox::execution::ExecutionStats {
            hot_burst_entries: 10,
            hot_burst_steps: 900,
            slow_steps: 100,
            yield_count: 5,
            spin_yield_early_stops: 2,
            paint_steps: 250,
        },
        kilox::execution::MidpPerfStats {
            get_rgb_calls: 3,
            draw_rgb_calls: 7,
            m3g_render_calls: 11,
        },
        2,
    );
    assert!((synthetic.slow_steps_per_1k - 100.0).abs() < 0.01);
    assert_eq!(synthetic.spin_yield_ticks, 2);
    assert_eq!(synthetic.get_rgb_calls, 3);
    assert_eq!(synthetic.draw_rgb_calls, 7);
    assert_eq!(synthetic.m3g_render_calls, 11);
}
