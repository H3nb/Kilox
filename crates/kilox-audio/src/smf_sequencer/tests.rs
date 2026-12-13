// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn fixture_bank() -> SoundBank {
    SoundBank::from_bytes(include_bytes!(
        "../../../../tests/fixtures/embedding-sine.sf2"
    ))
    .expect("load embedding-sine.sf2")
}

fn build_smf(tpqn: u16, track: &[u8]) -> Vec<u8> {
    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes());
    smf.extend_from_slice(&1u16.to_be_bytes());
    smf.extend_from_slice(&tpqn.to_be_bytes());
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(track);
    smf
}

fn push_vlq(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 4];
    let mut n = 0usize;
    buf[n] = (value & 0x7F) as u8;
    n += 1;
    value >>= 7;
    while value > 0 {
        buf[n] = ((value & 0x7F) as u8) | 0x80;
        n += 1;
        value >>= 7;
    }
    while n > 0 {
        n -= 1;
        out.push(buf[n]);
    }
}

fn render_peak(seq: &mut SmfSequencer, frames: usize) -> f32 {
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    seq.render(&mut left, &mut right);
    left.iter()
        .chain(right.iter())
        .fold(0.0f32, |acc, s| acc.max(s.abs()))
}

#[test]
fn loop_restart_resets_faded_controllers_and_master_volume() {
    // 480 TPQN, 120 BPM (500ms/beat): 480 ticks = 0.5s total duration.
    // Note plays at tick 0..240; at tick 240 CC7=0 and Master Volume SysEx=0 fade it out.
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x70]); // tick 0: Note On A4
    push_vlq(&mut track, 240);
    track.extend_from_slice(&[0xB0, 0x07, 0x00]); // tick 240: CC7 = 0
    track.extend_from_slice(&[0x00, 0xF0, 0x07, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x00, 0xF7]);
    push_vlq(&mut track, 240);
    track.extend_from_slice(&[0x80, 0x45, 0x00]); // tick 480: Note Off
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

    let parsed = Arc::new(ParsedSmf::parse(&build_smf(480, &track)).unwrap());
    let mut seq = SmfSequencer::new(
        parsed,
        &fixture_bank(),
        44_100,
        true,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();

    let pass1_peak = render_peak(&mut seq, 8_820); // 0.0s..0.2s (audible)
    assert!(pass1_peak > 0.01, "pass 1 should be audible: {pass1_peak}");

    // Advance past fade-out and across the 0.5s loop boundary into pass 2.
    let _ = render_peak(&mut seq, 13_230); // 0.2s..0.5s
    let pass2_peak = render_peak(&mut seq, 8_820); // 0.5s..0.7s (pass 2)
    assert!(
        pass2_peak > 0.01,
        "pass 2 after loop restart should restore volume, got peak {pass2_peak}"
    );
}

#[test]
fn sysex_master_volume_and_gm_reset_apply_live_and_on_seek() {
    // Tick 0: Master Volume = 0.
    // Tick 240 (0.25s): Note On (must stay silent).
    // Tick 480 (0.50s): GM System On reset (restores master volume) + Note On (must be audible).
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xF0, 0x07, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x00, 0xF7]);
    push_vlq(&mut track, 240);
    track.extend_from_slice(&[0x90, 0x45, 0x70]);
    push_vlq(&mut track, 240);
    track.extend_from_slice(&[0xF0, 0x05, 0x7E, 0x7F, 0x09, 0x01, 0xF7]); // GM System On
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x70]);
    push_vlq(&mut track, 480);
    track.extend_from_slice(&[0x80, 0x45, 0x00, 0x00, 0xFF, 0x2F, 0x00]);

    let parsed = Arc::new(ParsedSmf::parse(&build_smf(480, &track)).unwrap());
    let bank = fixture_bank();

    // Live playback check
    let mut seq = SmfSequencer::new(
        Arc::clone(&parsed),
        &bank,
        44_100,
        false,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();
    let muted_peak = render_peak(&mut seq, 20_000); // 0.0s..0.45s
    assert!(
        muted_peak < 1e-5,
        "Master Volume SysEx=0 must mute live playback, got {muted_peak}"
    );
    let restored_peak = render_peak(&mut seq, 10_000); // crosses 0.50s GM Reset + Note On
    assert!(
        restored_peak > 0.01,
        "GM System On must restore audible master volume, got {restored_peak}"
    );

    // Seek check: seeking to 0.25s replays MasterVolume(0) so note at 0.25s stays silent.
    let mut seq_seek = SmfSequencer::new(
        parsed,
        &bank,
        44_100,
        false,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();
    seq_seek.seek_nanos(250_000_000);
    let seek_muted = render_peak(&mut seq_seek, 4_410);
    assert!(
        seek_muted < 1e-5,
        "seek must replay MasterVolume(0) SysEx, got {seek_muted}"
    );
}

#[test]
fn shared_parser_handles_truncated_mthd_prefix_and_missing_eot() {
    // Track without trailing FF 2F 00 meta event.
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x70]);
    push_vlq(&mut track, 480);
    track.extend_from_slice(&[0x80, 0x45, 0x00]);

    let mut raw = b"MThd\x00\x00\x00\x06\x00\x01".to_vec();
    raw.extend_from_slice(&build_smf(480, &track));

    let summary = smf::validate_and_summarize(&raw).expect("summary accepts prefixed SMF");
    let parsed = Arc::new(ParsedSmf::parse(&raw).expect("sequencer accepts prefixed SMF"));
    assert_eq!(summary.duration_nanos, 500_000_000);
    assert_eq!(parsed.duration_nanos, summary.duration_nanos);

    let mut seq = SmfSequencer::new(
        parsed,
        &fixture_bank(),
        44_100,
        false,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();
    assert!(render_peak(&mut seq, 4_410) > 0.01);
}

