// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end clean-room regression tests for P4.2a:
//! - Honest JSR-135 MMAPI system properties
//! - MetaDataControl (WAV LIST/INFO, SMF MIDI, MP3 ID3v2, null/unknown key IAE, closed ISE)
//! - StopTimeControl (RESET, timed stop + STOPPED_AT_TIME boxed Long, immediate stop, double-set ISE, closed ISE)
//! - Clean MediaException rejection of capture/RTSP/video MIME and video-only 3GPP
//! - Snapshot save/restore preserving active stop_time and metadata

use kilox::{
    execution::{SchedulerRunStop, Value, MAX_RUN_STEPS},
    session::MidletRuntime,
    snapshot::crc32_ieee,
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/MmapiControlsProbe.class");
const CLASS: &[u8] = b"audio/MmapiControlsProbe";

fn build_pcm_wav(with_metadata: bool) -> Vec<u8> {
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&0u32.to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    // fmt chunk: PCM, mono, 8_000 Hz, 16-bit
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8_000u32.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());

    // data chunk: 8_000 mono 16-bit samples = exactly 1.0 second (1_000_000 us)
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.resize(wav.len() + 16_000, 0);

    if with_metadata {
        let mut info = Vec::new();
        info.extend_from_slice(b"INFO");
        for (tag, text) in [
            (b"INAM", b"Wave Track\0".as_slice()),
            (b"IART", b"Kilox Synth\0".as_slice()),
            (b"ICOP", b"(c) 2026\0".as_slice()),
            (b"ICRD", b"2026\0".as_slice()),
        ] {
            info.extend_from_slice(tag);
            info.extend_from_slice(&(text.len() as u32).to_le_bytes());
            info.extend_from_slice(text);
            if text.len() % 2 == 1 {
                info.push(0);
            }
        }
        wav.extend_from_slice(b"LIST");
        wav.extend_from_slice(&(info.len() as u32).to_le_bytes());
        wav.extend_from_slice(&info);
    }

    let riff_size = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
    wav
}

fn build_tagged_midi() -> Vec<u8> {
    let mut track = Vec::new();
    // Sequence/Track Name: "Midi Song"
    track.extend_from_slice(&[0x00, 0xFF, 0x03, 9]);
    track.extend_from_slice(b"Midi Song");
    // Copyright Notice: "Midi Corp"
    track.extend_from_slice(&[0x00, 0xFF, 0x02, 9]);
    track.extend_from_slice(b"Midi Corp");
    // Tempo 120 BPM + C4 note + End of Track
    track.extend_from_slice(&[
        0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80, 0x3C,
        0x00, 0x00, 0xFF, 0x2F, 0x00,
    ]);

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xE0");
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);
    smf
}

