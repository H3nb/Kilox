// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn optional_soundfont() -> Option<SoundBank> {
    let path = std::env::var_os("KILOX_TEST_SOUNDFONT")?;
    let bytes = std::fs::read(path).expect("read KILOX_TEST_SOUNDFONT");
    Some(SoundBank::from_bytes(&bytes).expect("load configured SF2"))
}

#[test]
fn mixes_and_resamples_pcm_voice_with_volume_and_silence_after_end() {
    let mixer = AudioMixer::new(16_000, None);
    let renderer = mixer.renderer();
    let samples = [10_000i16, 10_000, 10_000, 10_000];
    let input = PcmVoiceInput {
        handle: 1,
        sample_rate_hz: 8_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: 1,
        volume: 50,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices(&[input], &[]);

    // 4 source frames at 8kHz = 8 output frames at 16kHz -> 16 stereo samples.
    let mut out = [0.0f32; 20];
    renderer.render_interleaved_f32(&mut out, 2);

    let expected = (10_000.0f32 / 32_768.0) * 0.5;
    for sample in &out[..16] {
        assert!((*sample - expected).abs() < 0.01, "got {sample}");
    }
    // Finished voice falls silent smoothly after final frame.
    assert_eq!(out[16], 0.0);
    assert_eq!(out[19], 0.0);
}

#[test]
fn looping_pcm_voice_repeats_and_stops_when_cleared() {
    let mixer = AudioMixer::new(8_000, None);
    let renderer = mixer.renderer();
    let samples = [16_384i16, 16_384];
    let input = PcmVoiceInput {
        handle: 42,
        sample_rate_hz: 8_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: -1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices(&[input], &[]);

    let mut out = [0.0f32; 16];
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|&s| (s - 0.5).abs() < 0.01));

    mixer.clear();
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn finite_pcm_loop_does_not_replay_extra_pass_on_sync() {
    let mixer = AudioMixer::new(8_000, None);
    let renderer = mixer.renderer();
    let samples = [16_384i16, 16_384];
    let input = PcmVoiceInput {
        handle: 7,
        sample_rate_hz: 8_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: 2,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices(&[input], &[]);

    // Render 2 frames (pass 1 finishes; remaining_passes decrements to 1).
    let mut out = [0.0f32; 4];
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|&s| (s - 0.5).abs() < 0.01));

    // VM syncs before noticing the wrap (still reports remaining_passes=2, frame=1).
    let lagged_vm = PcmVoiceInput { frame: 1, ..input };
    mixer.sync_voices(&[lagged_vm], &[]);

    // Pass 2 renders 2 frames then falls silent (no spurious 3rd pass).
    let mut tail = [0.0f32; 8];
    renderer.render_interleaved_f32(&mut tail, 2);
    assert!(tail[..4].iter().all(|&s| (s - 0.5).abs() < 0.01));
    assert!(tail[4..].iter().all(|&s| s == 0.0));
}

#[test]
fn soundfont_errors_on_corrupt_bytes() {
    let err = SoundBank::from_bytes(b"NOT_SF2").unwrap_err();
    assert!(matches!(err, AudioError::SoundFont(_)));
}

#[test]
fn optional_sf2_synthesizes_midi_across_sample_rates() {
    let Some(bank) = optional_soundfont() else {
        return;
    };
    assert!(!bank.bank_name().is_empty());

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
    let track = [
        0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64, 0x87,
        0x40, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
    ];
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    for rate in [44_100u32, 8_000u32] {
        let mixer = AudioMixer::new(rate, Some(bank.clone()));
        let renderer = mixer.renderer();
        let input = MidiVoiceInput {
            handle: 1,
            smf_bytes: &smf,
            content_hash: 0,
            position_nanos: 0,
            duration_nanos: 1_000_000_000,
            remaining_passes: 1,
            volume: 100,
            speed_milli: 100_000,
            pitch_milli: 0,
            live_events: &[],
        };
        mixer.sync_voices(&[], &[input]);

        let mut out = vec![0.0f32; (rate as usize / 10) * 2];
        renderer.render_interleaved_f32(&mut out, 2);
        let peak = out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak > 0.001,
            "expected audible SF2 synthesis at {rate} Hz, got peak {peak}"
        );
    }
}

