// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral media decoding and audio event contracts.

/// Maximum size of one buffered encoded audio source.
pub const MAX_ENCODED_AUDIO_BYTES: usize = 4 * 1_048_576;
/// Maximum PCM bytes allowed for one decode and for resident VM audio payloads.
pub const MAX_DECODED_AUDIO_BYTES: usize = 16 * 1_048_576;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// Format hints supplied when the guest specifies a content type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioFormat {
    Wave,
    Midi,
    Amr,
    Mp3,
    /// AAC in ADTS, or an audio track (AAC or AMR-NB) in ISO-BMFF.
    AacOrContainer,
    Imelody,
    Smaf,
    NokiaOta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioDecodeError {
    /// Malformed, unsupported, or outside the bounded format limits.
    Invalid,
    AllocationFailed,
}

/// Maximum number of metadata entries retained per MMAPI Player.
pub const MAX_METADATA_ENTRIES: usize = 16;
/// Maximum UTF-8 byte length of a single metadata key.
pub const MAX_METADATA_KEY_BYTES: usize = 64;
/// Maximum UTF-8 byte length of a single metadata value.
pub const MAX_METADATA_VALUE_BYTES: usize = 256;

/// Bounded, synchronous decode or probe on the VM owner thread.
/// `None` requests format detection. A hint constrains the container or stream
/// accepted, while the returned variant identifies its playback representation.
pub trait AudioDecoder: Send {
    fn decode(
        &self,
        bytes: &[u8],
        hint: Option<AudioFormat>,
    ) -> Result<DecodedAudio, AudioDecodeError>;

    /// Extracts bounded, deterministic `(key, value)` JSR-135 `MetaDataControl` pairs
    /// from an encoded audio payload. Hosts or custom decoders that do not parse tags
    /// inherit the default empty implementation.
    fn extract_metadata(&self, _bytes: &[u8], _hint: Option<AudioFormat>) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// Interleaved signed 16-bit samples at the source rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmClip {
    pub rate: u32,
    pub channels: u16,
    pub samples: Box<[i16]>,
}

impl PcmClip {
    pub fn frames(&self) -> usize {
        self.samples
            .len()
            .checked_div(usize::from(self.channels))
            .unwrap_or(0)
    }

    pub fn duration(&self) -> u64 {
        if self.rate == 0 {
            return 0;
        }
        (self.frames() as u64)
            .saturating_mul(NANOS_PER_SECOND)
            .div_ceil(u64::from(self.rate))
    }

    pub fn frame_at(&self, nanos: u64) -> usize {
        (nanos
            .min(self.duration())
            .saturating_mul(u64::from(self.rate))
            / NANOS_PER_SECOND) as usize
    }
}

/// Validated SMF payload for a synthesizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiClip {
    pub bytes: Box<[u8]>,
    pub fnv64: u64,
    pub duration_nanos: u64,
}

/// Validated MPEG audio payload for streaming playback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp3Clip {
    pub bytes: Box<[u8]>,
    pub fnv64: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub duration_nanos: u64,
}

/// Probed AAC payload for streaming playback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AacClip {
    pub bytes: Box<[u8]>,
    pub fnv64: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub duration_nanos: u64,
    pub is_isobmff: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodedAudio {
    Wave(PcmClip),
    Amr(PcmClip),
    ToneSequence(PcmClip),
    Midi(MidiClip),
    Mp3(Mp3Clip),
    Aac(AacClip),
}

/// Maximum number of undelivered channel messages per MIDI player.
pub const MAX_LIVE_MIDI_BACKLOG: usize = 4096;

/// Single real-time MIDI channel message or stream reset with a monotonic sequence ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMidiEvent {
    pub seq: u64,
    pub channel: u8,
    pub command: u8,
    pub data1: u8,
    pub data2: u8,
}

impl LiveMidiEvent {
    /// Internal playback boundary carried alongside channel messages in a voice snapshot.
    /// A reset cancels outstanding messages and sounding notes from before its sequence ID.
    pub const fn stream_reset(seq: u64) -> Self {
        Self {
            seq,
            channel: 0,
            command: 0,
            data1: 0,
            data2: 0,
        }
    }

    pub const fn is_stream_reset(self) -> bool {
        self.command == 0
    }
}
