// SPDX-License-Identifier: GPL-3.0-only
//! Configurable MIDI synthesizer polyphony and effects settings.

use rustysynth::SynthesizerSettings;

const MIN_POLYPHONY: usize = 8;
const MAX_POLYPHONY: usize = 256;
const DEFAULT_POLYPHONY: usize = 64;
const LOW_SPEC_POLYPHONY: usize = 24;

/// Configuration for the SF2 MIDI synthesizer voices created by [`crate::AudioMixer`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiSynthConfig {
    /// Maximum simultaneous synthesizer voices (clamped to `8..=256`).
    pub maximum_polyphony: usize,
    /// Enables SF2 reverb and chorus send effects.
    pub enable_reverb_and_chorus: bool,
}

impl Default for MidiSynthConfig {
    fn default() -> Self {
        Self {
            maximum_polyphony: DEFAULT_POLYPHONY,
            enable_reverb_and_chorus: true,
        }
    }
}

impl MidiSynthConfig {
    /// Reduced-cost preset for constrained mobile/embedded/Web hosts
    /// (`maximum_polyphony = 24`, reverb and chorus disabled).
    pub const fn low_spec() -> Self {
        Self {
            maximum_polyphony: LOW_SPEC_POLYPHONY,
            enable_reverb_and_chorus: false,
        }
    }

    pub(crate) fn to_synthesizer_settings(self, sample_rate_hz: u32) -> SynthesizerSettings {
        let mut settings = SynthesizerSettings::new(sample_rate_hz as i32);
        settings.maximum_polyphony = self.maximum_polyphony.clamp(MIN_POLYPHONY, MAX_POLYPHONY);
        settings.enable_reverb_and_chorus = self.enable_reverb_and_chorus;
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioMixer, LiveMidiEvent, LiveMidiVoiceInput, MidiVoiceInput, SoundBank};

    #[test]
    fn default_low_spec_and_extreme_polyphony_synthesize_audio() {
        let default_cfg = MidiSynthConfig::default();
        assert_eq!(default_cfg.maximum_polyphony, 64);
        assert!(default_cfg.enable_reverb_and_chorus);

        let low_spec = MidiSynthConfig::low_spec();
        assert_eq!(low_spec.maximum_polyphony, 24);
        assert!(!low_spec.enable_reverb_and_chorus);

        let mut extreme_low = default_cfg;
        extreme_low.maximum_polyphony = 0;
        let mut extreme_high = low_spec;
        extreme_high.maximum_polyphony = 10_000;

        let bank =
            SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
                .unwrap();
        let smf = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0C\x00\x90\x45\x70\x60\x80\x45\x00\x00\xFF\x2F\x00";
        let smf_voice = MidiVoiceInput {
            handle: 1,
            smf_bytes: smf,
            content_hash: 0x55a1,
            position_nanos: 0,
            duration_nanos: 500_000_000,
            remaining_passes: 1,
            volume: 100,
            speed_milli: 100_000,
            pitch_milli: 0,
            live_events: &[],
        };
        let live_events = [LiveMidiEvent {
            seq: 1,
            channel: 0,
            command: 0x90,
            data1: 60,
            data2: 110,
        }];
        let live_voice = LiveMidiVoiceInput {
            handle: 2,
            events: &live_events,
            volume: 100,
            pitch_milli: 0,
        };

        for (idx, cfg) in [default_cfg, low_spec, extreme_low, extreme_high]
            .into_iter()
            .enumerate()
        {
            let mixer = if idx % 2 == 0 {
                AudioMixer::new_with_midi_config(44_100, Some(bank.clone()), cfg)
            } else {
                let m = AudioMixer::new_buffered(44_100, Some(bank.clone()));
                m.set_midi_config(cfg);
                m
            };
            let renderer = mixer.renderer();
            mixer.sync_voices_extended(&[], &[smf_voice], &[], &[live_voice]);
            let mut out = vec![0.0f32; 2_048 * 2];
            renderer.render_interleaved_f32(&mut out, 2);
            assert!(out.iter().all(|s| s.is_finite()));
            let peak = out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
            assert!(
                peak > 0.01,
                "expected audible MIDI for config {cfg:?}, got peak {peak}"
            );
        }
    }
}
