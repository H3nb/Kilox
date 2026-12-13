// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_host::audio::{AudioDecodeError, AudioFormat, DecodedAudio};

use crate::profile::vm::{ClassId, ExecutionError, SessionServiceHandler};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

use super::{
    MediaClip, AAC, AMR, IMELODY, MIDI, MP3, MP4_AUDIO, SMAF, THREE_GPP_AUDIO, TONE_SEQ, WAV,
};

/// Some Nokia Sound buffers end in zero fill before the declared end of
/// the final PCM chunk. Keep every available sample (unsigned zero is not
/// silence) and adjust only the private copy. MMAPI and WAV parsing stay strict.
pub(super) fn bound_nokia_pcm_data(bytes: &mut [u8]) {
    let Some((header, data)) = bytes.split_at_mut_checked(44) else {
        return;
    };
    if &header[..4] != b"RIFF"
        || &header[8..24] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0"
        || &header[32..40] != b"\x01\0\x08\0data"
        || data.is_empty()
        || !data.len().is_multiple_of(2)
    {
        return;
    }
    let declared = u32::from_le_bytes([header[40], header[41], header[42], header[43]]) as usize;
    if declared <= data.len()
        || declared > kilox_host::audio::MAX_ENCODED_AUDIO_BYTES - 44
        || !declared.is_multiple_of(2)
        || header[4..8] != ((declared + 36) as u32).to_le_bytes()
        // Require at least as much zero fill as the missing suffix.
        || data.iter().rev().take_while(|&&b| b == 0).count() < declared - data.len()
    {
        return;
    }
    header[4..8].copy_from_slice(&((data.len() + 36) as u32).to_le_bytes());
    header[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
}

pub(crate) enum MediaFormat {
    Encoded(AudioFormat),
    ToneSequence,
}

pub(super) fn mime_base_units(text: &JavaString) -> &[u16] {
    let units = text.as_units();
    let end = units
        .iter()
        .position(|&u| u == u16::from(b';'))
        .unwrap_or(units.len());
    let mut slice = &units[..end];
    while let Some((&first, rest)) = slice.split_first() {
        if u8::try_from(first).is_ok_and(|b| b.is_ascii_whitespace()) {
            slice = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = slice.split_last() {
        if u8::try_from(last).is_ok_and(|b| b.is_ascii_whitespace()) {
            slice = rest;
        } else {
            break;
        }
    }
    slice
}

pub(super) fn units_match_ascii_case(units: &[u16], ascii: &str) -> bool {
    units.len() == ascii.len()
        && units.iter().zip(ascii.bytes()).all(|(&unit, byte)| {
            u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
        })
}

pub(super) fn midi_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MIDI)
        || units_match_ascii_case(base, "audio/x-midi")
        || units_match_ascii_case(base, "audio/sp-midi")
        || units_match_ascii_case(base, "audio/mid")
        || units_match_ascii_case(base, "audio/x-mid")
}

pub(super) fn wav_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, WAV)
        || units_match_ascii_case(base, "audio/wav")
        || units_match_ascii_case(base, "audio/wave")
        || units_match_ascii_case(base, "audio/x-pn-wav")
        || units_match_ascii_case(base, "audio/vnd.wave")
}

pub(super) fn amr_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, AMR)
        || units_match_ascii_case(base, "audio/amr-nb")
        || units_match_ascii_case(base, "audio/x-amr")
}

pub(super) fn mp3_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MP3)
        || units_match_ascii_case(base, "audio/mp3")
        || units_match_ascii_case(base, "audio/x-mp3")
        || units_match_ascii_case(base, "audio/x-mpeg")
}

pub(super) fn tone_seq_type(text: &JavaString) -> bool {
    units_match_ascii_case(mime_base_units(text), TONE_SEQ)
}

pub(super) fn imelody_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, IMELODY)
        || units_match_ascii_case(base, "audio/x-imelody")
        || units_match_ascii_case(base, "text/x-imelody")
}

