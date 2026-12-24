// SPDX-License-Identifier: MPL-2.0
//! Read independent SDK6 reference bytes. Never regenerate during normal tests.
use kilox_ffi::{EngineConfig, KiloxEngine, PlatformRequestDisposition, RunStatus};
use std::{fs, path::PathBuf};

const BOOT: &[u8] = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
const RMS: &[u8] = include_bytes!("../../../tests/fixtures/android-embedding.jar");
const UI: &[u8] = include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar");
const REQUEST: &[u8] = include_bytes!("../../../tests/fixtures/platform-request-48_0.jar");

fn open(jar: &[u8]) -> KiloxEngine {
    let mut e = if jar == REQUEST {
        KiloxEngine::prepare_runtime_for_class(
            jar,
            b"PlatformRequestMidlet",
            16,
            24,
            EngineConfig::default(),
        )
        .unwrap()
    } else {
        KiloxEngine::prepare_runtime(jar, None, 1, 16, 24, EngineConfig::default()).unwrap()
    };
    if jar == REQUEST {
        e.queue_platform_requests(|_| Some(PlatformRequestDisposition::AfterMidletExit));
    }
    if jar == BOOT {
        e.set_boot_budget(65536);
    }
    e
}

fn read(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(name),
    )
    .unwrap()
}

#[test]
#[ignore = "explicit fixture generation into a new external directory only"]
fn produce_reference() {
    let dir = PathBuf::from(std::env::var_os("KILOX_REFERENCE_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    let write = |name: &str, e: &mut KiloxEngine| {
        fs::write(dir.join(name), e.save_state().unwrap()).unwrap()
    };
    let mut boot = open(BOOT);
    write("constructor.bin", &mut boot);
    for dt in [0, 0, 0] {
        boot.advance(dt).unwrap();
    }
    write("activation.bin", &mut boot);
    let mut game = open(RMS);
    game.advance(0).unwrap();
    fs::write(dir.join("records.bin"), game.export_rms_bytes().unwrap()).unwrap();
    write("active.bin", &mut game);
    game.pause();
    write("paused.bin", &mut game);
    for (name, jar) in [("ui.bin", UI), ("request.bin", REQUEST)] {
        let mut e = open(jar);
        e.advance(0).unwrap();
        write(name, &mut e);
    }
}

#[test]
fn startup_checkpoints_continue_on_virtual_time() {
    for name in ["constructor.bin", "activation.bin"] {
        let mut e = open(BOOT);
        e.load_state(&read(name)).unwrap();
        assert!(e.is_booting());
        if name == "constructor.bin" {
            assert_eq!(e.advance(0).unwrap().execution, RunStatus::BudgetExhausted);
            e.advance(0).unwrap();
        }
        assert_eq!(e.advance(0).unwrap().execution, RunStatus::Quiescent);
        e.advance(10_000_000).unwrap();
        assert!(!e.is_booting());
        e.advance(1_000_000).unwrap();
        assert_eq!(e.cpu_frame().unwrap()[0], 0xff112233);
    }
}

#[test]
fn records_pause_audio_and_failed_restore() {
    let mut e = open(RMS);
    let records = read("records.bin");
    assert_ne!(e.export_rms_bytes().unwrap(), records);
    e.import_rms_bytes(&records).unwrap();
    assert_eq!(e.export_rms_bytes().unwrap(), records);
    e.load_state(&read("paused.bin")).unwrap();
    assert_eq!(e.advance(0).unwrap().execution, RunStatus::Paused);
    e.load_state(&read("active.bin")).unwrap();
    assert!(e.take_restore_audio_warning().is_none());
    let mut pcm = [0; 2048];
    e.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().any(|s| *s != 0));
    let stable = e.save_state().unwrap();
    let mut bad = read("paused.bin");
    bad[40] ^= 1;
    for invalid in [&bad[..], &stable[..stable.len() - 1], &read("ui.bin")] {
        assert!(e.load_state(invalid).is_err());
        assert_eq!(e.export_rms_bytes().unwrap(), records);
        assert_eq!(e.save_state().unwrap(), stable);
    }
}

#[test]
fn restored_ui_and_platform_requests_use_fresh_handles() {
    let mut e = open(UI);
    e.load_state(&read("ui.bin")).unwrap();
    let field = e.text_input(0).unwrap();
    assert_eq!(field.initial_text.as_deref(), Some("A"));
    let id = e.open_text_input(&field).unwrap();
    e.load_state(&read("ui.bin")).unwrap();
    assert!(!e.submit_text_input(id, None).unwrap());
    let mut request = open(REQUEST);
    request.load_state(&read("request.bin")).unwrap();
    let old = request.pending_platform_ticket().unwrap();
    request.load_state(&read("request.bin")).unwrap();
    assert!(request.respond_platform_request(old, false).is_err());
    let fresh = request.pending_platform_ticket().unwrap();
    assert_eq!(request.respond_platform_request(fresh, false), Ok(None));
}
