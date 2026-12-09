// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral media decoding, audio mixing, and SoundFont SF2 MIDI synthesis.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod aac_voice;
mod decode;
#[cfg(feature = "default-soundfont")]
mod default_soundfont;
mod live_midi;
mod metadata;
mod mixer;
mod mp3_voice;
mod playback_failure;
mod smf;
mod smf_sequencer;
mod soundfont;

use std::fmt;
use std::io::{self, Cursor, Read};
use std::sync::{Arc, Mutex};
#[cfg(feature = "std-fs")]
use std::{fs::File, io::BufReader, path::Path};

pub use kilox_host::LiveMidiEvent;
use rustysynth::{MidiFileError, SoundFont, SoundFontError, SynthesizerError};

/// Backwards-compatible alias for [`LiveMidiEvent`].
pub type LiveMidiMessage = LiveMidiEvent;

pub use decode::MediaDecoder;
pub use mixer::AudioRenderer;
pub use playback_failure::{PlaybackFailure, PlaybackFailureKind};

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

    /// Checks the SoundFont's declared chunk bounds before parsing a host file.
    pub fn from_seekable_reader(reader: &mut (impl Read + io::Seek)) -> Result<Self, AudioError> {
        let start = reader.stream_position().map_err(AudioError::Io)?;
        let end = reader.seek(io::SeekFrom::End(0)).map_err(AudioError::Io)?;
        reader
            .seek(io::SeekFrom::Start(start))
            .map_err(AudioError::Io)?;
        soundfont::validate(reader, end).map_err(AudioError::Io)?;
        reader
            .seek(io::SeekFrom::Start(start))
            .map_err(AudioError::Io)?;
        // The locked RustySynth parser can unwind on out-of-range SF2 table indexes.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Self::from_reader(reader)))
            .map_err(|_| {
                AudioError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "SoundFont parser rejected malformed data",
                ))
            })?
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
    /// Undelivered `MIDIControl` messages in increasing sequence order, with any stream reset first.
    pub live_events: &'a [LiveMidiEvent],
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

/// Snapshot of an active guest compressed AAC (MP4/M4A/3GPP/ADTS) voice at the current VM clock.
#[derive(Debug, Clone, Copy)]
pub struct AacVoiceInput<'a> {
    pub handle: u64,
    pub aac_bytes: &'a [u8],
    /// Precomputed FNV-64 content hash (pass `0` to compute on demand).
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_isobmff: bool,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    pub remaining_passes: i32,
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`0` or `100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Snapshot of an active real-time `MIDIControl` / `device://midi` synthesizer voice.
#[derive(Debug, Clone, Copy)]
pub struct LiveMidiVoiceInput<'a> {
    pub handle: u64,
    /// Undelivered messages in increasing sequence order, with any stream reset first.
    pub events: &'a [LiveMidiEvent],
    pub volume: i32,
    pub pitch_milli: i32,
}

/// Main-thread handle for pushing active VM audio state into a host audio sink.
pub struct AudioMixer {
    state: Arc<Mutex<mixer::MixerState>>,
    buffered: Option<Mutex<mixer::BufferedStreams>>,
    sound_bank: Option<SoundBank>,
    output_sample_rate_hz: u32,
}

impl AudioMixer {
    /// Creates a synchronous mixer for offline rendering, with compressed decode on pull.
    pub fn new(output_sample_rate_hz: u32, sound_bank: Option<SoundBank>) -> Self {
        let rate = output_sample_rate_hz.max(8_000);
        Self {
            state: Arc::new(Mutex::new(mixer::MixerState::new(rate))),
            buffered: None,
            sound_bank,
            output_sample_rate_hz: rate,
        }
    }

    /// Creates a device mixer. Host voice synchronization supplies up to 60 ms
    /// of compressed PCM per voice. The callback never invokes a decoder.
    pub fn new_buffered(output_sample_rate_hz: u32, sound_bank: Option<SoundBank>) -> Self {
        let mut mixer = Self::new(output_sample_rate_hz, sound_bank);
        mixer.buffered = Some(Mutex::new(mixer::BufferedStreams::new(
            mixer.output_sample_rate_hz,
        )));
        mixer
    }

    /// Returns a cloneable pull handle. Use `new_buffered` for a device callback.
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
        self.sync_voices_with_aac(pcm, midi, mp3, &[], live_midi);
    }

    /// Synchronizes all active voices including optional streaming AAC (`feature = "aac"`).
    /// Use [`Self::sync_voices_report_failures`] to receive decoder failures during updates.
    pub fn sync_voices_with_aac(
        &self,
        pcm: &[PcmVoiceInput<'_>],
        midi: &[MidiVoiceInput<'_>],
        mp3: &[Mp3VoiceInput<'_>],
        aac: &[AacVoiceInput<'_>],
        live_midi: &[LiveMidiVoiceInput<'_>],
    ) {
        let _ = self.sync_voices_report_failures(pcm, midi, mp3, aac, live_midi);
    }

    /// Synchronizes all voices and returns terminal compressed-audio failures.
    /// Includes failures that arrived since the last poll, even for voices removed
    /// by this update. An empty batch silences playback and retrieves outstanding failures.
    pub fn sync_voices_report_failures(
        &self,
        pcm: &[PcmVoiceInput<'_>],
        midi: &[MidiVoiceInput<'_>],
        mp3: &[Mp3VoiceInput<'_>],
        aac: &[AacVoiceInput<'_>],
        live_midi: &[LiveMidiVoiceInput<'_>],
    ) -> Vec<PlaybackFailure> {
        mixer::sync_voices(
            &self.state,
            self.output_sample_rate_hz,
            self.sound_bank.as_ref(),
            mixer::SyncBatch {
                pcm,
                midi,
                mp3,
                aac,
                live_midi,
                suspend_live_midi: false,
                buffered: self.buffered.as_ref(),
            },
        )
    }

    /// Returns the latest live MIDI sequence applied by this player's synthesizer.
    pub fn delivered_midi_sequence(&self, handle: u64) -> u64 {
        mixer::delivered_midi_sequence(&self.state, handle)
    }

    /// Discards all active, paused, and buffered voices so a restored VM state
    /// starts from a clean synth and decoder timeline without dropping the renderer.
    pub fn reset_voices(&self) {
        mixer::reset_voices(&self.state, self.buffered.as_ref());
    }

    /// Silences voices for a host pause while retaining live MIDI state for resume.
    pub fn suspend_voices(&self) -> Vec<PlaybackFailure> {
        mixer::sync_voices(
            &self.state,
            self.output_sample_rate_hz,
            self.sound_bank.as_ref(),
            mixer::SyncBatch {
                pcm: &[],
                midi: &[],
                mp3: &[],
                aac: &[],
                live_midi: &[],
                suspend_live_midi: true,
                buffered: self.buffered.as_ref(),
            },
        )
    }

    /// Retrieves pending terminal failures without changing voices.
    /// Buffered decoder failures are reported directly by host synchronization.
    /// Poll from the host thread. Each failure is returned once, either here or
    /// by [`Self::sync_voices_report_failures`].
    pub fn take_playback_failures(&self) -> Vec<PlaybackFailure> {
        mixer::take_playback_failures(&self.state)
    }

    /// Silences all active voices immediately (for example on pause or exit).
    pub fn clear(&self) {
        self.sync_voices_with_aac(&[], &[], &[], &[], &[]);
    }
}

#[cfg(test)]
mod tests {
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
        let bank =
            SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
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
}