#[test]
fn audio_renderer_never_blocks_when_mixer_lock_is_contended() {
    let mixer = AudioMixer::new(16_000, None);
    let renderer = mixer.renderer();
    let _held = mixer.state.lock().unwrap();

    let mut f32_out = [1.0f32; 8];
    renderer.render_interleaved_f32(&mut f32_out, 2);
    assert_eq!(f32_out, [0.0f32; 8]);

    let mut i16_out = [1234i16; 8];
    renderer.render_interleaved_i16(&mut i16_out, 2);
    assert_eq!(i16_out, [0i16; 8]);
}

#[test]
fn soft_limiter_preserves_linear_region_and_smoothly_bounds_peaks() {
    assert_eq!(mixer::soft_clip(0.5), 0.5);
    assert_eq!(mixer::soft_clip(-0.85), -0.85);
    let hot = mixer::soft_clip(1.0);
    assert!(
        hot > 0.85 && hot < 1.0,
        "expected smooth compression, got {hot}"
    );
    let neg_hot = mixer::soft_clip(-1.0);
    assert!(
        neg_hot < -0.85 && neg_hot > -1.0,
        "expected smooth negative compression, got {neg_hot}"
    );
    assert!(mixer::soft_clip(-2.5) >= -1.0 && mixer::soft_clip(2.5) <= 1.0);
    assert_eq!(mixer::soft_clip(f32::NAN), 0.0);
}

#[test]
fn streams_mp3_voice_and_stops_when_cleared() {
    let mut mp3 = Vec::new();
    for _ in 0..4 {
        let mut frame = vec![0u8; 104];
        frame[0] = 0xFF;
        frame[1] = 0xFB;
        frame[2] = 0x10;
        frame[3] = 0xC0;
        mp3.extend_from_slice(&frame);
    }
    let mixer = AudioMixer::new(44_100, None);
    let renderer = mixer.renderer();
    let voice = Mp3VoiceInput {
        handle: 99,
        mp3_bytes: &mp3,
        content_hash: 0x1234_5678,
        sample_rate_hz: 44_100,
        channels: 1,
        position_nanos: 0,
        duration_nanos: 100_000_000,
        remaining_passes: -1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_all_voices(&[], &[], &[voice]);
    let mut out = vec![0.0f32; 512];
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|s| s.is_finite()));
    mixer.clear();
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn rate_and_pitch_scaling_advances_pcm_cursor_proportionally() {
    let mixer = AudioMixer::new(8_000, None);
    let renderer = mixer.renderer();
    let samples = [10_000i16, 10_000, 10_000, 10_000];
    let input = PcmVoiceInput {
        handle: 12,
        sample_rate_hz: 8_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 200_000, // 2.0x speed: 4 frames finish in 2 output frames!
        pitch_milli: 0,
    };
    mixer.sync_voices(&[input], &[]);
    let mut out = [0.0f32; 8]; // 4 stereo frames
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out[0].abs() > 0.2);
    assert!(out[2].abs() > 0.2);
    assert_eq!(out[4], 0.0);
    assert_eq!(out[7], 0.0);
}

#[test]
fn optional_sf2_resumes_paused_midi_from_cache_without_silence_loss() {
    let Some(bank) = optional_soundfont() else {
        return;
    };
    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
    let track = [
        0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64, 0x8F,
        0x00, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
    ];
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    let mixer = AudioMixer::new(44_100, Some(bank));
    let renderer = mixer.renderer();
    let voice = MidiVoiceInput {
        handle: 77,
        smf_bytes: &smf,
        content_hash: 0xDEAD_BEEF,
        position_nanos: 0,
        duration_nanos: 2_000_000_000,
        remaining_passes: -1,
        volume: 100,
        speed_milli: 150_000,
        pitch_milli: 0,
        live_events: &[],
    };
    mixer.sync_voices(&[], &[voice]);
    let mut buf = vec![0.0f32; 4_410 * 2];
    renderer.render_interleaved_f32(&mut buf, 2);

    // Pause via clear(): output falls silent, sequencer stays parked.
    mixer.clear();
    let mut silent = [1.0f32; 64];
    renderer.render_interleaved_f32(&mut silent, 2);
    assert!(silent.iter().all(|&s| s == 0.0));

    // Resume near paused position: audible audio resumes immediately from parked sequencer.
    let resumed = MidiVoiceInput {
        position_nanos: 100_000_000,
        ..voice
    };
    mixer.sync_voices(&[], &[resumed]);
    renderer.render_interleaved_f32(&mut buf, 2);
    let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(peak > 0.001, "expected audible resumed MIDI, got {peak}");
}

