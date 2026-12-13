// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use kilox_host::audio::{AudioFormat, MAX_DECODED_AUDIO_BYTES, MAX_ENCODED_AUDIO_BYTES};

use crate::profile::vm::{
    gc, heap_object_mut, ArrayKind, ClassId, ExecutionError, IntFrame, IntMachine, ObjectBody,
    ObjectId, ObjectRecord, SessionServiceHandler, Value,
};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::byte_io::integer;
use kilox_vm::execution::cldc::strings::StringFault;

use super::controls;
use super::mime::{
    aac_type, amr_type, decode_audio, imelody_type, iso_audio_container_type, media_decode_fault,
    midi_type, mime_base_units, mp3_type, smaf_type, text_matches, tone_seq_type,
    units_match_ascii_case, wav_type, MediaFormat, ParsedLocator,
};
use super::player::Phase;
use super::stream;
use super::tone;
use super::{
    audio_bytes_for_players, get, player_mut, Call, MediaClip, Player, AAC, CONTENT_TYPES,
    DEVICE_LOCATOR, INVALID, LOCATOR, MIDI, MIDI_DEVICE_LOCATOR, TONE_DEVICE_LOCATOR, TONE_SEQ,
    WRONG_STATE,
};

pub(crate) trait MediaCreationExt {
    fn install_clip(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
    ) -> Result<Value, StringFault>;
    fn install_clip_with_metadata(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
        metadata: Box<[(Box<str>, Box<str>)]>,
    ) -> Result<Value, StringFault>;
    fn install_player(
        &mut self,
        bytes: &[u8],
        expected: Option<MediaFormat>,
        source: Option<ObjectId>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault>;
    fn play_tone(
        &mut self,
        note: i32,
        duration_ms: i32,
        volume: i32,
        now: u64,
    ) -> Result<(), StringFault>;
    fn create_nokia_freq_player(
        &mut self,
        freq_hz: i32,
        duration_ms: i64,
    ) -> Result<Value, StringFault>;
    fn create_nokia_data_player(
        &mut self,
        data: ObjectId,
        format_type: i32,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault>;
    fn set_tone_sequence(
        &mut self,
        player_id: ObjectId,
        sequence: &[i8],
    ) -> Result<(), StringFault>;
    fn allocate_companion_instance(
        &mut self,
        class_name: &[u8],
        fields: Vec<Value>,
    ) -> Result<Option<ObjectId>, StringFault>;
    fn parse_locator(&self, value: Value) -> Result<ParsedLocator, StringFault>;
    fn query_media(
        &mut self,
        call: Call,
        value: Value,
        aac_supported: Option<bool>,
    ) -> Result<Value, StringFault>;
    fn media_string(&mut self, text: &str) -> Result<ObjectId, StringFault>;
    fn parse_media_mime(&self, value: Value) -> Result<Option<MediaFormat>, StringFault>;
}

impl MediaCreationExt for IntMachine {
    fn install_clip(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
    ) -> Result<Value, StringFault> {
        self.install_clip_with_metadata(clip, source, Box::new([]))
    }
    fn install_clip_with_metadata(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
        metadata: Box<[(Box<str>, Box<str>)]>,
    ) -> Result<Value, StringFault> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        if audio_bytes_for_players(
            &self.objects,
            self.profile.arena(),
            self.profile.player_objects(),
        )
        .saturating_add(clip.audio_bytes())
            > MAX_DECODED_AUDIO_BYTES
        {
            return Err(self.unsupported_media());
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.available_object_id()?;
        let slot = self
            .profile
            .arena_mut()?
            .insert_player(Player::new(clip, source, metadata));
        self.push_non_user_object(ObjectRecord {
            id,
            class: self.midp_id(MidpClass::PcmPlayer),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: crate::profile::vm::TAG_PLAYER,
                slot,
            },
        })?;
        self.profile
            .midp_mut()
            .ok_or(ExecutionError::InvalidHeapState)?
            .player_objects
            .push(id);
        Ok(Value::Object(id))
    }
    fn install_player(
        &mut self,
        bytes: &[u8],
        expected: Option<MediaFormat>,
        source: Option<ObjectId>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let map_error = |error| media_decode_fault(error, self.midp_id(MidpClass::MediaException));
        let (clip, metadata) = match expected {
            Some(MediaFormat::ToneSequence) => {
                let mut signed = Vec::new();
                signed
                    .try_reserve_exact(bytes.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                signed.extend(bytes.iter().map(|&byte| byte as i8));
                (
                    MediaClip::ToneSequence(tone::decode_sequence(&signed).map_err(map_error)?),
                    Box::new([]) as Box<[(Box<str>, Box<str>)]>,
                )
            }
            format => {
                let hint = match format {
                    Some(MediaFormat::Encoded(format)) => Some(format),
                    _ => None,
                };
                let clip = decode_audio(
                    services,
                    bytes,
                    hint,
                    self.midp_id(MidpClass::MediaException),
                )?
                .ok_or_else(|| self.unsupported_media())?;
                let metadata = controls::extract_player_metadata(services, bytes, hint);
                (clip, metadata)
            }
        };
        if services.and_then(SessionServiceHandler::aac_playback_supported) == Some(false)
            && matches!(clip, MediaClip::Aac(_))
        {
            return Err(self.unsupported_media());
        }
        self.install_clip_with_metadata(clip, source, metadata)
    }
    fn play_tone(
        &mut self,
        note: i32,
        duration_ms: i32,
        volume: i32,
        now: u64,
    ) -> Result<(), StringFault> {
        if !(0..=127).contains(&note) || duration_ms <= 0 {
            return Err(INVALID);
        }
        let clamped_volume = volume.clamp(0, 100);
        if clamped_volume == 0 {
            return Ok(());
        }
        let clip = tone::synthesize_midi_note(note, duration_ms)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        let Value::Object(id) = self.install_clip(MediaClip::Wave(clip), None)? else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let player = player_mut(&self.objects, self.profile.arena_mut()?, id)?;
        player.volume = clamped_volume;
        player.start(now);
        Ok(())
    }
    fn create_nokia_freq_player(
        &mut self,
        freq_hz: i32,
        duration_ms: i64,
    ) -> Result<Value, StringFault> {
        let clip = tone::synthesize_frequency_tone(freq_hz, duration_ms)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        self.install_clip(MediaClip::Wave(clip), None)
    }
    fn create_nokia_data_player(
        &mut self,
        data: ObjectId,
        format_type: i32,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let format = match format_type {
            1 => AudioFormat::NokiaOta,
            5 => AudioFormat::Wave,
            _ => return Err(INVALID),
        };
        let bytes = self
            .byte_array(data)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if bytes.len() > MAX_ENCODED_AUDIO_BYTES {
            return Err(INVALID);
        }
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(bytes.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        owned.extend(bytes.iter().map(|&byte| byte as u8));
        // Some MIDlets use FORMAT_WAV for digitized sound stored as RFC 4867
        // AMR-NB. Keep this hint correction local to Nokia Sound.
        let format = if format == AudioFormat::Wave && owned.starts_with(b"#!AMR\n") {
            AudioFormat::Amr
        } else {
            if format == AudioFormat::Wave {
                super::mime::bound_nokia_pcm_data(&mut owned);
            }
            format
        };
        let clip = match decode_audio(
            services,
            &owned,
            Some(format),
            ClassId::IllegalArgumentException,
        )? {
            Some(clip) => clip,
            // Private Sound contract: defer only malformed OTA data to play().
            None if format == AudioFormat::NokiaOta => return Ok(Value::Null),
            None => return Err(INVALID),
        };
        let metadata = controls::extract_player_metadata(services, &owned, Some(format));
        self.install_clip_with_metadata(clip, None, metadata)
    }
    fn set_tone_sequence(
        &mut self,
        player_id: ObjectId,
        sequence: &[i8],
    ) -> Result<(), StringFault> {
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if !matches!(state.phase, Phase::Unrealized | Phase::Realized) {
            return Err(WRONG_STATE);
        }
        if !state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence) {
            return Err(WRONG_STATE);
        }
        let old_bytes = state.clip.as_ref().map_or(0, MediaClip::audio_bytes);
        let clip = tone::decode_sequence(sequence)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        let next_clip = MediaClip::ToneSequence(clip);
        let total_after = audio_bytes_for_players(
            &self.objects,
            self.profile.arena(),
            self.profile.player_objects(),
        )
        .saturating_sub(old_bytes)
        .saturating_add(next_clip.audio_bytes());
        if total_after > MAX_DECODED_AUDIO_BYTES {
            return Err(INVALID);
        }
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        player.clip = Some(next_clip);
        player.position = 0;
        Ok(())
    }
    fn allocate_companion_instance(
        &mut self,
        class_name: &[u8],
        fields: Vec<Value>,
    ) -> Result<Option<ObjectId>, StringFault> {
        let Some(class_id) = self.program.class_environment.id_for_name(class_name) else {
            return Ok(None);
        };
        let id = self.allocate_object(class_id)?;
        let mut encoded = Vec::new();
        encoded
            .try_reserve_exact(fields.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        {
            let layout = self
                .program
                .class_environment
                .class(class_id)
                .map(|info| info.instance_layout.as_slice())
                .ok_or(ExecutionError::InvalidHeapState)?;
            if layout.len() != fields.len() {
                return Err(ExecutionError::InvalidHeapState.into());
            }
            for (&field_id, value) in layout.iter().zip(fields.iter().copied()) {
                let field = self
                    .program
                    .fields
                    .get(field_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let raw = crate::profile::vm::encode_field_value(field.value_type, value)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                encoded.push(raw);
            }
        }
        let Some(record) = heap_object_mut(&mut self.objects, id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let ObjectBody::Instance(ref mut slots) = record.body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if slots.len() != encoded.len() {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        slots.copy_from_slice(&encoded);
        record.construction_complete = true;
        self.advance_incomplete_scan_after_complete(id);
        Ok(Some(id))
    }
    fn parse_locator(&self, value: Value) -> Result<ParsedLocator, StringFault> {
        if value == Value::Null {
            return Err(INVALID);
        }
        let locator = String::from_utf16(self.string_value(value)?.as_units())
            .map_err(|_| self.unsupported_media())?;
        if locator.eq_ignore_ascii_case(TONE_DEVICE_LOCATOR) {
            return Ok(ParsedLocator::ToneDevice);
        }
        if locator.eq_ignore_ascii_case(MIDI_DEVICE_LOCATOR) {
            return Ok(ParsedLocator::MidiDevice);
        }
        let raw_path = locator
            .strip_prefix("resource:/")
            .ok_or(self.unsupported_media())?
            .trim_start_matches('/');
        if raw_path.is_empty()
            || raw_path.ends_with(".class")
            || raw_path.len() > crate::archive::MAX_NAME_BYTES
        {
            return Err(self.unsupported_media());
        }
        Ok(ParsedLocator::Resource(raw_path.to_owned()))
    }
    fn query_media(
        &mut self,
        call: Call,
        value: Value,
        aac_supported: Option<bool>,
    ) -> Result<Value, StringFault> {
        let argument = if value == Value::Null {
            None
        } else {
            Some(self.string_value(value)?)
        };
        let aac_discoverable = aac_supported == Some(true);
        let formats = &CONTENT_TYPES[..CONTENT_TYPES.len() - usize::from(!aac_discoverable)];
        let results: &[&str] = match call {
            Call::ContentTypes if argument.is_none() => formats,
            Call::ContentTypes if argument.is_some_and(|arg| text_matches(arg, LOCATOR)) => {
                &formats[1..]
            }
            Call::ContentTypes if argument.is_some_and(|arg| text_matches(arg, DEVICE_LOCATOR)) => {
                &[TONE_SEQ, MIDI]
            }
            Call::Protocols if argument.is_none() => &[LOCATOR, DEVICE_LOCATOR],
            Call::Protocols if argument.is_some_and(midi_type) => &[LOCATOR, DEVICE_LOCATOR],
            Call::Protocols if argument.is_some_and(tone_seq_type) => &[DEVICE_LOCATOR],
            Call::Protocols
                if argument.is_some_and(|arg| {
                    wav_type(arg)
                        || amr_type(arg)
                        || mp3_type(arg)
                        // A media container can still carry supported AMR without AAC.
                        || iso_audio_container_type(arg)
                        || (aac_discoverable && units_match_ascii_case(mime_base_units(arg), AAC))
                        || imelody_type(arg)
                        || smaf_type(arg)
                }) =>
            {
                &[LOCATOR]
            }
            Call::ContentTypes | Call::Protocols => &[],
            _ => unreachable!("capability query"),
        };
        let class = self
            .program
            .class_environment
            .reference_array_of(ClassId::String)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let id = self.allocate_array(class, results.len())?;
        for (slot, result) in results.iter().enumerate() {
            let text = self.media_string(result)?;
            let ObjectBody::ReferenceArray(values) = &mut heap_object_mut(&mut self.objects, id)
                .ok_or(ExecutionError::InvalidHeapState)?
                .body
            else {
                unreachable!("reference array");
            };
            values[slot] = text;
        }
        Ok(Value::Object(id))
    }
    fn media_string(&mut self, text: &str) -> Result<ObjectId, StringFault> {
        let java = JavaString::from_modified_utf8(text.as_bytes())?;
        self.allocate_string(java, false)
    }
    fn parse_media_mime(&self, value: Value) -> Result<Option<MediaFormat>, StringFault> {
        if value == Value::Null {
            return Ok(None);
        }
        let text = self.string_value(value)?;
        let base = mime_base_units(text);
        if base.is_empty() {
            return Ok(None);
        }
        if wav_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Wave)))
        } else if midi_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Midi)))
        } else if amr_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Amr)))
        } else if mp3_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Mp3)))
        // Accept audio tracks from containers labeled with a video MIME type.
        } else if aac_type(text)
            || iso_audio_container_type(text)
            || units_match_ascii_case(base, "video/3gpp")
            || units_match_ascii_case(base, "video/mp4")
        {
            Ok(Some(MediaFormat::Encoded(AudioFormat::AacOrContainer)))
        } else if tone_seq_type(text) {
            Ok(Some(MediaFormat::ToneSequence))
        } else if imelody_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Imelody)))
        } else if smaf_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Smaf)))
        } else {
            Err(self.unsupported_media())
        }
    }
}

