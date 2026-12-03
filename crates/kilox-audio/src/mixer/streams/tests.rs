// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::AudioMixer;

const MPEG: &[u8] = include_bytes!("../../../tests/fixtures/sine-440.mp3");
const AAC: &[u8] = include_bytes!("../../../tests/fixtures/sine-440.m4a");

fn mp3_input(bytes: &[u8]) -> Mp3VoiceInput<'_> {
    Mp3VoiceInput {
        handle: 1,
        mp3_bytes: bytes,
        content_hash: 0,
        sample_rate_hz: 44_100,
        channels: 1,
        position_nanos: 0,
        duration_nanos: 130_500_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    }
}

#[test]
fn rejected_stream_is_reported_once_per_source_until_removed_or_replaced() {
    let mixer = AudioMixer::new(44_100, None);
    let bad = [mp3_input(b"not an MPEG stream")];
    let good = [mp3_input(MPEG)];
    let invalid = PlaybackFailure {
        handle: bad[0].handle,
        kind: PlaybackFailureKind::InvalidStream,
    };
    let sync = |voices: &[Mp3VoiceInput<'_>]| {
        mixer.sync_voices_report_failures(&[], &[], voices, &[], &[])
    };
    assert_eq!(sync(&bad), [invalid]);
    assert!(sync(&bad).is_empty());
    assert!(mixer.take_playback_failures().is_empty());
    assert!(sync(&good).is_empty());
    let mut output = [0.0f32; 4096];
    mixer.renderer().render_interleaved_f32(&mut output, 1);
    assert!(output.iter().any(|sample| sample.abs() > 0.05));
    assert_eq!(sync(&bad), [invalid]);
    assert!(sync(&[]).is_empty());
    assert_eq!(sync(&bad), [invalid]);
}

#[test]
fn aac_decoder_unavailability_is_distinct_from_invalid_media() {
    let mixer = AudioMixer::new(44_100, None);
    let voices = [AacVoiceInput {
        handle: 2,
        aac_bytes: AAC,
        content_hash: 0,
        sample_rate_hz: 44_100,
        channels: 1,
        is_isobmff: true,
        position_nanos: 0,
        duration_nanos: 80_000_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    }];
    let failures = mixer.sync_voices_report_failures(&[], &[], &[], &voices, &[]);
    if cfg!(feature = "aac") {
        assert!(failures.is_empty());
        let mut output = [0.0f32; 4096];
        mixer.renderer().render_interleaved_f32(&mut output, 1);
        assert!(output.iter().any(|sample| sample.abs() > 0.05));
    } else {
        assert_eq!(
            failures,
            [PlaybackFailure {
                handle: 2,
                kind: PlaybackFailureKind::DecoderUnavailable
            }]
        );
    }
    assert!(mixer
        .sync_voices_report_failures(&[], &[], &[], &voices, &[])
        .is_empty());
}

#[cfg(feature = "aac")]
#[test]
fn callback_failure_survives_voice_retirement_and_can_be_polled_only_once() {
    let failure = PlaybackFailure {
        handle: 1,
        kind: PlaybackFailureKind::ReadFailed,
    };
    let expected = [failure];
    for poll_first in [false, true] {
        let mixer = AudioMixer::new(44_100, None);
        mixer
            .state
            .lock()
            .unwrap()
            .streams
            .aac
            .push(crate::aac_voice::failing_aac_voice());
        let mut output = [1.0f32; 4];
        mixer.renderer().render_interleaved_f32(&mut output, 1);
        assert_eq!(output, [0.0; 4]);
        if poll_first {
            assert_eq!(mixer.take_playback_failures(), [failure]);
            assert!(mixer.take_playback_failures().is_empty());
        }
        let remaining = mixer.sync_voices_report_failures(&[], &[], &[mp3_input(MPEG)], &[], &[]);
        assert_eq!(remaining, if poll_first { &[][..] } else { &expected });
        assert!(mixer.take_playback_failures().is_empty());
    }
}
// Verifies continuity in the prepared path through the same public host handoff.
#[test]
fn buffered_compressed_mix_matches_direct_pulls_and_silences_on_pause() {
    let direct = AudioMixer::new(44_100, None);
    let buffered = AudioMixer::new_buffered(44_100, None);
    let mut mp3 = [mp3_input(MPEG)];
    mp3[0].remaining_passes = -1;
    let aac_clip = [AacVoiceInput {
        handle: 2,
        aac_bytes: AAC,
        content_hash: 0,
        sample_rate_hz: 44_100,
        channels: 1,
        is_isobmff: true,
        position_nanos: 0,
        duration_nanos: 80_000_000,
        remaining_passes: -1,
        volume: 50,
        speed_milli: 100_000,
        pitch_milli: 0,
    }];
    let aac = if cfg!(feature = "aac") {
        &aac_clip[..]
    } else {
        &[]
    };
    let render_direct = direct.renderer();
    let render_buffered = buffered.renderer();
    for step in 0..24 {
        if step == 12 {
            assert!(direct.suspend_voices().is_empty());
            assert!(buffered.suspend_voices().is_empty());
            let mut silence = [u16::MAX; 131];
            render_buffered.render_interleaved_u16(&mut silence, 2);
            assert_eq!(silence, [32768; 131]);
        }
        for mixer in [&direct, &buffered] {
            assert!(mixer
                .sync_voices_report_failures(&[], &[], &mp3, aac, &[])
                .is_empty());
        }
        let frames = [17, 257, 63, 900, 121][step % 5];
        let mut expected = vec![1.0; frames * 2 + 1];
        let mut actual = expected.clone();
        render_direct.render_interleaved_f32(&mut expected, 2);
        render_buffered.render_interleaved_f32(&mut actual, 2);
        assert_eq!(actual, expected, "step {step}");
        assert_eq!(actual[frames * 2], 0.0);
    }
}