#[test]
fn optional_sf2_synthesizes_live_midi_control_messages() {
    let Some(bank) = optional_soundfont() else {
        return;
    };
    let mixer = AudioMixer::new(44_100, Some(bank));
    let renderer = mixer.renderer();
    let events = [
        LiveMidiMessage {
            seq: 1,
            channel: 0,
            command: 0xC0,
            data1: 0,
            data2: 0,
        },
        LiveMidiMessage {
            seq: 2,
            channel: 0,
            command: 0x90,
            data1: 60,
            data2: 110,
        },
    ];
    let live = LiveMidiVoiceInput {
        handle: 55,
        events: &events,
        volume: 100,
        pitch_milli: 0,
    };
    mixer.sync_voices_extended(&[], &[], &[], &[live]);
    let mut buf = vec![0.0f32; 4_410 * 2];
    renderer.render_interleaved_f32(&mut buf, 2);
    let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.001,
        "expected audible live MIDIControl synthesis, got peak {peak}"
    );
}

#[test]
fn pcm_volume_change_ramps_smoothly_without_step_click() {
    let mixer = AudioMixer::new(48_000, None);
    let renderer = mixer.renderer();
    let samples = [16_384i16; 1024];
    let voice = PcmVoiceInput {
        handle: 31,
        sample_rate_hz: 48_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: -1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices(&[voice], &[]);
    let mut warmup = [0.0f32; 8];
    renderer.render_interleaved_f32(&mut warmup, 2);
    assert!((warmup[0] - 0.5).abs() < 0.01);

    // Drop volume abruptly to 0: gain ramp (~4 ms = ~192 frames at 48 kHz) avoids a 1-sample step click.
    let muted = PcmVoiceInput { volume: 0, ..voice };
    mixer.sync_voices(&[muted], &[]);
    let mut ramp = vec![0.0f32; 300 * 2];
    renderer.render_interleaved_f32(&mut ramp, 2);

    // First frame is still near 0.5 (smooth slew start), mid-ramp is intermediate, tail settles to 0.
    assert!(ramp[0] > 0.45, "expected smooth start, got {}", ramp[0]);
    let mid = ramp[96 * 2];
    assert!(
        mid > 0.10 && mid < 0.40,
        "expected smooth mid-ramp, got {mid}"
    );
    let tail = ramp[299 * 2];
    assert_eq!(tail, 0.0, "expected settled silence after ramp");
}

#[test]
fn upsampled_low_rate_pcm_is_smoothed_by_cubic_and_lowpass() {
    let mixer = AudioMixer::new(48_000, None);
    let renderer = mixer.renderer();
    // Alternating 8 kHz Nyquist waveform (heavy ultrasonic imaging without smoothing).
    let mut samples = [0i16; 64];
    for (i, slot) in samples.iter_mut().enumerate() {
        *slot = if i % 2 == 0 { 16_000 } else { -16_000 };
    }
    let voice = PcmVoiceInput {
        handle: 32,
        sample_rate_hz: 8_000,
        channels: 1,
        samples: &samples,
        frame: 0,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices(&[voice], &[]);
    let mut out = vec![0.0f32; 256 * 2];
    renderer.render_interleaved_f32(&mut out, 2);

    let left: Vec<f32> = out.iter().step_by(2).copied().collect();
    assert!(left.iter().all(|s| s.is_finite()));
    let max_delta = left
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    // Raw step would jump by ~0.97; cubic + 1-pole LPF keeps per-sample slew smooth.
    assert!(
        max_delta < 0.35,
        "expected smooth upsampled waveform, got max_delta={max_delta}"
    );
}

fn push_vlq(out: &mut Vec<u8>, mut value: u32) {
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    buf[0] = (value & 0x7F) as u8;
    len += 1;
    value >>= 7;
    while value > 0 {
        buf[len] = ((value & 0x7F) as u8) | 0x80;
        len += 1;
        value >>= 7;
    }
    for i in (0..len).rev() {
        out.push(buf[i]);
    }
}

#[test]
fn optional_sf2_instant_deep_seek_lands_on_late_note() {
    let Some(bank) = optional_soundfont() else {
        return;
    };

    // Build a 182-second SMF where a note starts at exactly 180.0 seconds (172,800 ticks at 480 TPQN, 120 BPM).
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]); // 500,000 us/quarter
    track.extend_from_slice(&[0x00, 0xC0, 0x00]); // Program 0 on ch 0
    push_vlq(&mut track, 172_800); // 180.0 seconds
    track.extend_from_slice(&[0x90, 0x3C, 0x6E]); // NoteOn C4 vel 110
    push_vlq(&mut track, 1_920); // 2.0 seconds duration
    track.extend_from_slice(&[0x80, 0x3C, 0x00]); // NoteOff
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    let mixer = AudioMixer::new(44_100, Some(bank));
    let renderer = mixer.renderer();
    let voice = MidiVoiceInput {
        handle: 88,
        smf_bytes: &smf,
        content_hash: 0x0180_0000,
        position_nanos: 180_000_000_000, // Deep 3-minute seek!
        duration_nanos: 182_000_000_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
        live_events: &[],
    };
    mixer.sync_voices(&[], &[voice]);

    let mut buf = vec![0.0f32; 4_410 * 2];
    renderer.render_interleaved_f32(&mut buf, 2);
    let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.001,
        "expected audible synthesis right at 180s deep seek, got peak {peak}"
    );
}