#[test]
fn non_looping_end_releases_held_notes_and_finishes_tail() {
    // Note starts at tick 0 and is NEVER turned off before End of Track at 100ms (96 ticks @ 480 TPQN).
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x70]);
    push_vlq(&mut track, 96);
    track.extend_from_slice(&[0xFF, 0x2F, 0x00]);

    let parsed = Arc::new(ParsedSmf::parse(&build_smf(480, &track)).unwrap());
    let mut seq = SmfSequencer::new(
        parsed,
        &fixture_bank(),
        44_100,
        false,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();

    let body_peak = render_peak(&mut seq, 4_500);
    assert!(body_peak > 0.01);
    assert!(seq.end_of_sequence());
    assert!(!seq.tail_finished());

    seq.begin_tail();
    // Render up to 600ms of tail; sequencer must finish within MAX_TAIL_NANOS (500ms).
    for _ in 0..30 {
        if seq.tail_finished() {
            break;
        }
        let _ = render_peak(&mut seq, 1_024);
    }
    assert!(
        seq.tail_finished(),
        "tail must terminate cleanly after release"
    );
}

#[test]
fn sub_block_loop_preserves_phase_across_repeated_cycles() {
    // 100ms exact duration (96 ticks @ 480 TPQN, 120 BPM).
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x60]);
    push_vlq(&mut track, 48);
    track.extend_from_slice(&[0x80, 0x45, 0x00]);
    push_vlq(&mut track, 48);
    track.extend_from_slice(&[0xFF, 0x2F, 0x00]);

    let parsed = Arc::new(ParsedSmf::parse(&build_smf(480, &track)).unwrap());
    assert_eq!(parsed.duration_nanos, 100_000_000);
    let mut seq = SmfSequencer::new(
        parsed,
        &fixture_bank(),
        44_100,
        true,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();

    // Render exactly 10.5 cycles (44,100 * 1.05 = 46,305 frames) in non-aligned chunks (97 frames).
    let total_frames = 46_305usize;
    let mut rendered = 0usize;
    while rendered < total_frames {
        let chunk = (total_frames - rendered).min(97);
        let _ = render_peak(&mut seq, chunk);
        rendered += chunk;
    }
    // Expected phase: 0.5 of 100ms = 50_000_000 ns (within 1 frame = ~23 us).
    let error_ns = (seq.current_nanos - 50_000_000.0).abs();
    assert!(
        error_ns < 50_000.0,
        "loop phase drifted by {error_ns} ns after 10.5 cycles"
    );
}

#[test]
fn gm2_bank_select_normalizes_melody_and_rhythm_msb() {
    // Melody ch 0 sends GM2 Bank MSB 0x79 + Program 0 + Note On;
    // Drum ch 9 sends GM2 Rhythm Bank MSB 0x78 + Program 0.
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xB0, 0x00, 0x79, 0x00, 0xC0, 0x00]);
    track.extend_from_slice(&[0x00, 0xB9, 0x00, 0x78, 0x00, 0xC9, 0x00]);
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x70]);
    push_vlq(&mut track, 240);
    track.extend_from_slice(&[0x80, 0x45, 0x00, 0x00, 0xFF, 0x2F, 0x00]);

    let parsed = Arc::new(ParsedSmf::parse(&build_smf(480, &track)).unwrap());
    let mut seq = SmfSequencer::new(
        parsed,
        &fixture_bank(),
        44_100,
        false,
        1.0,
        MidiSynthConfig::default(),
    )
    .unwrap();
    assert!(render_peak(&mut seq, 4_410) > 0.01);
}
