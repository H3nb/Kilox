// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::config::RunConfig;
use crate::runner;

fn config(name: &str, flags: &[&str]) -> RunConfig {
    let jar = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name);
    RunConfig::parse(
        std::iter::once(jar.to_string_lossy().into_owned()).chain(
            [
                "--no-save",
                "--smoke-ticks",
                "6",
                "--width",
                "32",
                "--height",
                "32",
            ]
            .into_iter()
            .chain(flags.iter().copied())
            .map(str::to_owned),
        ),
    )
    .unwrap()
    .unwrap()
}

#[test]
fn replay_smoke_saves_even_without_input_and_propagates_write_errors() {
    let path = std::env::temp_dir().join(format!("kilox-smoke-{}.json", std::process::id()));
    let mut cfg = config("wall-clock-midlet.jar", &[]);
    cfg.record_path = Some(path.clone());
    runner::run(&cfg).unwrap();
    let rec = InputRecording::load(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(rec.total_ticks, 6);
    assert!(rec.events.is_empty());
    assert!(rec.expected_final_frame_hash.is_some());
    cfg.record_path = Some(std::env::temp_dir());
    assert!(runner::run(&cfg).unwrap_err().contains("write replay"));
}

#[test]
fn replay_records_only_completed_ticks_when_guest_exits() {
    let path = std::env::temp_dir().join(format!("kilox-exit-{}.json", std::process::id()));
    let mut cfg = config(
        "midlet-notifications.jar",
        &["--class", "MidletNotifyFailureProof"],
    );
    cfg.record_path = Some(path.clone());
    runner::run(&cfg).unwrap();
    let rec = InputRecording::load(&path).unwrap();
    assert_eq!(rec.total_ticks, 1);
    cfg.record_path = None;
    cfg.replay_path = Some(path.clone());
    cfg.replay_strict = true;
    InputRecording {
        total_ticks: 6,
        ..rec.clone()
    }
    .save(&path)
    .unwrap();
    assert!(runner::run(&cfg).unwrap_err().contains("tick mismatch"));
    fs::remove_file(path).unwrap();
    assert!(rec.total_ticks < 6);
    assert!(rec.expected_final_frame_hash.is_some());
}

pub(super) fn example() -> InputRecording {
    let cfg = config("wall-clock-midlet.jar", &[]);
    let jar = fs::read(&cfg.jar_path).unwrap();
    let params = crate::session::OpenRuntimeParams {
        jar_bytes: &jar,
        jad_bytes: None,
        jar_display_name: "test",
        midlet_number: 1,
        main_class: None,
        width: 32,
        height: 32,
        limits: cfg.limits,
        device_profile: cfg.device_profile,
    };
    let rt = crate::session::open_runtime(&params).unwrap();
    InputRecording::start(
        &cfg,
        &rt,
        InitialState::new(&params, None, 12345, cfg.step_budget),
    )
}

#[test]
fn replay_strict_checks_prerequisites_and_final_frame() {
    let path = std::env::temp_dir().join(format!("kilox-strict-{}.json", std::process::id()));
    let mut cfg = config("wall-clock-midlet.jar", &[]);
    cfg.record_path = Some(path.clone());
    runner::run(&cfg).unwrap();
    let rec = InputRecording::load(&path).unwrap();
    assert_eq!(
        rec.initial.as_ref().unwrap().rms,
        crate::save::InitialRms::Disabled
    );
    cfg.record_path = None;
    cfg.replay_path = Some(path.clone());
    cfg.replay_strict = true;
    runner::run(&cfg).unwrap();
    for flag in [
        ["--heap-objects", "1000"],
        ["--budget", "800"],
        ["--device", "generic"],
        ["--width", "64"],
        ["--fps", "30"],
    ] {
        let mut other = config("wall-clock-midlet.jar", &flag);
        other.replay_path = cfg.replay_path.clone();
        other.replay_strict = true;
        assert!(runner::run(&other).unwrap_err().contains("mismatch"));
    }
    for (message, mutated) in [
        (
            "digest",
            InputRecording {
                package_digest: None,
                ..rec.clone()
            },
        ),
        (
            "missing expected",
            InputRecording {
                expected_final_frame_hash: None,
                ..rec.clone()
            },
        ),
        (
            "frame hash mismatch",
            InputRecording {
                expected_final_frame_hash: Some(rec.expected_final_frame_hash.unwrap() ^ 1),
                ..rec.clone()
            },
        ),
        (
            "v1",
            InputRecording {
                schema_version: 1,
                ..rec.clone()
            },
        ),
        (
            "missing initial",
            InputRecording {
                initial: None,
                ..rec.clone()
            },
        ),
    ] {
        mutated.save(&path).unwrap();
        assert!(runner::run(&cfg).unwrap_err().contains(message));
    }
    fs::write(&path, b"{").unwrap();
    assert!(runner::run(&cfg).unwrap_err().contains("parse replay"));
    fs::remove_file(path).unwrap();
}

#[test]
fn replay_rejects_conflicting_flags() {
    for args in [
        vec!["--replay-strict"],
        vec!["--replay", "x"],
        vec!["--smoke-ticks", "1", "--record", "a", "--replay", "b"],
    ] {
        assert!(RunConfig::parse(std::iter::once("a.jar").chain(args).map(str::to_owned)).is_err());
    }
}

#[test]
fn replay_dispatches_input_only_when_due_in_stable_order() {
    let cfg = config("wall-clock-midlet.jar", &[]);
    let jar = fs::read(&cfg.jar_path).unwrap();
    let rt = crate::session::open_runtime(&crate::session::OpenRuntimeParams {
        jar_bytes: &jar,
        jad_bytes: None,
        jar_display_name: "test",
        midlet_number: 1,
        main_class: None,
        width: 32,
        height: 32,
        limits: cfg.limits,
        device_profile: cfg.device_profile,
    })
    .unwrap();
    let mut session = DesktopSession::from_runtime(rt, false);
    let mut input = example();
    input.total_ticks = 3;
    input.events = vec![
        RecordedInputEvent {
            tick: 2,
            kind: RecordedEventKind::KeyPress { code: 42 },
        },
        RecordedInputEvent {
            tick: 1,
            kind: RecordedEventKind::KeyPress { code: -5 },
        },
        RecordedInputEvent {
            tick: 1,
            kind: RecordedEventKind::KeyRelease { code: -5 },
        },
    ];
    let path = std::env::temp_dir().join(format!("kilox-events-{}.json", std::process::id()));
    input.save(&path).unwrap();
    let mut player = InputReplayer::new(InputRecording::load(&path).unwrap());
    fs::remove_file(path).unwrap();
    assert_eq!(player.apply_tick(0, &mut session).unwrap(), 0);
    assert_eq!(player.apply_tick(1, &mut session).unwrap(), 2);
    assert_eq!(
        session
            .runtime()
            .session()
            .timeline()
            .ready_input()
            .unwrap()
            .key,
        KeyInput::Pressed(-5)
    );
    assert_eq!(player.apply_tick(1, &mut session).unwrap(), 0);
    assert_eq!(player.apply_tick(2, &mut session).unwrap(), 1);
}

#[test]
fn replay_requires_the_same_initial_save_and_rejects_an_unavailable_slot() {
    use crate::save::InitialRms;
    use kilox::session::RecordSlot;
    let dir = std::env::temp_dir().join(format!("kilox-record-rms-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("run.json");
    let mut cfg = config("android-embedding.jar", &[]);
    cfg.no_save = false;
    cfg.save_dir = Some(dir.clone());
    cfg.record_path = Some(path.clone());
    let capture = || {
        runner::run(&cfg).unwrap();
        InputRecording::load(&path).unwrap().initial.unwrap().rms
    };
    assert_eq!(capture(), InitialRms::Empty);
    let mut second = cfg.clone();
    second.save_dir = Some(dir.join("second"));
    second.record_path = None;
    // Seed both slots at the same guest time. The RMS digest includes
    // modification times, even when the record payloads are identical.
    second.replay_path = Some(path.clone());
    second.replay_strict = true;
    runner::run(&second).unwrap();
    assert!(matches!(capture(), InitialRms::Digest(_)));
    assert!(!fs::read_to_string(&path).unwrap().contains("launches"));
    let mut replay = second;
    replay.record_path = None;
    replay.replay_path = Some(path.clone());
    replay.replay_strict = true;
    runner::run(&replay).unwrap();

    assert!(runner::run(&replay)
        .unwrap_err()
        .contains("configuration mismatch"));
    replay.save_dir = cfg.save_dir.clone();
    let lease = RecordSlot::open(&dir).unwrap();
    assert_eq!(capture(), InitialRms::Unknown);
    assert!(runner::run(&replay)
        .unwrap_err()
        .contains("unknown initial RMS"));
    drop(lease);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replay_smoke_reports_failed_start_instead_of_clean_exit() {
    let cfg = config("midlet-faults.jar", &["--class", "MidletStartFaultProof"]);
    assert!(runner::run(&cfg).unwrap_err().contains("startApp"));
}

fn widget_session() -> DesktopSession {
    let rt = kilox::session::MidletRuntime::new_from_package_with_heap_profile(
        include_bytes!("../../../../tests/fixtures/lcdui-widgets-48_0.jar"),
        None,
        1,
        kilox::surface::Surface::new(120, 120, 0xffffffff).unwrap(),
        kilox::session::MidletHeapProfile::Large,
    )
    .unwrap();
    let mut session = DesktopSession::from_runtime(rt, false);
    session.boot_detailed(100_000, 12345).unwrap();
    session
}

#[test]
fn native_text_replays_in_fresh_process() {
    const CHILD: &str = "KILOX_TEST_TEXT_REPLAY";
    let mut session = widget_session();
    if let Some(path) = std::env::var_os(CHILD) {
        let rec = InputRecording::load(Path::new(&path)).unwrap();
        let mut rep = InputReplayer::new(rec);
        assert_eq!(rep.apply_tick(0, &mut session).unwrap(), 3);
        session.drive_detailed(16_000_000, 100_000, 0).unwrap();
        assert_eq!(
            session
                .runtime()
                .text_input(0)
                .unwrap()
                .initial_text
                .as_deref(),
            Some("日🚀B")
        );
        let snap = session.save_snapshot_bytes().unwrap();
        assert!(snap == fs::read(Path::new(&path).with_extension("state")).unwrap());
        println!("text replay matched");
        return;
    }
    let mut rec = InputRecorder::new(example());
    for value in ["one", "日🚀"] {
        let target = session.runtime().text_input(0).unwrap();
        let id = session.engine.open_text_input(&target).unwrap();
        commit_editor(&mut session, Some(&mut rec), id, &target, value).unwrap();
        let mut events = Vec::new();
        session.engine.drain_events(&mut events);
        assert!(
            matches!(events.last(),Some(kilox_ffi::HostEvent::TextInputClosed{request_id}) if *request_id==id)
        );
    }
    let key = KeyInput::Pressed(66);
    session.enqueue_key(key);
    rec.record_key(key);
    session.drive_detailed(16_000_000, 100_000, 0).unwrap();
    rec.advance_tick();
    let path = std::env::temp_dir().join(format!("kilox-text-{}.json", std::process::id()));
    rec.finish(None).save(&path).unwrap();
    fs::write(
        path.with_extension("state"),
        session.save_snapshot_bytes().unwrap(),
    )
    .unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["native_text_replays_in_fresh_process", "--nocapture"])
        .env(CHILD, &path)
        .output()
        .unwrap();
    fs::remove_file(path.with_extension("state")).unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).contains("text replay matched"),
        "{result:?}"
    );
}

#[test]
fn password_edit_marks_recording_unplayable_without_value() {
    use kilox::execution::midp::*;
    let mut session = widget_session();
    let slot = session
        .runtime()
        .session()
        .scheduler()
        .visible_commands()
        .position(|c| String::from_utf16_lossy(c.short_label) == "Mask")
        .unwrap();
    assert!(session.activate_softkey(slot));
    session.drive_detailed(16_000_000, 100_000, 0).unwrap();
    let t = session.runtime().text_input(0).unwrap();
    assert!(t.sensitive() && t.initial_text.is_none());
    let mut rec = InputRecorder::new(example());
    rec.record_host_key(session.runtime(), KeyInput::Pressed(49));
    assert!(matches!(
        rec.0.events[0].kind,
        RecordedEventKind::SensitiveTextOmitted
    ));
    let id = session.engine.open_text_input(&t).unwrap();
    commit_editor(&mut session, Some(&mut rec), id, &t, "s3cret").unwrap();
    rec.advance_tick();
    let rec = rec.finish(None);
    assert!(!format!("{rec:?}").contains("s3cret"));
    let path = std::env::temp_dir().join(format!("kilox-mask-{}.json", std::process::id()));
    rec.save(&path).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("s3cret"));
    assert!(InputRecording::load(&path)
        .unwrap_err()
        .contains("sensitive text"));
    fs::remove_file(path).unwrap();
}