#[test]
fn optional_sf2_midi_control_silences_active_smf_channel() {
    let Some(bank) = optional_soundfont() else {
        return;
    };

    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);
    track.extend_from_slice(&[0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x70]);
    push_vlq(&mut track, 4_800); // 5 seconds sustained note
    track.extend_from_slice(&[0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00]);

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    let mixer = AudioMixer::new(44_100, Some(bank.clone()));
    let renderer = mixer.renderer();
    let voice = MidiVoiceInput {
        handle: 89,
        smf_bytes: &smf,
        content_hash: 0x00CC_0007,
        position_nanos: 0,
        duration_nanos: 5_000_000_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
        live_events: &[],
    };
    mixer.sync_voices(&[], &[voice]);

    let mut loud = vec![0.0f32; 4_410 * 2];
    renderer.render_interleaved_f32(&mut loud, 2);
    let loud_peak = loud.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(loud_peak > 0.005, "expected audible SMF, got {loud_peak}");

    // Compare sustained tail at 0.6s..0.7s with and without mid-note MIDIControl CC#7 = 0.
    let mut unmuted_settle = vec![0.0f32; 22_050 * 2];
    renderer.render_interleaved_f32(&mut unmuted_settle, 2);
    let mut unmuted_tail = vec![0.0f32; 4_410 * 2];
    renderer.render_interleaved_f32(&mut unmuted_tail, 2);
    let unmuted_peak = unmuted_tail.iter().map(|s| s.abs()).fold(0.0f32, f32::max);

    // Fresh mixer: verify pre-start CC#7 = 0 silences SMF completely (no reverb tail injected).
    let mixer2 = AudioMixer::new(44_100, Some(bank.clone()));
    let renderer2 = mixer2.renderer();
    let cc_mute = [LiveMidiEvent {
        seq: 1,
        channel: 0,
        command: 0xB0,
        data1: 7,
        data2: 0,
    }];
    let pre_muted = MidiVoiceInput {
        handle: 90,
        live_events: &cc_mute,
        ..voice
    };
    mixer2.sync_voices(&[], &[pre_muted]);
    let mut pre_muted_buf = vec![0.0f32; 4_410 * 2];
    renderer2.render_interleaved_f32(&mut pre_muted_buf, 2);
    let pre_muted_peak = pre_muted_buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        pre_muted_peak < 1e-4,
        "expected pre-start MIDIControl CC#7=0 to silence SMF channel (loud={loud_peak}, muted={pre_muted_peak})"
    );

    // Mid-note CC#7 = 0 drops active voice well below the unmuted tail at the same timestamp.
    let mixer3 = AudioMixer::new(44_100, Some(bank));
    let renderer3 = mixer3.renderer();
    mixer3.sync_voices(&[], &[voice]);
    let mut warmup = vec![0.0f32; 4_410 * 2];
    renderer3.render_interleaved_f32(&mut warmup, 2);
    let mid_muted = MidiVoiceInput {
        position_nanos: 100_000_000,
        live_events: &cc_mute,
        ..voice
    };
    mixer3.sync_voices(&[], &[mid_muted]);
    let mut settle = vec![0.0f32; 22_050 * 2];
    renderer3.render_interleaved_f32(&mut settle, 2);
    let mut quiet = vec![0.0f32; 4_410 * 2];
    renderer3.render_interleaved_f32(&mut quiet, 2);
    let quiet_peak = quiet.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        quiet_peak < unmuted_peak * 0.25,
        "expected mid-note MIDIControl CC#7=0 to strongly attenuate SMF channel (unmuted={unmuted_peak}, quiet={quiet_peak})"
    );
}

