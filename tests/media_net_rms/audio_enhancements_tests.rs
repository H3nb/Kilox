// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end integration tests for Nokia Sound (freq, WAV IMA ADPCM, OTA ringtone),
//! JSR-135 ToneControl + TimeBase, AMR-NB, streaming MP3, SMF format-0 multi-track quirk,
//! and AlertType.playSound.

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::io::Write;

const AUDIO_ENHANCE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/AudioEnhanceMidlet.class");
const MEMORY_DS_CLASS: &[u8] = include_bytes!("../fixtures/compiled/MemoryDataSource.class");
const MEMORY_SS_CLASS: &[u8] = include_bytes!("../fixtures/compiled/MemorySourceStream.class");

#[test]
fn siemens_play_tone_uses_hertz_and_milliseconds_and_ignores_nonpositive_values() {
    let jar = include_bytes!("../fixtures/siemens-tone-48_0.jar");
    let mut vm =
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    {
        let mut voices = vm.session().playing_audio();
        let tone = voices.next().expect("one positive tone request");
        assert!(voices.next().is_none());
        assert_eq!((tone.sample_rate_hz, tone.channels), (16_000, 1));
        assert_eq!(tone.samples.len(), 1_600);
        // At 16 kHz, the 500 Hz waveform crosses upward once every 32 samples.
        for ix in (160..320).step_by(32) {
            assert!(tone.samples[ix - 1] < 0);
            assert_eq!(tone.samples[ix], 0);
            assert!(tone.samples[ix + 1] > 0);
        }
    }
    vm.drive(100_000_000, 2_000).unwrap();
    assert!(vm.session().playing_audio().next().is_none());
}

fn build_ima_adpcm_wav() -> Vec<u8> {
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&0u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&20u32.to_le_bytes());
    wav.extend_from_slice(&0x0011u16.to_le_bytes()); // IMA ADPCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&8_000u32.to_le_bytes());
    wav.extend_from_slice(&4_000u32.to_le_bytes());
    wav.extend_from_slice(&256u16.to_le_bytes()); // block_align
    wav.extend_from_slice(&4u16.to_le_bytes()); // bits
    wav.extend_from_slice(&2u16.to_le_bytes()); // cbSize
    wav.extend_from_slice(&505u16.to_le_bytes()); // samples_per_block
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&1024u32.to_le_bytes()); // 4 blocks = ~252 ms
    for _ in 0..4 {
        wav.extend_from_slice(&2_000i16.to_le_bytes()); // predictor
        wav.push(25); // step index
        wav.push(0); // reserved
        for i in 0..252u8 {
            wav.push(if i % 2 == 0 { 0x37 } else { 0xB9 });
        }
    }
    let riff_size = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
    wav
}

fn build_ota_ringtone() -> Vec<u8> {
    struct BitWriter {
        bytes: Vec<u8>,
        cur: u8,
        bits: u8,
    }
    impl BitWriter {
        fn push(&mut self, value: u32, count: u8) {
            for i in (0..count).rev() {
                self.cur = (self.cur << 1) | (((value >> i) & 1) as u8);
                self.bits += 1;
                if self.bits == 8 {
                    self.bytes.push(self.cur);
                    self.cur = 0;
                    self.bits = 0;
                }
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.bytes.push(self.cur << (8 - self.bits));
            }
            self.bytes
        }
    }
    let mut w = BitWriter {
        bytes: Vec::new(),
        cur: 0,
        bits: 0,
    };
    w.push(2, 8); // 2 commands
    w.push(0x25, 7); // RingingToneProgramming
    w.push(0, 1);
    w.push(0x1D, 7); // Sound
    w.push(1, 3); // BasicSongType
    w.push(1, 4); // title len = 1
    w.push(b'K' as u32, 8);
    w.push(1, 8); // 1 pattern
    w.push(0, 3); // PatternHeaderId
    w.push(0, 2); // Pattern A
    w.push(0, 4); // loop=0 -> play once
    w.push(2, 8); // 2 instructions
    w.push(4, 3); // Tempo
    w.push(14, 5); // 125 BPM
    w.push(1, 3); // Note
    w.push(10, 4); // A
    w.push(2, 3); // quarter note
    w.push(0, 2);
    w.finish()
}

fn build_amr_nb() -> Vec<u8> {
    let mut amr = Vec::from(&b"#!AMR\n"[..]);
    // 5 frames of MR475 (header 0x04: FT=0, Q=1, followed by 12 octets) = 100 ms at 8 kHz
    for frame in 0..5u8 {
        amr.push(0x04);
        for b in 0..12u8 {
            amr.push(frame.wrapping_mul(31).wrapping_add(b.wrapping_mul(17)));
        }
    }
    amr
}

fn build_mp3() -> Vec<u8> {
    let mut mp3 = Vec::new();
    for _ in 0..4 {
        let mut frame = vec![0u8; 104];
        frame[0] = 0xFF;
        frame[1] = 0xFB;
        frame[2] = 0x10;
        frame[3] = 0xC0;
        mp3.extend_from_slice(&frame);
    }
    mp3
}

