// SPDX-License-Identifier: GPL-3.0-only
//! Bounded Standard MIDI File (SMF) validation and tempo-exact duration calculation.

use crate::smf;

use super::{fnv64, AudioDecodeError, MidiClip, MAX_ENCODED_AUDIO_BYTES};

pub(super) fn decode(bytes: &[u8]) -> Result<MidiClip, AudioDecodeError> {
    if bytes.len() > MAX_ENCODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let summary = smf::validate_and_summarize(bytes).ok_or(AudioDecodeError::Invalid)?;
    let slice = summary.normalized_slice;
    let mut owned = Vec::new();
    owned
        .try_reserve_exact(slice.len())
        .map_err(|_| AudioDecodeError::AllocationFailed)?;
    owned.extend_from_slice(slice);
    if summary.format == 0 && summary.tracks > 1 {
        // Normalize malformed multi-track format-0 header to format-1 so strict SF2 sequencers accept it.
        owned[9] = 1;
    }
    let hash = fnv64(&owned);
    Ok(MidiClip {
        bytes: owned.into_boxed_slice(),
        fnv64: hash,
        duration_nanos: summary.duration_nanos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_format_0_midi_and_computes_tempo_duration() {
        // 480 TPQN, tempo 500_000 us/qn (120 BPM), note lasting 960 ticks = 1.0s
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        let track = [
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // SetTempo 500_000
            0x00, 0x90, 0x3C, 0x40, // Note On C4
            0x87, 0x40, 0x80, 0x3C, 0x00, // delta 960, Note Off C4
            0x00, 0xFF, 0x2F, 0x00, // End of track
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration_nanos, 1_000_000_000);
        assert!(
            !clip.bytes.is_empty()
                && clip.bytes.len() <= MAX_ENCODED_AUDIO_BYTES
                && clip.duration_nanos > 0
        );
    }

    #[test]
    fn parses_tempo_change_in_smf() {
        // 480 TPQN: first 480 ticks at 120 BPM (500ms), next 480 ticks at 60 BPM (1000ms) -> 1.5s
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        let track = [
            0x00, 0x90, 0x3C, 0x40, // tick 0
            0x83, 0x60, 0xFF, 0x51, 0x03, 0x0F, 0x42, 0x40, // tick 480: tempo 1_000_000
            0x83, 0x60, 0x80, 0x3C, 0x00, // tick 960
            0x00, 0xFF, 0x2F, 0x00,
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration_nanos, 1_500_000_000);
    }

    #[test]
    fn skips_extended_header_and_unknown_chunks() {
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&8u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        smf.extend_from_slice(&[0xAA, 0xBB]);
        smf.extend_from_slice(b"XTRA");
        smf.extend_from_slice(&2u32.to_be_bytes());
        smf.extend_from_slice(&[0x01, 0x02]);
        let track = [
            0x00, 0x90, 0x3C, 0x40, 0x83, 0x60, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration_nanos, 500_000_000);
    }

    #[test]
    fn rejects_invalid_or_truncated_midi() {
        assert_eq!(
            decode(b"RIFF\x00\x00\x00\x00WAVE"),
            Err(AudioDecodeError::Invalid)
        );
        assert_eq!(
            decode(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x10\x00"),
            Err(AudioDecodeError::Invalid)
        );
    }
}