#[test]
fn smf_live_midi_drains_controller_tail_after_a_delayed_pull() {
    let bank = SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
        .unwrap();
    let mixer = AudioMixer::new(44_100, Some(bank));
    let renderer = mixer.renderer();
    let smf = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0C\x00\x90\x45\x60\x60\x80\x45\x00\x00\xFF\x2F\x00";
    let mut events: Vec<_> = (1..=600)
        .map(|seq| LiveMidiEvent {
            seq,
            channel: 1,
            command: 0xB0,
            data1: 1,
            data2: (seq % 128) as u8,
        })
        .collect();
    events.push(LiveMidiEvent {
        seq: 601,
        channel: 0,
        command: 0xB0,
        data1: 120,
        data2: 0,
    });
    let voice = MidiVoiceInput {
        handle: 1,
        smf_bytes: smf,
        content_hash: 1,
        position_nanos: 0,
        duration_nanos: 500_000_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
        live_events: &events,
    };
    mixer.sync_voices(&[], &[voice]);
    mixer.sync_voices(&[], &[voice]);
    assert_eq!(mixer.delivered_midi_sequence(1), 0);
    let mut pcm = [0i16; 8192];
    renderer.render_interleaved_i16(&mut pcm, 2);
    assert!(pcm.iter().any(|sample| sample.unsigned_abs() > 100));
    assert_eq!(mixer.delivered_midi_sequence(1), 256);
    renderer.render_interleaved_i16(&mut pcm, 2);
    assert_eq!(mixer.delivered_midi_sequence(1), 512);
    renderer.render_interleaved_i16(&mut pcm, 2);
    assert_eq!(mixer.delivered_midi_sequence(1), 601);
}

#[test]
fn aac_voice_handles_invalid_bytes_safely_and_streams_optional_m4a() {
    let mixer = AudioMixer::new(44_100, None);
    let renderer = mixer.renderer();
    let bad = AacVoiceInput {
        handle: 101,
        aac_bytes: b"NOT_VALID_M4A",
        content_hash: 1,
        sample_rate_hz: 44_100,
        channels: 2,
        is_isobmff: true,
        position_nanos: 0,
        duration_nanos: 1_000_000_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    mixer.sync_voices_with_aac(&[], &[], &[], &[bad], &[]);
    let mut out = [0.0f32; 128];
    renderer.render_interleaved_f32(&mut out, 2);
    assert!(out.iter().all(|&s| s == 0.0));

    #[cfg(feature = "aac")]
    if let Some(path) = std::env::var_os("KILOX_TEST_M4A") {
        let bytes = std::fs::read(path).expect("read KILOX_TEST_M4A");
        let good = AacVoiceInput {
            handle: 102,
            aac_bytes: &bytes,
            content_hash: 0,
            sample_rate_hz: 44_100,
            channels: 2,
            is_isobmff: true,
            position_nanos: 0,
            duration_nanos: 5_000_000_000,
            remaining_passes: 1,
            volume: 100,
            speed_milli: 100_000,
            pitch_milli: 0,
        };
        mixer.sync_voices_with_aac(&[], &[], &[], &[good], &[]);
        let mut pcm = vec![0.0f32; 4_410 * 2];
        renderer.render_interleaved_f32(&mut pcm, 2);
        let peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak > 0.001,
            "expected audible AAC streaming from KILOX_TEST_M4A, got peak {peak}"
        );
    }
}

