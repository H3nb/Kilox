// SPDX-License-Identifier: GPL-3.0-only
//! Bounded media decoding and metadata extraction outside the audio callback.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod aac;
mod amr;
mod gsm;
mod imy;
mod midi;
mod mp3;
mod ota;
mod smaf;
mod wave;

use kilox_host::audio::{
    AacClip, AudioDecodeError, AudioDecoder, AudioFormat, DecodedAudio, MidiClip, Mp3Clip, PcmClip,
    MAX_DECODED_AUDIO_BYTES, MAX_ENCODED_AUDIO_BYTES,
};

/// The stateless decoder used by MIDP sessions. AAC probing is available even
/// when the optional AAC mixer voice is disabled, since 3GPP can contain AMR.
#[derive(Debug, Default)]
pub struct MediaDecoder;

impl AudioDecoder for MediaDecoder {
    fn decode(
        &self,
        bytes: &[u8],
        hint: Option<AudioFormat>,
    ) -> Result<DecodedAudio, AudioDecodeError> {
        if bytes.len() > MAX_ENCODED_AUDIO_BYTES {
            return Err(AudioDecodeError::Invalid);
        }
        match hint.unwrap_or_else(|| detect(bytes)) {
            AudioFormat::Wave => match wave::decode_media(bytes)? {
                wave::DecodedWave::Pcm(clip) => Ok(DecodedAudio::Wave(clip)),
                wave::DecodedWave::Mp3(clip) => Ok(DecodedAudio::Mp3(clip)),
            },
            AudioFormat::Midi => midi::decode(bytes).map(DecodedAudio::Midi),
            AudioFormat::Amr => amr::decode(bytes).map(DecodedAudio::Amr),
            AudioFormat::Mp3 => mp3::decode(bytes).map(DecodedAudio::Mp3),
            AudioFormat::AacOrContainer => match aac::decode(bytes)? {
                aac::DecodedContainer::Aac(clip) => Ok(DecodedAudio::Aac(clip)),
                aac::DecodedContainer::Amr(clip) => Ok(DecodedAudio::Amr(clip)),
            },
            AudioFormat::Imelody => imy::decode(bytes).map(DecodedAudio::ToneSequence),
            AudioFormat::Smaf => match smaf::decode(bytes)? {
                smaf::DecodedSmaf::Wave(clip) => Ok(DecodedAudio::Wave(clip)),
                smaf::DecodedSmaf::Midi(clip) => Ok(DecodedAudio::Midi(clip)),
            },
            AudioFormat::NokiaOta => ota::decode(bytes).map(DecodedAudio::Wave),
            _ => Err(AudioDecodeError::Invalid),
        }
    }

    fn extract_metadata(&self, bytes: &[u8], hint: Option<AudioFormat>) -> Vec<(String, String)> {
        if bytes.len() > MAX_ENCODED_AUDIO_BYTES {
            return Vec::new();
        }
        let format = hint.unwrap_or_else(|| detect(bytes));
        crate::metadata::extract(bytes, format)
    }
}

fn detect(bytes: &[u8]) -> AudioFormat {
    if bytes.starts_with(b"RIFF") {
        AudioFormat::Wave
    } else if bytes.starts_with(b"MThd") {
        AudioFormat::Midi
    } else if amr::is_amr_nb(bytes) {
        AudioFormat::Amr
    } else if smaf::is_smaf(bytes) {
        AudioFormat::Smaf
    } else if imy::is_imelody(bytes) {
        AudioFormat::Imelody
    } else if aac::looks_like_isobmff(bytes) || aac::looks_like_adts(bytes) {
        AudioFormat::AacOrContainer
    } else {
        // The MPEG reader also accepts leading metadata and sync padding.
        AudioFormat::Mp3
    }
}

fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_respects_format_hints_and_input_budget() {
        let wave = b"RIFF\x28\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00\x40\x1f\x00\x00\x00\x7d\x00\x00\x04\x00\x10\x00data\x04\x00\x00\x00\x00\x80\xff\x7f";
        let clip = DecodedAudio::Wave(PcmClip {
            rate: 8_000,
            channels: 2,
            samples: Box::new([i16::MIN, i16::MAX]),
        });
        assert_eq!(MediaDecoder.decode(wave, None), Ok(clip.clone()));
        assert_eq!(MediaDecoder.decode(wave, Some(AudioFormat::Wave)), Ok(clip));
        assert_eq!(
            MediaDecoder.decode(wave, Some(AudioFormat::Midi)),
            Err(AudioDecodeError::Invalid)
        );

        let mut padded = vec![0; MAX_ENCODED_AUDIO_BYTES + 1];
        padded[..wave.len()].copy_from_slice(wave);
        assert!(MediaDecoder
            .decode(&padded[..MAX_ENCODED_AUDIO_BYTES], None)
            .is_ok());
        assert_eq!(
            MediaDecoder.decode(&padded, None),
            Err(AudioDecodeError::Invalid)
        );
    }
}
