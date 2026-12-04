// SPDX-License-Identifier: GPL-3.0-only
//! Bounded MPEG audio (MP3/MP2/MP1) validation and metadata extraction.
//! Compressed MP3 bytes stay compact in the VM heap and stream-decode in `kilox-audio`.

use nanomp3::{Channels, SliceReader};

use super::fnv64;
use super::{AudioDecodeError, Mp3Clip, MAX_ENCODED_AUDIO_BYTES};

const MIN_DURATION_NANOS: u64 = 1_000_000;

pub(super) fn decode(bytes: &[u8]) -> Result<Mp3Clip, AudioDecodeError> {
    if bytes.is_empty() || bytes.len() > MAX_ENCODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let reader = SliceReader::<f32>::new(bytes);
    let sample_rate_hz = reader.sample_rate();
    let channels = match reader.channels() {
        Some(Channels::Mono) => 1u16,
        Some(Channels::Stereo) => 2u16,
        None => return Err(AudioDecodeError::Invalid),
    };
    let total_samples = reader.total_samples().ok_or(AudioDecodeError::Invalid)?;
    if sample_rate_hz == 0 || sample_rate_hz > 192_000 || total_samples == 0 {
        return Err(AudioDecodeError::Invalid);
    }
    let duration_nanos = u64::try_from(
        (u128::from(total_samples) * 1_000_000_000u128).div_ceil(u128::from(sample_rate_hz)),
    )
    .unwrap_or(u64::MAX / 2)
    .max(MIN_DURATION_NANOS);

    let mut owned = Vec::new();
    owned
        .try_reserve_exact(bytes.len())
        .map_err(|_| AudioDecodeError::AllocationFailed)?;
    owned.extend_from_slice(bytes);
    let hash = fnv64(&owned);
    Ok(Mp3Clip {
        bytes: owned.into_boxed_slice(),
        fnv64: hash,
        sample_rate_hz,
        channels,
        duration_nanos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal valid MPEG-1 Layer III silent frame (44100 Hz, mono, 32 kbps -> 104 bytes, 1152 samples).
    fn minimal_mp3_frame() -> Vec<u8> {
        // Header: 0xFF 0xFB (MPEG1, Layer III, no CRC), 0x10 (32 kbps, 44100 Hz, no pad), 0xC0 (mono)
        let mut frame = vec![0u8; 104];
        frame[0] = 0xFF;
        frame[1] = 0xFB;
        frame[2] = 0x10;
        frame[3] = 0xC0;
        frame
    }

    #[test]
    fn validates_mp3_frames_and_rejects_invalid_bytes() {
        let mut mp3 = Vec::new();
        for _ in 0..4 {
            mp3.extend_from_slice(&minimal_mp3_frame());
        }
        assert!(nanomp3::detect(&mp3));
        let clip = decode(&mp3).expect("valid MP3 frames");
        assert_eq!((clip.sample_rate_hz, clip.channels), (44_100, 1));
        assert!(clip.duration_nanos > 50_000_000);
        assert!(
            !clip.bytes.is_empty()
                && clip.bytes.len() <= MAX_ENCODED_AUDIO_BYTES
                && (1..=2).contains(&clip.channels)
                && (1..=192_000).contains(&clip.sample_rate_hz)
                && clip.duration_nanos > 0
        );

        assert_eq!(
            decode(b"NOT_MP3_DATA_AT_ALL"),
            Err(AudioDecodeError::Invalid)
        );
    }
}
