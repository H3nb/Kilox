// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
//! Host-neutral software audio mixer and SoundFont SF2 MIDI synthesizer for Kilox.

mod mixer;

use std::fmt;
#[cfg(feature = "std-fs")]
use std::fs::File;
#[cfg(feature = "std-fs")]
use std::io::BufReader;
use std::io::{self, Cursor, Read};
#[cfg(feature = "std-fs")]
use std::path::Path;
use std::sync::{Arc, Mutex};

use rustysynth::{MidiFileError, SoundFont, SoundFontError, SynthesizerError};

pub use mixer::AudioRenderer;

/// Loaded SoundFont SF2 bank shared safely across synthesizer voices.
#[derive(Clone)]
pub struct SoundBank {
    pub(crate) font: Arc<SoundFont>,
}

impl fmt::Debug for SoundBank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundBank")
            .field("bank_name", &self.bank_name())
            .finish()
    }
}

impl SoundBank {
    /// Parses a SoundFont SF2 asset from any reader.
    pub fn from_reader<R: Read>(reader: &mut R) -> Result<Self, AudioError> {
        let font = SoundFont::new(reader).map_err(AudioError::SoundFont)?;
        Ok(Self {
            font: Arc::new(font),
        })
    }

    /// Parses a SoundFont SF2 asset from memory.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AudioError> {
        let mut cursor = Cursor::new(bytes);
        Self::from_reader(&mut cursor)
    }

    /// Opens and parses a `.sf2` SoundFont file from disk.
    #[cfg(feature = "std-fs")]
    pub fn from_file(path: &Path) -> Result<Self, AudioError> {
        let file = File::open(path).map_err(AudioError::Io)?;
        let mut reader = BufReader::new(file);
        Self::from_reader(&mut reader)
    }

    /// Returns the human-readable bank name from SoundFont metadata.
    pub fn bank_name(&self) -> &str {
        self.font.get_info().get_bank_name()
    }
}

/// Errors returned while loading SoundFont banks or preparing audio playback.
#[derive(Debug)]
pub enum AudioError {
    Io(io::Error),
    SoundFont(SoundFontError),
    Midi(MidiFileError),
    Synthesizer(SynthesizerError),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "audio I/O error: {err}"),
            Self::SoundFont(err) => write!(f, "invalid SoundFont SF2: {err}"),
            Self::Midi(err) => write!(f, "invalid MIDI asset: {err}"),
            Self::Synthesizer(err) => write!(f, "synthesizer error: {err}"),
        }
    }
}

impl std::error::Error for AudioError {}

/// Snapshot of an active guest PCM/WAVE playback voice at the current VM clock.
#[derive(Debug, Clone, Copy)]
pub struct PcmVoiceInput<'a> {
    pub handle: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub samples: &'a [i16],
    pub frame: usize,
    pub remaining_passes: i32,
    pub volume: i32,
}

/// Snapshot of an active guest Standard MIDI File voice at the current VM clock.
#[derive(Debug, Clone, Copy)]
pub struct MidiVoiceInput<'a> {
    pub handle: u64,
    pub smf_bytes: &'a [u8],
    pub position_nanos: u64,
    pub duration_nanos: u64,
    pub remaining_passes: i32,
    pub volume: i32,
}

/// Main-thread handle for pushing active VM audio state into a host audio sink.
pub struct AudioMixer {
    state: Arc<Mutex<mixer::MixerState>>,
    sound_bank: Option<SoundBank>,
    output_sample_rate_hz: u32,
}

impl AudioMixer {
    /// Creates a new software audio mixer targeting `output_sample_rate_hz`.
    pub fn new(output_sample_rate_hz: u32, sound_bank: Option<SoundBank>) -> Self {
        let rate = output_sample_rate_hz.max(8_000);
        Self {
            state: Arc::new(Mutex::new(mixer::MixerState::new(rate))),
            sound_bank,
            output_sample_rate_hz: rate,
        }
    }

    /// Returns a cloneable renderer handle suitable for sending to an OS audio callback thread.
    pub fn renderer(&self) -> AudioRenderer {
        AudioRenderer::new(Arc::clone(&self.state))
    }

    /// Returns whether an SF2 SoundFont is currently configured for MIDI synthesis.
    pub fn has_sound_bank(&self) -> bool {
        self.sound_bank.is_some()
    }

    /// Synchronizes playing PCM and MIDI voices against the current VM state.
    pub fn sync_voices(&self, pcm: &[PcmVoiceInput<'_>], midi: &[MidiVoiceInput<'_>]) {
        mixer::sync_voices(
            &self.state,
            self.output_sample_rate_hz,
            self.sound_bank.as_ref(),
            pcm,
            midi,
        );
    }

    /// Silences all active voices immediately (for example on pause or exit).
    pub fn clear(&self) {
        self.sync_voices(&[], &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let Some(path) = std::env::var_os("KILOX_TEST_SOUNDFONT") else {
            return;
        };
        let bank = SoundBank::from_file(Path::new(&path)).expect("load configured SF2");
        assert!(!bank.bank_name().is_empty());

        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
        let track = [
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64,
            0x87, 0x40, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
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
                position_nanos: 0,
                duration_nanos: 1_000_000_000,
                remaining_passes: 1,
                volume: 100,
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
}
