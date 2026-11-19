// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{fs, io::Write, path::PathBuf, process::Command, sync::OnceLock, time::SystemTime};

const TRANSFER: &str = "KILOX_WAVE_TRANSFER";

fn wave() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend(126u32.to_le_bytes());
    bytes.extend(b"WAVE");
    bytes.extend(b"fmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(8_000u32.to_le_bytes());
    bytes.extend(8_000u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(8u16.to_le_bytes());
    bytes.extend(b"JUNK");
    bytes.extend(1u32.to_le_bytes());
    bytes.extend([12, 0]);
    bytes.extend(b"data");
    bytes.extend(80u32.to_le_bytes());
    bytes.extend([0, 128, 255].into_iter().cycle().take(80));
    bytes
}

fn suite() -> &'static [u8] {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Wave Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Wave, , audio.WaveMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "audio/WaveMidlet.class",
                include_bytes!("fixtures/compiled/WaveMidlet.class"),
            ),
            (
                "audio/ShortReads.class",
                include_bytes!("fixtures/compiled/ShortReads.class"),
            ),
            ("audio/wave.wav", &wave()[..]),
            ("audio/bad.wav", &b"RIFF\xff\xff\xff\x7fWAVE"[..]),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn runtime() -> MidletRuntime<'static> {
    MidletRuntime::new_from_package(suite(), None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn field(vm: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing integer field");
    };
    value
}

fn check_voice(vm: &MidletRuntime<'_>, frame: usize, remaining: i32) {
    let mut voices = vm.session().playing_audio();
    let voice = voices.next().unwrap();
    assert_eq!((voice.sample_rate_hz, voice.channels), (8_000, 1));
    assert_eq!(
        (voice.frame, voice.remaining_passes, voice.volume),
        (frame, remaining, 45)
    );
    assert_eq!(&voice.samples[..3], &[-32_768, 0, 32_512]);
    assert_eq!(voice.samples.len(), 80);
    let mut chunk = [0; 100];
    let written = voice.write_interleaved(&mut chunk);
    if frame == 16 {
        assert_eq!(written, 100);
        assert_eq!(&chunk[64..67], &[-14_745, 0, 14_630]);
    } else {
        assert_eq!(written, 72);
    }
    assert!(voices.next().is_none());
}

fn load_and_play(vm: &mut MidletRuntime<'_>) {
    assert_eq!(
        vm.run(4096).unwrap(),
        SchedulerRunStop::Quiescent,
        "ready {}",
        field(vm, b"ready")
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(field(vm, b"ready"), 1);
    check_voice(vm, 16, 2);
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(18_000_000)
    );
    assert_eq!(
        vm.drive(9_000_000, 4096).unwrap(),
        SchedulerRunStop::Quiescent
    );
    check_voice(vm, 8, 1);
    vm.pause();
    assert!(vm.session().playing_audio().next().is_none());
    vm.resume();
    check_voice(vm, 8, 1);
}

fn finish(vm: &mut MidletRuntime<'_>) {
    check_voice(vm, 8, 1);
    assert_eq!(
        vm.drive(9_000_000, 4096).unwrap(),
        SchedulerRunStop::Complete
    );
    assert!(vm.session().playing_audio().next().is_none());
    vm.request_pause().unwrap();
    assert_eq!(vm.run(4096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(vm, b"verified"), 1);
    assert_eq!(field(vm, b"closes"), 1);
}

#[test]
fn wave_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let loading = fs::read(&path).unwrap();
    let playback = fs::read(path.with_extension("playing")).unwrap();
    let expected = fs::read(path.with_extension("final")).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&loading).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), loading);
    load_and_play(&mut vm);
    assert_eq!(vm.checkpoint().unwrap(), playback);

    let mut restored = runtime();
    restored.restore_checkpoint(&playback).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), playback);
    finish(&mut restored);
    assert_eq!(restored.checkpoint().unwrap(), expected);
}

#[test]
fn packaged_wave_short_reads_and_playback_resume_in_a_new_process() {
    let mut vm = runtime();
    assert_eq!(vm.run(4096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    for _ in 0..512 {
        if field(&vm, b"reads") == 2 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(field(&vm, b"reads"), 2);
    let loading = vm.checkpoint().unwrap();
    load_and_play(&mut vm);
    let playback = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-wave-{}-{nonce}", std::process::id()));
    let playing = path.with_extension("playing");
    let expected = path.with_extension("final");
    fs::write(&path, loading).unwrap();
    fs::write(&playing, playback).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "wave_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(playing).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
