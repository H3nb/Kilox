// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use kilox::{
    execution::CheckpointError,
    session::{MidletError, SessionError},
};
use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_WAVE_TRANSFER";
#[cfg(feature = "legacy-checkpoint")]
const LISTENER_TRANSFER: &str = "KILOX_PLAYER_LISTENER_TRANSFER";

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

fn pack_suite(class: &str, classes: &[(&str, &[u8])], wave_bytes: &[u8]) -> Vec<u8> {
    let manifest = format!(
        "Manifest-Version: 1.0\n\
MIDlet-Name: Wave Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Wave, , {class}\n\n"
    );
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for (name, bytes) in [
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("audio/wave.wav", wave_bytes),
        ("audio/bad.wav", &b"RIFF\xff\xff\xff\x7fWAVE"[..]),
    ]
    .into_iter()
    .chain(classes.iter().copied())
    {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap()
}

fn suite() -> &'static [u8] {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| wave_suite(&wave()))
}

fn wave_suite(bytes: &[u8]) -> Vec<u8> {
    pack_suite(
        "audio.WaveMidlet",
        &[
            (
                "audio/WaveMidlet.class",
                include_bytes!("fixtures/compiled/WaveMidlet.class"),
            ),
            (
                "audio/ShortReads.class",
                include_bytes!("fixtures/compiled/ShortReads.class"),
            ),
        ],
        bytes,
    )
}

fn listener_runtime() -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        pack_suite(
            "audio.ListenerMidlet",
            &[
                (
                    "audio/ListenerMidlet.class",
                    include_bytes!("fixtures/compiled/ListenerMidlet.class"),
                ),
                (
                    "audio/RemovedListener.class",
                    include_bytes!("fixtures/compiled/RemovedListener.class"),
                ),
            ],
            &wave(),
        )
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn finish_listener_playback(vm: &mut MidletRuntime) {
    assert_eq!(vm.session().timeline().now_nanos(), 10_000_000);
    assert_eq!(field(vm, b"order"), 1);
    assert_eq!(field(vm, b"resumed"), 0);
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(15_000_000)
    );
    assert_eq!(
        vm.drive(5_000_000, 4_096).unwrap(),
        SchedulerRunStop::Quiescent
    );
    assert_eq!(field(vm, b"order"), 121);
    assert_eq!(field(vm, b"resumed"), 1);
    assert_eq!(
        vm.drive(5_000_000, 4_096).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(field(vm, b"order"), 1212);
    vm.request_pause().unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(vm, b"order"), 12121345);
    assert_eq!(field(vm, b"errors"), 0);
    assert_eq!(field(vm, b"removedCalls"), 0);
    assert_eq!(field(vm, b"closedGuard"), 1);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn player_listener_restore_worker() {
    let Some(path) = std::env::var_os(LISTENER_TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = listener_runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish_listener_playback(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("final")).unwrap()
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn reject_orphaned_listener_callback(vm: &mut MidletRuntime, image: &[u8]) {
    let mut invalid = image.to_vec();
    let session = image
        .windows(8)
        .position(|part| part == b"J2MSES\0\0")
        .unwrap();
    let core = session + 54;
    let core_len =
        u32::from_be_bytes(image[session + 42..session + 46].try_into().unwrap()) as usize;
    let width = if image[core + 8..core + 10] == 11u16.to_be_bytes() {
        8
    } else {
        2
    };
    let receiver = 1u64.to_be_bytes();
    let id = &receiver[8 - width..];
    // One registered listener. STARTED is still in flight, with END_OF_MEDIA
    // and the loop's STARTED waiting behind it.
    let mut queue = vec![0x84, 1];
    queue.extend_from_slice(id);
    queue.extend_from_slice(&3u16.to_be_bytes());
    for (kind, position) in [(0, 0u64), (2, 10_000_000), (0, 0)] {
        queue.push(kind);
        queue.extend_from_slice(&position.to_be_bytes());
        queue.extend_from_slice(id);
    }
    let offsets = image[core..core + core_len]
        .windows(queue.len())
        .enumerate()
        .filter_map(|(offset, bytes)| (bytes == queue).then_some(offset))
        .collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1);
    let active = core + offsets[0] + queue.len();
    assert_ne!(&image[active..active + 8], &[0; 8]);
    invalid[active..active + 8].fill(0);

    let crc = rawzip::crc32(
        &[
            &invalid[core..core + 16],
            &invalid[core + 20..core + core_len],
        ]
        .concat(),
    );
    invalid[core + 16..core + 20].copy_from_slice(&crc.to_be_bytes());
    let end = invalid.len() - 4;
    let crc = rawzip::crc32(&invalid[session..end - 4]);
    invalid[end - 4..end].copy_from_slice(&crc.to_be_bytes());
    let crc = rawzip::crc32(&invalid[..end]);
    invalid[end..].copy_from_slice(&crc.to_be_bytes());
    assert_eq!(
        vm.restore_checkpoint(&invalid),
        Err(MidletError::Session(SessionError::CoreCheckpoint(
            CheckpointError::InvalidObjectGraph
        )))
    );
    assert_eq!(vm.checkpoint().unwrap(), image);
}

#[test]
fn player_listener_order_and_active_callback_complete() {
    let mut vm = listener_runtime();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(10_000_000)
    );
    assert_eq!(
        vm.drive(10_000_000, 4_096).unwrap(),
        SchedulerRunStop::Quiescent
    );
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    reject_orphaned_listener_callback(&mut vm, &image);
    finish_listener_playback(&mut vm);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("kilox-listener-{}-{nonce}", std::process::id()));
        let expected = path.with_extension("final");
        fs::write(&path, image).unwrap();
        fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "player_listener_restore_worker", "--nocapture"])
            .env(LISTENER_TRANSFER, &path)
            .output();
        fs::remove_file(path).unwrap();
        fs::remove_file(expected).unwrap();
        let child = child.unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(suite(), None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

#[test]
fn player_buffers_short_reads_across_growth_without_losing_the_header() {
    let mut bytes = wave();
    bytes.extend_from_slice(b"JUNK");
    bytes.extend_from_slice(&6_000u32.to_le_bytes());
    bytes.resize(bytes.len() + 6_000, 0);
    let riff_size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
    let suite = wave_suite(&bytes);
    let mut vm =
        MidletRuntime::new_from_package(&suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(65_536).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(field(&vm, b"ready"), 1);
    assert!(field(&vm, b"reads") > 500);
    check_voice(&vm, 16, 2);
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing integer field");
    };
    value
}

fn check_voice(vm: &MidletRuntime, frame: usize, remaining: i32) {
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

fn load_and_play(vm: &mut MidletRuntime) {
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

fn finish(vm: &mut MidletRuntime) {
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

#[cfg(feature = "legacy-checkpoint")]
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
fn packaged_wave_short_reads_and_playback_complete() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let loading = vm.checkpoint().unwrap();
    load_and_play(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    let playback = vm.checkpoint().unwrap();
    finish(&mut vm);

    #[cfg(feature = "legacy-checkpoint")]
    {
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
}