#[test]
fn buffered_audio_discards_old_pcm_after_source_replacement() {
    let buffered = AudioMixer::new_buffered(44_100, None);
    let direct = AudioMixer::new(44_100, None);
    let mp3 = [mp3_input(MPEG)];
    for mixer in [&direct, &buffered] {
        assert!(mixer
            .sync_voices_report_failures(&[], &[], &mp3, &[], &[])
            .is_empty());
    }
    let renderer = buffered.renderer();
    renderer.render_interleaved_f32(&mut [0.0; 103], 1);

    // A new content identity for the same logical handle restarts the
    // decoder, including any PCM that was already buffered.
    let replacement = [Mp3VoiceInput {
        content_hash: 1,
        ..mp3[0]
    }];
    for mixer in [&direct, &buffered] {
        assert!(mixer
            .sync_voices_report_failures(&[], &[], &replacement, &[], &[])
            .is_empty());
    }
    let (mut expected, mut actual) = ([0.0; 512], [0.0; 512]);
    direct.renderer().render_interleaved_f32(&mut expected, 1);
    renderer.render_interleaved_f32(&mut actual, 1);
    assert_eq!(actual, expected);
}

#[test]
fn buffered_seek_replaces_prefetched_frames_and_oversized_pulls_underrun() {
    let buffered = AudioMixer::new_buffered(44_100, None);
    let fresh = AudioMixer::new(44_100, None);
    let initial = mp3_input(MPEG);
    assert!(buffered
        .sync_voices_report_failures(&[], &[], &[initial], &[], &[])
        .is_empty());
    let renderer = buffered.renderer();
    renderer.render_interleaved_i16(&mut [0; 1700], 1);
    let later = Mp3VoiceInput {
        position_nanos: 65_000_000,
        ..initial
    };
    assert!(buffered
        .sync_voices_report_failures(&[], &[], &[later], &[], &[])
        .is_empty());
    assert!(buffered
        .sync_voices_report_failures(&[], &[], &[initial], &[], &[])
        .is_empty());
    assert!(fresh
        .sync_voices_report_failures(&[], &[], &[initial], &[], &[])
        .is_empty());
    let mut before = [0.0; 2646];
    let mut actual = [1.0; 4096];
    fresh.renderer().render_interleaved_f32(&mut before, 1);
    renderer.render_interleaved_f32(&mut actual, 1);
    assert!(before.iter().any(|&sample| sample.abs() > 0.05));
    assert_eq!(&actual[..2646], &before);
    assert!(actual[2646..].iter().all(|&sample| sample == 0.0));
    assert!(buffered
        .sync_voices_report_failures(&[], &[], &[initial], &[], &[])
        .is_empty());
    let mut continued = [0.0; 321];
    renderer.render_interleaved_f32(&mut continued, 1);
    let mut expected = [0.0; 321];
    fresh.renderer().render_interleaved_f32(&mut expected, 1);
    assert_eq!(continued, expected);
}
