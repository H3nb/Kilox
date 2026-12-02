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