pub(crate) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
    machine: &IntMachine,
) -> gc::AllocationNeed {
    match call {
        Call::GrowStreamBuffer => {
            let bytes = match frame.stack.last() {
                Some(Value::Object(id)) => machine.byte_array(*id).map_or(0, <[i8]>::len),
                _ => 0,
            };
            gc::AllocationNeed::Array(stream::capacity_after_growth(bytes))
        }
        Call::CreateStream => {
            let len = frame.stack.last().copied().map_or(0, integer).max(0) as usize;
            gc::AllocationNeed::Audio(len.saturating_mul(2))
        }
        Call::PlayTone => {
            let duration = frame
                .stack
                .len()
                .checked_sub(2)
                .and_then(|idx| frame.stack.get(idx))
                .copied()
                .map_or(0, integer);
            gc::AllocationNeed::Audio(tone::tone_sample_count(duration).saturating_mul(2))
        }
        Call::CreateLocator => {
            let size = frame
                .stack
                .last()
                .and_then(|value| match machine.parse_locator(*value).ok()? {
                    ParsedLocator::Resource(path) => services?.resource_size(&path),
                    ParsedLocator::ToneDevice => Some(16),
                    ParsedLocator::MidiDevice => Some(0),
                })
                .unwrap_or(0);
            gc::AllocationNeed::Audio(size.saturating_mul(2))
        }
        Call::ContentType => gc::AllocationNeed::String(TONE_SEQ.len() * 2),
        Call::ContentTypes => gc::AllocationNeed::ArrayBatch {
            objects: CONTENT_TYPES.len() + 1,
            bytes: ArrayKind::Reference.element_bytes() * CONTENT_TYPES.len(),
        },
        Call::Protocols => gc::AllocationNeed::ArrayBatch {
            objects: 3,
            bytes: ArrayKind::Reference.element_bytes() * 2,
        },
        Call::GetControls => gc::AllocationNeed::ArrayBatch {
            objects: 8,
            bytes: ArrayKind::Reference.element_bytes() * 7,
        },
        _ => gc::AllocationNeed::Object,
    }
}