fn build_tagged_mp3() -> Vec<u8> {
    let mut frames = Vec::new();
    for (id, value) in [
        (b"TIT2", b"Mp3 Song".as_slice()),
        (b"TPE1", b"Mp3 Artist".as_slice()),
        (b"TYER", b"2025".as_slice()),
    ] {
        frames.extend_from_slice(id);
        frames.extend_from_slice(&((1 + value.len()) as u32).to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.push(0x00); // ISO-8859-1
        frames.extend_from_slice(value);
    }
    let tag_len = frames.len() as u32;
    let synchsafe = [
        ((tag_len >> 21) & 0x7F) as u8,
        ((tag_len >> 14) & 0x7F) as u8,
        ((tag_len >> 7) & 0x7F) as u8,
        (tag_len & 0x7F) as u8,
    ];
    let mut mp3 = Vec::new();
    mp3.extend_from_slice(b"ID3\x03\x00\x00");
    mp3.extend_from_slice(&synchsafe);
    mp3.extend_from_slice(&frames);
    // Append 4 valid MPEG-1 Layer III 32 kbps 44.1 kHz mono frames (104 bytes each).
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

fn build_video_only_3gp() -> Vec<u8> {
    let mut ftyp = Vec::new();
    ftyp.extend_from_slice(&20u32.to_be_bytes());
    ftyp.extend_from_slice(b"ftyp3gp4\x00\x00\x02\x003gp4");

    // Minimal moov with a single video-only trak (no audio sample entry).
    let mut hdlr = Vec::new();
    hdlr.extend_from_slice(&32u32.to_be_bytes());
    hdlr.extend_from_slice(b"hdlr\x00\x00\x00\x00\x00\x00\x00\x00vide");
    hdlr.extend_from_slice(&[0u8; 12]);

    let mut mdia = Vec::new();
    mdia.extend_from_slice(&((8 + hdlr.len()) as u32).to_be_bytes());
    mdia.extend_from_slice(b"mdia");
    mdia.extend_from_slice(&hdlr);

    let mut trak = Vec::new();
    trak.extend_from_slice(&((8 + mdia.len()) as u32).to_be_bytes());
    trak.extend_from_slice(b"trak");
    trak.extend_from_slice(&mdia);

    let mut moov = Vec::new();
    moov.extend_from_slice(&((8 + trak.len()) as u32).to_be_bytes());
    moov.extend_from_slice(b"moov");
    moov.extend_from_slice(&trak);

    let mut out = ftyp;
    out.extend_from_slice(&moov);
    out
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_probe_jar() -> Vec<u8> {
    let tagged_wav = build_pcm_wav(true);
    let plain_wav = build_pcm_wav(false);
    let tagged_mid = build_tagged_midi();
    let tagged_mp3 = build_tagged_mp3();
    let video_only = build_video_only_3gp();
    build_stored_zip(&[
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\r\nMIDlet-1: Probe, , audio.MmapiControlsProbe\r\n\r\n",
        ),
        ("audio/MmapiControlsProbe.class", PROBE_CLASS),
        ("audio/tagged.wav", &tagged_wav),
        ("audio/plain.wav", &plain_wav),
        ("audio/tagged.mid", &tagged_mid),
        ("audio/tagged.mp3", &tagged_mp3),
        ("audio/video_only.3gp", &video_only),
    ])
}

fn int_field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn long_field(runtime: &MidletRuntime, name: &[u8]) -> i64 {
    match runtime
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"J")
    {
        Some(Value::Long(v)) => v,
        other => panic!("missing long field {name:?}: {other:?}"),
    }
}

fn boot_probe(jar: &[u8]) -> MidletRuntime {
    let mut runtime =
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(runtime.run(8_192).unwrap(), SchedulerRunStop::Complete);
    runtime.request_start().unwrap();
    assert_eq!(
        runtime.run(MAX_RUN_STEPS).unwrap(),
        SchedulerRunStop::Quiescent
    );
    assert_eq!(int_field(&runtime, b"failures"), 0);
    assert_eq!(int_field(&runtime, b"propsOk"), 1);
    assert_eq!(int_field(&runtime, b"wavMetaOk"), 1);
    assert_eq!(int_field(&runtime, b"midiMetaAndClosedOk"), 1);
    assert_eq!(int_field(&runtime, b"mp3MetaOk"), 1);
    assert_eq!(int_field(&runtime, b"plainAndNullControlsOk"), 1);
    assert_eq!(int_field(&runtime, b"rejectionsOk"), 1);
    assert_eq!(int_field(&runtime, b"stopSetupOk"), 1);
    assert_eq!(runtime.session().playing_audio().count(), 1);
    runtime
}

#[test]
fn mmapi_properties_metadata_stop_time_and_clean_rejections() {
    let jar = build_probe_jar();
    let mut runtime = boot_probe(&jar);

    // Advance 100ms: stopPlayer must still be playing (stop_time is at 300ms).
    runtime.drive(100_000_000, MAX_RUN_STEPS).unwrap();
    assert_eq!(int_field(&runtime, b"stopEvents"), 0);
    assert_eq!(runtime.session().playing_audio().count(), 1);

    // Advance another 250ms (total 350ms >= 300ms): triggers STOPPED_AT_TIME,
    // which restarts and triggers immediate past stop-time, then closes the player.
    runtime.drive(250_000_000, MAX_RUN_STEPS).unwrap();
    // Drive a tiny tick to flush any queued callback from the immediate stop.
    runtime.drive(1_000_000, MAX_RUN_STEPS).unwrap();

    assert_eq!(int_field(&runtime, b"failures"), 0);
    assert_eq!(int_field(&runtime, b"stopEvents"), 2);
    assert_eq!(long_field(&runtime, b"firstStopTime"), 300_000);
    assert_eq!(long_field(&runtime, b"secondStopTime"), 300_000);
    assert_eq!(int_field(&runtime, b"postStopMetaOk"), 1);
    assert_eq!(int_field(&runtime, b"immediateStopOk"), 1);
    assert_eq!(int_field(&runtime, b"closedStopOk"), 1);
    assert_eq!(runtime.session().playing_audio().count(), 0);
}

#[test]
fn snapshot_preserves_active_stop_time_and_metadata_across_restore() {
    let jar = build_probe_jar();
    let mut runtime = boot_probe(&jar);

    // Advance 100ms so stopPlayer is mid-playback with an active stop_time (300ms) and metadata.
    runtime.drive(100_000_000, MAX_RUN_STEPS).unwrap();
    assert_eq!(int_field(&runtime, b"stopEvents"), 0);
    assert_eq!(runtime.session().playing_audio().count(), 1);

    let saved = runtime.save_snapshot().expect("save snapshot");
    let mut restored =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    restored.restore_snapshot(&saved).expect("restore snapshot");

    assert_eq!(restored.session().playing_audio().count(), 1);
    assert_eq!(int_field(&restored, b"stopEvents"), 0);

    // Advance 250ms on the restored VM: stop_time must fire at 300_000 us and metadata stay intact.
    restored.drive(250_000_000, MAX_RUN_STEPS).unwrap();
    restored.drive(1_000_000, MAX_RUN_STEPS).unwrap();

    assert_eq!(int_field(&restored, b"failures"), 0);
    assert_eq!(int_field(&restored, b"stopEvents"), 2);
    assert_eq!(long_field(&restored, b"firstStopTime"), 300_000);
    assert_eq!(long_field(&restored, b"secondStopTime"), 300_000);
    assert_eq!(int_field(&restored, b"postStopMetaOk"), 1);
    assert_eq!(int_field(&restored, b"immediateStopOk"), 1);
    assert_eq!(int_field(&restored, b"closedStopOk"), 1);
    assert_eq!(restored.session().playing_audio().count(), 0);
}