#[test]
fn pcm_unity_rate_and_interior_span_match_reference_catmull_rom() {
    fn ref_neighbor(base: isize, frames: usize, loops: bool) -> usize {
        if base < 0 {
            if loops {
                ((base % frames as isize) + frames as isize) as usize % frames
            } else {
                0
            }
        } else if (base as usize) >= frames {
            if loops {
                (base as usize) % frames
            } else {
                frames - 1
            }
        } else {
            base as usize
        }
    }

    // Stereo waveform with distinct L/R values so both channels and interior/boundary spans are verified.
    let stereo: Vec<i16> = (0..64)
        .flat_map(|i| {
            let l = ((i as f32 * 0.37).sin() * 14_000.0) as i16;
            let r = ((i as f32 * 0.61).cos() * 12_000.0) as i16;
            [l, r]
        })
        .collect();

    for (src_rate, speed_milli, pitch_milli, remaining_passes) in [
        (44_100u32, 100_000u32, 0i32, 1i32), // unity-rate non-looping
        (44_100, 100_000, 0, -1),            // unity-rate infinite loop
        (22_050, 100_000, 0, 2),             // resampled finite loop (interior + wrap)
        (22_050, 115_000, -350, -1),         // fractional step with pitch + speed
    ] {
        let out_rate = 44_100u32;
        let frames = stereo.len() / 2;
        let mixer = AudioMixer::new(out_rate, None);
        let renderer = mixer.renderer();
        let voice = PcmVoiceInput {
            handle: 1,
            sample_rate_hz: src_rate,
            channels: 2,
            samples: &stereo,
            frame: 0,
            remaining_passes,
            volume: 80,
            speed_milli,
            pitch_milli,
        };
        mixer.sync_voices(&[voice], &[]);
        let mut actual = vec![0.0f32; 200 * 2];
        renderer.render_interleaved_f32(&mut actual, 2);

        // Reference Catmull-Rom mix.
        let step = (f64::from(src_rate) / f64::from(out_rate))
            * mixer::speed_pitch_ratio(speed_milli, pitch_milli);
        let gain = 0.8f32;
        let norm = 1.0 / 32_768.0;
        let mut cursor = 0.0f64;
        let mut rem = remaining_passes;
        let mut expected = vec![0.0f32; 200 * 2];
        for frame in 0..200 {
            if (cursor.floor() as usize) >= frames {
                if rem == -1 {
                    cursor %= frames as f64;
                } else if rem > 1 {
                    rem -= 1;
                    cursor %= frames as f64;
                } else {
                    break;
                }
            }
            let loops = rem == -1 || rem > 1;
            let idx1 = (cursor.floor() as usize).min(frames - 1);
            let frac = (cursor - idx1 as f64) as f32;
            let idx0 = ref_neighbor(idx1 as isize - 1, frames, loops);
            let idx2 = ref_neighbor(idx1 as isize + 1, frames, loops);
            let idx3 = ref_neighbor(idx1 as isize + 2, frames, loops);
            let l = mixer::cubic_hermite(
                f32::from(stereo[idx0 * 2]),
                f32::from(stereo[idx1 * 2]),
                f32::from(stereo[idx2 * 2]),
                f32::from(stereo[idx3 * 2]),
                frac,
            ) * norm
                * gain;
            let r = mixer::cubic_hermite(
                f32::from(stereo[idx0 * 2 + 1]),
                f32::from(stereo[idx1 * 2 + 1]),
                f32::from(stereo[idx2 * 2 + 1]),
                f32::from(stereo[idx3 * 2 + 1]),
                frac,
            ) * norm
                * gain;
            expected[frame * 2] = mixer::soft_clip(l);
            expected[frame * 2 + 1] = mixer::soft_clip(r);
            cursor += step;
            if cursor >= frames as f64 {
                if rem == -1 {
                    cursor %= frames as f64;
                } else if rem > 1 {
                    rem -= 1;
                    cursor %= frames as f64;
                } else {
                    break;
                }
            }
        }
        assert_eq!(
            actual, expected,
            "PCM fast-path mismatch for rate={src_rate} speed={speed_milli} pitch={pitch_milli} passes={remaining_passes}"
        );
    }
}
