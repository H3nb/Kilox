// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
//! Host-neutral software audio mixer and SoundFont SF2 MIDI synthesizer for Kilox.

mod live_midi;
mod mixer;
mod mp3_voice;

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
    /// Effective playback speed in milli-percentage (`0` or `100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Snapshot of an active guest Standard MIDI File voice at the current VM clock.
#[derive(Debug, Clone, Copy)]
pub struct MidiVoiceInput<'a> {
    pub handle: u64,
    pub smf_bytes: &'a [u8],
    /// Precomputed FNV-64 content hash (pass `0` to compute on demand).
    pub content_hash: u64,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    pub remaining_passes: i32,
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`0` or `100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Snapshot of an active guest compressed MPEG audio (MP3/MP2/MP1) voice at the current VM clock.
#[derive(Debug, Clone, Copy)]
pub struct Mp3VoiceInput<'a> {
    pub handle: u64,
    pub mp3_bytes: &'a [u8],
    /// Precomputed FNV-64 content hash (pass `0` to compute on demand).
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    pub remaining_passes: i32,
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`0` or `100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Single real-time MIDI channel message emitted by `MIDIControl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMidiMessage {
    pub seq: u64,
    pub channel: u8,
    pub command: u8,
    pub data1: u8,
    pub data2: u8,
}

/// Snapshot of an active real-time `MIDIControl` / `device://midi` synthesizer voice.
#[derive(Debug, Clone, Copy)]
pub struct LiveMidiVoiceInput<'a> {
    pub handle: u64,
    pub events: &'a [LiveMidiMessage],
    pub volume: i32,
    pub pitch_milli: i32,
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
        self.sync_voices_extended(pcm, midi, &[], &[]);
    }

    /// Synchronizes playing PCM, MIDI, and streaming MP3 voices against the current VM state.
    pub fn sync_all_voices(
        &self,
        pcm: &[PcmVoiceInput<'_>],
        midi: &[MidiVoiceInput<'_>],
        mp3: &[Mp3VoiceInput<'_>],
    ) {
        self.sync_voices_extended(pcm, midi, mp3, &[]);
    }

    /// Synchronizes playing PCM, MIDI, streaming MP3, and real-time MIDIControl voices.
    pub fn sync_voices_extended(
        &self,
        pcm: &[PcmVoiceInput<'_>],
        midi: &[MidiVoiceInput<'_>],
        mp3: &[Mp3VoiceInput<'_>],
        live_midi: &[LiveMidiVoiceInput<'_>],
    ) {
        mixer::sync_voices(
            &self.state,
            self.output_sample_rate_hz,
            self.sound_bank.as_ref(),
            pcm,
            midi,
            mp3,
            live_midi,
        );
    }

    /// Silences all active voices immediately (for example on pause or exit).
    pub fn clear(&self) {
        self.sync_voices_extended(&[], &[], &[], &[]);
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
                content_hash: 0,
                position_nanos: 0,
                duration_nanos: 1_000_000_000,
                remaining_passes: 1,
                volume: 100,
                speed_milli: 100_000,
                pitch_milli: 0,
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
        let Some(path) = std::env::var_os("KILOX_TEST_SOUNDFONT") else {
            return;
        };
        let bank = SoundBank::from_file(Path::new(&path)).expect("load configured SF2");
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0");
        let track = [
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64,
            0x8F, 0x00, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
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
        let Some(path) = std::env::var_os("KILOX_TEST_SOUNDFONT") else {
            return;
        };
        let bank = SoundBank::from_file(Path::new(&path)).expect("load configured SF2");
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
}
