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

pub(super) fn decode_audio(
    services: Option<&dyn SessionServiceHandler>,
    bytes: &[u8],
    hint: Option<AudioFormat>,
    invalid: ClassId,
) -> Result<MediaClip, StringFault> {
    let decoder = services
        .and_then(SessionServiceHandler::audio_decoder)
        .ok_or(StringFault::Guest(invalid))?;
    match decoder
        .decode(bytes, hint)
        .map_err(|err| media_decode_fault(err, invalid))?
    {
        DecodedAudio::Wave(clip) => Ok(MediaClip::Wave(clip)),
        DecodedAudio::Amr(clip) => Ok(MediaClip::Amr(clip)),
        DecodedAudio::ToneSequence(clip) => Ok(MediaClip::ToneSequence(clip)),
        DecodedAudio::Midi(clip) => Ok(MediaClip::Midi(clip)),
        DecodedAudio::Mp3(clip) => Ok(MediaClip::Mp3(clip)),
        DecodedAudio::Aac(clip) => Ok(MediaClip::Aac(clip)),
        _ => Err(StringFault::Guest(invalid)),
    }
}
