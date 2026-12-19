// SPDX-License-Identifier: MPL-2.0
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
mod midi_config;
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
pub use midi_config::MidiSynthConfig;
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
    /// Reads one RIFF bank (up to 256 MiB) without consuming a following stream.
    pub fn from_reader<R: Read>(reader: &mut R) -> Result<Self, AudioError> {
        let mut header = [0; 8];
        reader.read_exact(&mut header).map_err(AudioError::Io)?;
        let size = soundfont::bank_size(&header).map_err(AudioError::Io)?;
        // Grow with actual input, never reserve the declared size on a short stream.
        let mut data = header.to_vec();
        reader
            .take((size - 8) as u64)
            .read_to_end(&mut data)
            .map_err(AudioError::Io)?;
        Self::from_bytes(&data)
    }

    /// Reads one bounded bank from the current offset. Snapshot the input once
    /// so even a changing file cannot substitute bytes after validation.
    pub fn from_seekable_reader(reader: &mut (impl Read + io::Seek)) -> Result<Self, AudioError> {
        Self::from_reader(reader)
    }

    /// Parses one RIFF bank of at most 256 MiB, ignoring any following bytes.
    /// Custom imports require unwinding because the external parser can panic.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AudioError> {
        if cfg!(panic = "abort") {
            return Err(AudioError::Io(io::Error::new(
                io::ErrorKind::Unsupported,
                "custom SoundFonts require panic unwinding",
            )));
        }
        Self::validate_and_parse(bytes)
    }

    fn validate_and_parse(bytes: &[u8]) -> Result<Self, AudioError> {
        let bank = soundfont::validate(bytes)
            .map_err(|err| AudioError::SoundFont(SoundFontError::IoError(err)))?;
        std::panic::catch_unwind(|| Self::parse_validated(bank)).map_err(|_| {
            AudioError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "SoundFont parser rejected malformed data",
            ))
        })?
    }

    fn parse_validated(bytes: &[u8]) -> Result<Self, AudioError> {
        let font = SoundFont::new(&mut Cursor::new(bytes)).map_err(AudioError::SoundFont)?;
        Ok(Self {
            font: Arc::new(font),
        })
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
        Self::new_with_midi_config(
            output_sample_rate_hz,
            sound_bank,
            MidiSynthConfig::default(),
        )
    }

    /// Creates a synchronous mixer with explicit SF2 MIDI synthesizer settings.
    pub fn new_with_midi_config(
        output_sample_rate_hz: u32,
        sound_bank: Option<SoundBank>,
        midi_config: MidiSynthConfig,
    ) -> Self {
        let rate = output_sample_rate_hz.max(8_000);
        Self {
            state: Arc::new(Mutex::new(mixer::MixerState::new(rate, midi_config))),
            buffered: None,
            sound_bank,
            output_sample_rate_hz: rate,
        }
    }

    /// Creates a device mixer. Host voice synchronization supplies up to 60 ms
    /// of compressed PCM per voice. The callback never invokes a decoder.
    pub fn new_buffered(output_sample_rate_hz: u32, sound_bank: Option<SoundBank>) -> Self {
        Self::new_buffered_with_midi_config(
            output_sample_rate_hz,
            sound_bank,
            MidiSynthConfig::default(),
        )
    }

    /// Creates a device mixer with explicit SF2 MIDI synthesizer settings.
    pub fn new_buffered_with_midi_config(
        output_sample_rate_hz: u32,
        sound_bank: Option<SoundBank>,
        midi_config: MidiSynthConfig,
    ) -> Self {
        let mut mixer = Self::new_with_midi_config(output_sample_rate_hz, sound_bank, midi_config);
        mixer.buffered = Some(Mutex::new(mixer::BufferedStreams::new(
            mixer.output_sample_rate_hz,
        )));
        mixer
    }

    /// Updates SF2 MIDI synthesizer settings for subsequently created MIDI voices.
    pub fn set_midi_config(&self, config: MidiSynthConfig) {
        mixer::set_midi_config(&self.state, config);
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
mod tests;