fn build_smf_format0_multitrack() -> Vec<u8> {
    let mut smf = Vec::new();
    // Header claims format=0 but 2 tracks (common real-world J2ME authoring quirk).
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes()); // format 0
    smf.extend_from_slice(&2u16.to_be_bytes()); // 2 tracks
    smf.extend_from_slice(&480u16.to_be_bytes());
    let track1 = [
        0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xFF, 0x2F, 0x00,
    ];
    let track2 = [
        0x00, 0x90, 0x3C, 0x64, 0x87, 0x40, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
    ];
    for track in [&track1[..], &track2[..]] {
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(track);
    }
    smf
}

fn build_suite() -> Vec<u8> {
    build_suite_with_nokia_wave(&build_ima_adpcm_wav())
}

fn build_suite_with_nokia_wave(nokia_wave: &[u8]) -> Vec<u8> {
    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Audio Enhance Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: AudioEnhance, , audio.AudioEnhanceMidlet\n\n";
    let ota = build_ota_ringtone();
    let amr = build_amr_nb();
    let mp3 = build_mp3();
    let midi = build_smf_format0_multitrack();

    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for (name, bytes) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        ("audio/AudioEnhanceMidlet.class", AUDIO_ENHANCE_CLASS),
        (
            "audio/NokiaToneFailure.class",
            include_bytes!("../fixtures/compiled/NokiaToneFailure.class").as_slice(),
        ),
        ("audio/MemoryDataSource.class", MEMORY_DS_CLASS),
        ("audio/MemorySourceStream.class", MEMORY_SS_CLASS),
        ("audio/adpcm.wav", nokia_wave),
        ("audio/ring.ota", ota.as_slice()),
        ("audio/voice.amr", amr.as_slice()),
        ("audio/track.mp3", mp3.as_slice()),
        ("audio/quirk.mid", midi.as_slice()),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) =
        vm.session()
            .scheduler()
            .static_field_for_class(b"audio/AudioEnhanceMidlet", name, b"I")
    else {
        panic!("missing static int field {}", String::from_utf8_lossy(name));
    };
    value
}