pub(super) fn smaf_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, "application/x-smaf")
        || units_match_ascii_case(base, SMAF)
        || units_match_ascii_case(base, "audio/mmf")
        || units_match_ascii_case(base, "audio/x-mmf")
        || units_match_ascii_case(base, "audio/smaf")
        || units_match_ascii_case(base, "audio/x-smaf")
}

pub(super) fn aac_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, AAC) || units_match_ascii_case(base, "audio/mp4a-latm")
}

pub(super) fn iso_audio_container_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MP4_AUDIO)
        || units_match_ascii_case(base, "audio/m4a")
        || units_match_ascii_case(base, "audio/x-m4a")
        || units_match_ascii_case(base, THREE_GPP_AUDIO)
}

pub(super) fn text_matches(text: &JavaString, ascii: &str) -> bool {
    text.as_units().iter().copied().eq(ascii.encode_utf16())
}

pub(crate) enum ParsedLocator {
    Resource(String),
    ToneDevice,
    MidiDevice,
}

pub(super) fn media_decode_fault(error: AudioDecodeError, invalid: ClassId) -> StringFault {
    match error {
        AudioDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => StringFault::Guest(invalid),
    }
}

/// Only a decoder's explicit rejection of the input yields None. Missing
/// services and resource failures must remain immediate errors.
pub(super) fn decode_audio(
    services: Option<&dyn SessionServiceHandler>,
    bytes: &[u8],
    hint: Option<AudioFormat>,
    invalid: ClassId,
) -> Result<Option<MediaClip>, StringFault> {
    let decoder = services
        .and_then(SessionServiceHandler::audio_decoder)
        .ok_or(StringFault::Guest(invalid))?;
    let decoded = match decoder.decode(bytes, hint) {
        Ok(decoded) => decoded,
        Err(AudioDecodeError::Invalid) => return Ok(None),
        Err(err) => return Err(media_decode_fault(err, invalid)),
    };
    match decoded {
        DecodedAudio::Wave(clip) => Ok(MediaClip::Wave(clip)),
        DecodedAudio::Amr(clip) => Ok(MediaClip::Amr(clip)),
        DecodedAudio::ToneSequence(clip) => Ok(MediaClip::ToneSequence(clip)),
        DecodedAudio::Midi(clip) => Ok(MediaClip::Midi(clip)),
        DecodedAudio::Mp3(clip) => Ok(MediaClip::Mp3(clip)),
        DecodedAudio::Aac(clip) => Ok(MediaClip::Aac(clip)),
        _ => Err(StringFault::Guest(invalid)),
    }
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::vm::{SessionCallOutcome, SessionService};
    use kilox_host::audio::AudioDecoder;

    struct RejectingDecoder(AudioDecodeError);

    impl AudioDecoder for RejectingDecoder {
        fn decode(
            &self,
            _: &[u8],
            _: Option<AudioFormat>,
        ) -> Result<DecodedAudio, AudioDecodeError> {
            Err(self.0)
        }
    }

    impl SessionServiceHandler for RejectingDecoder {
        fn now_nanos(&self) -> u64 {
            0
        }

        fn call(
            &mut self,
            _: SessionService,
            _: [i32; 3],
        ) -> Result<SessionCallOutcome, ExecutionError> {
            Err(ExecutionError::UnsupportedClassOperation)
        }

        fn audio_decoder(&self) -> Option<&dyn AudioDecoder> {
            Some(self)
        }
    }

    #[test]
    fn ota_rejection_is_distinct_from_missing_services_and_allocation_failure() {
        let decode = |services: Option<&dyn SessionServiceHandler>| {
            decode_audio(
                services,
                &[],
                Some(AudioFormat::NokiaOta),
                ClassId::IllegalArgumentException,
            )
        };
        assert!(matches!(
            decode(None),
            Err(StringFault::Guest(ClassId::IllegalArgumentException))
        ));
        assert!(matches!(
            decode(Some(&RejectingDecoder(AudioDecodeError::AllocationFailed))),
            Err(StringFault::Host(ExecutionError::AllocationFailed))
        ));
        assert!(matches!(
            decode(Some(&RejectingDecoder(AudioDecodeError::Invalid))),
            Ok(None)
        ));
    }
}
