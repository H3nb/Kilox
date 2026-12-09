// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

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
                include_bytes!("../fixtures/compiled/WaveMidlet.class"),
            ),
            (
                "audio/ShortReads.class",
                include_bytes!("../fixtures/compiled/ShortReads.class"),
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
                    include_bytes!("../fixtures/compiled/ListenerMidlet.class"),
                ),
                (
                    "audio/RemovedListener.class",
                    include_bytes!("../fixtures/compiled/RemovedListener.class"),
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
    finish_listener_playback(&mut vm);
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
    load_and_play(&mut vm);
    finish(&mut vm);
}
