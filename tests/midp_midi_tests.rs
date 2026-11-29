// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end tests for SMF MIDI playback, Manager.playTone, and durable RecordSlot disk saves.

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState, RecordSlot},
    surface::Surface,
};
use std::{fs, time::SystemTime};

const MIDI_RMS_JAR: &[u8] = include_bytes!("fixtures/midi-rms-48_0.jar");

fn static_int(vm: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    let Some(Value::Int(val)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing static int field {}", String::from_utf8_lossy(name));
    };
    val
}

fn fresh_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("kilox-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn midi_playback_play_tone_and_disk_rms_persist_across_sessions() {
    let save_dir = fresh_temp_dir("midi-rms-save");

    // 1. First launch creates RMS record, starts looping MIDI, and emits playTone PCM.
    {
        let mut vm =
            MidletRuntime::new_from_package(MIDI_RMS_JAR, None, 1, Surface::new(1, 1, 0).unwrap())
                .unwrap();
        let slot = RecordSlot::open(&save_dir).unwrap();
        assert!(!vm.attach_record_slot(slot).unwrap());

        assert_eq!(vm.run(50_000).unwrap(), SchedulerRunStop::Complete);
        assert_eq!(vm.state(), Some(MidletState::Paused));
        vm.request_start().unwrap();
        assert_eq!(vm.run(50_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(vm.state(), Some(MidletState::Active));

        assert_eq!(static_int(&vm, b"midiReady"), 1);
        assert_eq!(static_int(&vm, b"toneReady"), 2);
        assert_eq!(static_int(&vm, b"badRejected"), 2);
        assert_eq!(static_int(&vm, b"recordSum"), -1);

        let midi: Vec<_> = vm.session().playing_midi().collect();
        assert_eq!(midi.len(), 1);
        assert_eq!(midi[0].duration_nanos, 1_000_000_000);
        assert_eq!(midi[0].remaining_passes, -1);
        assert_eq!(midi[0].volume, 75);
        assert!(midi[0].smf_bytes.starts_with(b"MThd"));

        let pcm: Vec<_> = vm.session().playing_audio().collect();
        assert_eq!(pcm.len(), 1);
        assert_eq!(pcm[0].volume, 90);
        assert_eq!(pcm[0].samples.len(), 4_000);

        // Pausing the MIDlet mutes both active PCM and MIDI outputs cleanly.
        vm.pause();
        assert_eq!(vm.session().playing_midi().count(), 0);
        assert_eq!(vm.session().playing_audio().count(), 0);
        vm.resume();
        assert_eq!(vm.session().playing_midi().count(), 1);

        // After advancing 300ms, the 250ms playTone completes while looping MIDI continues.
        let _ = vm.drive(300_000_000, 50_000).unwrap();
        assert_eq!(vm.session().playing_audio().count(), 0);
        let midi_after: Vec<_> = vm.session().playing_midi().collect();
        assert_eq!(midi_after.len(), 1);
        assert_eq!(midi_after[0].position_nanos, 300_000_000);
    }

    assert!(save_dir.join("records.bin").exists());

    // 2. Fresh runtime attaches the same disk directory and reads persisted RMS bytes.
    {
        let mut vm =
            MidletRuntime::new_from_package(MIDI_RMS_JAR, None, 1, Surface::new(1, 1, 0).unwrap())
                .unwrap();
        let slot = RecordSlot::open(&save_dir).unwrap();
        assert!(vm.attach_record_slot(slot).unwrap());

        assert_eq!(vm.run(50_000).unwrap(), SchedulerRunStop::Complete);
        vm.request_start().unwrap();
        assert_eq!(vm.run(50_000).unwrap(), SchedulerRunStop::Quiescent);
        assert_eq!(static_int(&vm, b"recordSum"), 66);
    }

    let _ = fs::remove_dir_all(&save_dir);
}
