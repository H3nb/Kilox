// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn stub_entry(path: &str, status: SweepStatus, exc: Option<&str>) -> SweepEntry {
    SweepEntry {
        package: Some(PackageIdentity {
            jar_digest: crate::save::content_digest(path.as_bytes()),
            jad_digest: None,
        }),
        relative_path: path.to_owned(),
        midlet_name: None,
        midlet_vendor: None,
        status,
        ticks_completed: 60,
        elapsed_ms: 12,
        non_black_pixels: usize::from(status == SweepStatus::Rendered) * 100,
        total_pixels: 240 * 320,
        first_non_black_tick: Some(0),
        frame_changes: 1,
        frame_hash: 42,
        visible_commands: Vec::new(),
        error_summary: exc.map(str::to_owned),
        exception_class: exc.map(str::to_owned),
        top_frame: None,
        stdout_tail: Vec::new(),
        stderr_tail: Vec::new(),
        thumbnail_path: None,
    }
}

fn stub_meta() -> SweepRunMetadata {
    SweepRunMetadata {
        conditions: Some(SweepConditions::new(
            123,
            kilox::session::MidletLimits::frontend_defaults(),
            Default::default(),
        )),
        target: "roms".to_owned(),
        ticks: 60,
        fps: 60,
        width: 240,
        height: 320,
        device: "k800i".to_owned(),
        step_budget: 50_000,
        timeout_ms: 15_000,
        input_macro: None,
    }
}

#[test]
fn groups_failures_by_frequency_and_diffs_regressions_vs_improvements() {
    let base = SweepReport::build(
        stub_meta(),
        vec![
            stub_entry("a.jar", SweepStatus::Rendered, None),
            stub_entry("b.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
            stub_entry("c.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
            stub_entry("old.jar", SweepStatus::Blank, None),
        ],
        500,
        4,
    );
    assert_eq!(base.summary.top_failures[0].signature, "NullPointer");
    assert_eq!(base.summary.top_failures[0].count, 2);

    let curr = SweepReport::build(
        stub_meta(),
        vec![
            stub_entry("a.jar", SweepStatus::Blank, None),
            stub_entry("b.jar", SweepStatus::Rendered, None),
            stub_entry("c.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
            stub_entry("new.jar", SweepStatus::Rendered, None),
        ],
        450,
        4,
    );

    let diff = SweepDiff::compare(&base, &curr);
    assert_eq!(diff.regressions.len(), 1);
    assert_eq!(diff.regressions[0].relative_path, "a.jar");
    assert_eq!(diff.improvements.len(), 1);
    assert_eq!(diff.improvements[0].relative_path, "b.jar");
    assert_eq!(diff.added, vec!["new.jar"]);
    assert_eq!(diff.removed, vec!["old.jar"]);
}

#[test]
fn visual_diff_computes_pixel_percentage_and_writes_side_by_side_png() {
    let dir =
        std::env::temp_dir().join(format!("kilox-desktop-visdiff-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");

    let before_png = dir.join("before.png");
    let after_png = dir.join("after.png");
    let diff_dir = dir.join("diffs");

    let s_before = Surface::new(4, 4, 0xff10_2030).expect("before surface");
    let mut s_after = Surface::new(4, 4, 0xff10_2030).expect("after surface");
    // Change 4 out of 16 pixels (25%).
    for px in s_after.pixels_mut().iter_mut().take(4) {
        *px = 0xff00_ff00;
    }
    write_png(&before_png, &s_before).expect("write before");
    write_png(&after_png, &s_after).expect("write after");

    let mut e1 = stub_entry("game.jar", SweepStatus::Rendered, None);
    e1.frame_hash = 111;
    e1.thumbnail_path = Some(before_png.to_string_lossy().into_owned());
    let mut e2 = stub_entry("game.jar", SweepStatus::Rendered, None);
    e2.frame_hash = 222;
    e2.thumbnail_path = Some(after_png.to_string_lossy().into_owned());

    let base = SweepReport::build(stub_meta(), vec![e1], 100, 1);
    let curr = SweepReport::build(stub_meta(), vec![e2], 100, 1);
    let diff = SweepDiff::compare_with_visual_dir(&base, &curr, Some(&diff_dir));

    assert_eq!(diff.visual_changes.len(), 1);
    let vc = &diff.visual_changes[0];
    assert!((vc.pixel_diff_percent.unwrap_or(0.0) - 25.0).abs() < 0.01);
    let diff_img = vc
        .diff_image_path
        .as_ref()
        .expect("side-by-side diff PNG should be written");
    assert!(Path::new(diff_img).is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sweep_skips_legacy_and_changed_inputs_before_comparing_status_or_pixels() {
    let base = SweepReport::build(
        stub_meta(),
        vec![stub_entry("demo.jar", SweepStatus::Rendered, None)],
        1,
        1,
    );
    let mut current = base.clone();
    current.entries[0].status = SweepStatus::RuntimeFault;
    assert_eq!(SweepDiff::compare(&base, &current).regressions.len(), 1);
    for i in 0..9 {
        let mut changed = current.clone();
        let meta = &mut changed.metadata;
        let conditions = meta.conditions.as_mut().unwrap();
        match i {
            0 => conditions.clock_ms += 1,
            1 => conditions.object_records += 1,
            2 => {
                conditions.inputs = crate::sweep::macro_script::InputMacro::parse("1:fire").unwrap()
            }
            3 => conditions.rms = crate::save::InitialRms::Empty,
            4 => meta.step_budget += 1,
            5 => meta.device = "generic".into(),
            6 => meta.ticks += 1,
            7 => changed.entries[0].package.as_mut().unwrap().jad_digest = Some("ab".repeat(32)),
            _ => meta.width += 1,
        }
        let diff = SweepDiff::compare(&base, &changed);
        assert_eq!(diff.comparison.different, ["demo.jar"]);
        assert!(diff.regressions.is_empty());
    }
    let mut value = serde_json::to_value(&base).unwrap();
    value["schema_version"] = 1.into();
    value["metadata"]
        .as_object_mut()
        .unwrap()
        .remove("conditions");
    value["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("package");
    let old: SweepReport = serde_json::from_value(value).unwrap();
    let diff = SweepDiff::compare(&old, &current);
    assert!(diff.regressions.is_empty());
    assert_eq!(diff.comparison.insufficient, ["demo.jar"]);
}