#[test]
fn end_to_end_nokia_sound_amr_mp3_adpcm_ota_tone_control_and_alert_sound() {
    let jar = build_suite();
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(vm.run(50_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(200_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(vm.state(), Some(MidletState::Active));

    assert_eq!(field(&vm, b"supportedTypesCount"), 9);
    assert_eq!(field(&vm, b"nokiaFreqOk"), 1);
    assert_eq!(field(&vm, b"nokiaOtaOk"), 1);
    assert_eq!(field(&vm, b"nokiaAdpcmOk"), 1);
    assert_eq!(field(&vm, b"toneControlOk"), 1);
    assert_eq!(field(&vm, b"timeBaseOk"), 1);
    assert_eq!(field(&vm, b"amrOk"), 1);
    assert_eq!(field(&vm, b"mp3Ok"), 1);
    assert_eq!(field(&vm, b"smfQuirkOk"), 1);
    assert_eq!(field(&vm, b"alertSoundOk"), 1);
    assert_eq!(field(&vm, b"tempoRatePitchOk"), 1);
    assert_eq!(field(&vm, b"midiControlOk"), 1);
    assert_eq!(field(&vm, b"dataSourceOk"), 1);

    // Active voices: 6 PCM (Nokia freq, Nokia OTA, Nokia ADPCM, ToneControl, AMR-NB, AlertType),
    // 1 streaming MP3, 1 SMF format-0-normalized MIDI, and 1 live MIDIControl synth (`device://midi`).
    let pcm: Vec<_> = vm.session().playing_audio().collect();
    assert_eq!(pcm.len(), 6, "expected 6 active PCM voices");
    assert!(
        pcm.iter()
            .any(|v| v.sample_rate_hz == 8_000 && v.channels == 1 && v.samples.len() == 800),
        "expected 8 kHz AMR-NB decoded voice"
    );

    let mp3: Vec<_> = vm.session().playing_mp3().collect();
    assert_eq!(mp3.len(), 1);
    assert_eq!((mp3[0].sample_rate_hz, mp3[0].channels), (44_100, 1));
    assert_ne!(mp3[0].content_hash, 0);

    let midi: Vec<_> = vm.session().playing_midi().collect();
    assert_eq!(midi.len(), 1);
    assert_eq!(
        midi[0].smf_bytes[9], 1,
        "format-0 multi-track header should be normalized to format 1"
    );
    assert_ne!(midi[0].content_hash, 0);
    // Tempo 180_000 (1.5x of 120_000) * Rate 150_000 (1.5x) = 225_000 (2.25x effective speed)
    assert_eq!(midi[0].speed_milli, 225_000);
    assert_eq!(midi[0].pitch_milli, 4_000);

    let live_midi: Vec<_> = vm.session().playing_live_midi().collect();
    assert_eq!(live_midi.len(), 1);
    assert_eq!(live_midi[0].events.len(), 6);
    assert_eq!(
        (
            live_midi[0].events[4].command,
            live_midi[0].events[4].data1,
            live_midi[0].events[4].data2
        ),
        (0x90, 60, 110)
    );
    assert_eq!(
        (
            live_midi[0].events[5].command,
            live_midi[0].events[5].data1,
            live_midi[0].events[5].data2
        ),
        (0x90, 64, 100)
    );

    // Advance virtual clock 250ms: 200ms Nokia freqSound completes and notifies SoundListener.
    let _ = vm.drive(250_000_000, 100_000).unwrap();
    assert_eq!(
        field(&vm, b"nokiaStopEvents"),
        1,
        "expected Nokia SoundListener SOUND_STOPPED callback after playback end"
    );
}

#[test]
fn end_to_end_nokia_sound_defers_only_invalid_ota_until_play() {
    const CLASS: &[u8] = b"audio/NokiaToneFailure";
    let mut vm = MidletRuntime::new_with_heap_profile(
        &build_suite(),
        CLASS,
        Surface::new(1, 1, 0).unwrap(),
        kilox::session::MidletHeapProfile::Large,
    )
    .unwrap();
    let read = |vm: &MidletRuntime, name: &[u8]| {
        vm.session()
            .scheduler()
            .static_field_for_class(CLASS, name, b"I")
    };
    vm.run(50_000).unwrap();
    vm.request_start().unwrap();
    for _ in 0..50_000 {
        if read(&vm, b"stage") == Some(Value::Int(1)) || vm.state() == Some(MidletState::Destroyed)
        {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(
        vm.state(),
        Some(MidletState::Active),
        "{:?}",
        vm.lifecycle_exception()
    );
    assert_eq!(read(&vm, b"immediate"), Some(Value::Int(4)));
    assert_eq!(read(&vm, b"rejected"), Some(Value::Int(4)));
    // Listener digits: release (3), valid init/play (10), stop/release/invalid init (131).
    assert_eq!(read(&vm, b"events"), Some(Value::Int(310_131)));
    assert_eq!(read(&vm, b"stage"), Some(Value::Int(1)));
    assert_eq!(vm.session().playing_audio().count(), 0);

    vm.run(50_000).unwrap();
    assert_eq!(read(&vm, b"stage"), Some(Value::Int(2)));
    assert_eq!(read(&vm, b"events"), Some(Value::Int(310_131_310)));
    let pcm: Vec<_> = vm.session().playing_audio().collect();
    assert_eq!(pcm.len(), 1);
    assert_eq!(pcm[0].samples.len(), 15_238);
    assert!(pcm[0].samples.iter().any(|&sample| sample != 0));
}

fn run_nokia_wave(bytes: &[u8]) -> MidletRuntime {
    let jar = build_suite_with_nokia_wave(bytes);
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    vm.run(50_000).unwrap();
    vm.request_start().unwrap();
    vm.run(200_000).unwrap();
    vm
}

#[test]
fn nokia_wave_with_amr_nb_signature_matches_mmapi_pcm() {
    let vm = run_nokia_wave(&build_amr_nb());
    assert_eq!(field(&vm, b"nokiaAdpcmOk"), 1);
    let voices: Vec<_> = vm
        .session()
        .playing_audio()
        .filter(|v| v.sample_rate_hz == 8000 && v.channels == 1 && v.samples.len() == 800)
        .collect();
    assert_eq!(voices.len(), 2);
    assert_eq!(voices[0].samples, voices[1].samples);
    assert!(voices[0].samples.iter().any(|&v| v != 0));

    for invalid in [b"#!AMR\n".as_slice(), b"#!AMR-WB\n", &build_ota_ringtone()] {
        assert_eq!(field(&run_nokia_wave(invalid), b"nokiaAdpcmOk"), 0);
    }
}

#[test]
fn nokia_wave_plays_available_unsigned_mono_pcm_only_with_consistent_lengths() {
    let mut wave = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x08\0\0\0\x80\x85\x7f\x80\0\0".to_vec();
    let clipped = run_nokia_wave(&wave);
    let voice = clipped
        .session()
        .playing_audio()
        .find(|v| v.samples.len() == 6)
        .unwrap();
    assert_eq!((voice.sample_rate_hz, voice.channels), (8000, 1));
    assert_eq!(voice.samples, [0, 1280, -256, 0, -32768, -32768]);

    wave.extend([128, 129]);
    let valid = run_nokia_wave(&wave);
    let voice = valid
        .session()
        .playing_audio()
        .find(|v| v.samples.len() == 8)
        .unwrap();
    assert_eq!(voice.samples, [0, 1280, -256, 0, -32768, -32768, 0, 256]);

    wave.truncate(50);
    for index in [4, 20, 22, 32, 34, 40, 49] {
        let mut invalid = wave.clone();
        invalid[index] += 1;
        assert_eq!(field(&run_nokia_wave(&invalid), b"nokiaAdpcmOk"), 0);
    }
    assert_eq!(field(&run_nokia_wave(&wave[..49]), b"nokiaAdpcmOk"), 0);
    assert_eq!(field(&run_nokia_wave(&wave[..44]), b"nokiaAdpcmOk"), 0);
}
