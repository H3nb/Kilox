// SPDX-License-Identifier: GPL-3.0-only
//! VM-side handlers for JSR-135 RateControl, TempoControl, PitchControl, MIDIControl,
//! StopTimeControl, and MetaDataControl.

use super::events::Kind;
use super::midi_device::MidiDeviceState;
use super::player::{
    Phase, MAX_PITCH_MILLI, MAX_RATE_MILLI, MAX_TEMPO_MILLI, MIN_PITCH_MILLI, MIN_RATE_MILLI,
    MIN_TEMPO_MILLI,
};
use super::{get, player_mut, INVALID, WRONG_STATE};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::natives::NativeId;
use crate::profile::vm::NativeFault;
use crate::profile::vm::{
    gc, heap_object_mut, ArrayKind, ClassId, ExecutionError, IntFrame, IntMachine, ObjectBody,
    ObjectId, ObjectRecord, SessionServiceHandler, Value,
};
use kilox_host::audio::AudioFormat;
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

pub(crate) trait MediaControlsExt {
    fn require_live_player(&self, player_id: ObjectId) -> Result<(), StringFault>;
    fn media_set_rate(
        &mut self,
        player_id: ObjectId,
        millirate: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault>;
    fn media_get_rate(&self, player_id: ObjectId) -> Result<i32, StringFault>;
    fn media_set_tempo(
        &mut self,
        player_id: ObjectId,
        millitempo: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault>;
    fn media_get_tempo(&self, player_id: ObjectId) -> Result<i32, StringFault>;
    fn media_set_pitch(
        &mut self,
        player_id: ObjectId,
        millisemitones: i32,
    ) -> Result<i32, StringFault>;
    fn media_get_pitch(&self, player_id: ObjectId) -> Result<i32, StringFault>;
    fn require_midi_channel(channel: i32) -> Result<usize, StringFault>;
    fn midi_state_mut(&mut self, player_id: ObjectId) -> Result<&mut MidiDeviceState, StringFault>;
    fn media_midi_get_program(&self, player_id: ObjectId, channel: i32)
        -> Result<i32, StringFault>;
    fn media_midi_get_channel_volume(
        &self,
        player_id: ObjectId,
        channel: i32,
    ) -> Result<i32, StringFault>;
    fn media_midi_set_program(
        &mut self,
        player_id: ObjectId,
        channel: i32,
        bank: i32,
        program: i32,
    ) -> Result<(), StringFault>;
    fn media_midi_set_channel_volume(
        &mut self,
        player_id: ObjectId,
        channel: i32,
        volume: i32,
    ) -> Result<(), StringFault>;
    fn media_midi_short_event(
        &mut self,
        player_id: ObjectId,
        status: i32,
        data1: i32,
        data2: i32,
    ) -> Result<(), StringFault>;
    fn media_midi_long_event(
        &mut self,
        player_id: ObjectId,
        data: &[u8],
    ) -> Result<i32, StringFault>;
    fn media_set_stop_time(
        &mut self,
        player_id: ObjectId,
        stop_time_micros: i64,
        now: Option<u64>,
    ) -> Result<(), StringFault>;
    fn media_get_stop_time(
        &mut self,
        player_id: ObjectId,
        now: Option<u64>,
    ) -> Result<i64, StringFault>;
    fn media_metadata_keys(&mut self, player_id: ObjectId) -> Result<Value, StringFault>;
    fn media_metadata_value(
        &mut self,
        player_id: ObjectId,
        key_val: Value,
    ) -> Result<Value, StringFault>;
}

impl MediaControlsExt for IntMachine {
    fn require_live_player(&self, player_id: ObjectId) -> Result<(), StringFault> {
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(())
    }
    fn media_set_rate(
        &mut self,
        player_id: ObjectId,
        millirate: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        if let Some(now) = now {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            } else {
                player.sync(now);
            }
        }
        let clamped = millirate.clamp(MIN_RATE_MILLI, MAX_RATE_MILLI);
        player.rate_milli = clamped;
        Ok(clamped)
    }
    fn media_get_rate(&self, player_id: ObjectId) -> Result<i32, StringFault> {
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state.rate_milli)
    }
    fn media_set_tempo(
        &mut self,
        player_id: ObjectId,
        millitempo: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        if let Some(now) = now {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            } else {
                player.sync(now);
            }
        }
        let clamped = millitempo.clamp(MIN_TEMPO_MILLI, MAX_TEMPO_MILLI);
        player.tempo_milli = clamped;
        Ok(clamped)
    }
    fn media_get_tempo(&self, player_id: ObjectId) -> Result<i32, StringFault> {
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state.tempo_milli)
    }
    fn media_set_pitch(
        &mut self,
        player_id: ObjectId,
        millisemitones: i32,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        let clamped = millisemitones.clamp(MIN_PITCH_MILLI, MAX_PITCH_MILLI);
        player.pitch_milli = clamped;
        Ok(clamped)
    }
    fn media_get_pitch(&self, player_id: ObjectId) -> Result<i32, StringFault> {
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state.pitch_milli)
    }
    fn require_midi_channel(channel: i32) -> Result<usize, StringFault> {
        if !(0..=15).contains(&channel) {
            return Err(StringFault::Guest(ClassId::IllegalArgumentException));
        }
        Ok(channel as usize)
    }
    fn midi_state_mut(&mut self, player_id: ObjectId) -> Result<&mut MidiDeviceState, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        if player.midi_state.is_none() {
            player.midi_state = Some(Box::new(MidiDeviceState::default()));
        }
        player
            .midi_state
            .as_deref_mut()
            .ok_or_else(|| ExecutionError::InvalidHeapState.into())
    }
    fn media_midi_get_program(
        &self,
        player_id: ObjectId,
        channel: i32,
    ) -> Result<i32, StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state
            .midi_state
            .as_deref()
            .map_or(0, |ms| ms.get_program_packed(ch)))
    }
    fn media_midi_get_channel_volume(
        &self,
        player_id: ObjectId,
        channel: i32,
    ) -> Result<i32, StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state
            .midi_state
            .as_deref()
            .map_or(100, |ms| ms.get_channel_volume(ch)))
    }
    fn media_midi_set_program(
        &mut self,
        player_id: ObjectId,
        channel: i32,
        bank: i32,
        program: i32,
    ) -> Result<(), StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        if !(0..=127).contains(&program) || (bank != -1 && !(0..=16383).contains(&bank)) {
            return Err(StringFault::Guest(ClassId::IllegalArgumentException));
        }
        self.midi_state_mut(player_id)?
            .set_program(ch, bank, program as u8);
        Ok(())
    }
    fn media_midi_set_channel_volume(
        &mut self,
        player_id: ObjectId,
        channel: i32,
        volume: i32,
    ) -> Result<(), StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        if !(0..=127).contains(&volume) {
            return Err(StringFault::Guest(ClassId::IllegalArgumentException));
        }
        self.midi_state_mut(player_id)?
            .set_channel_volume(ch, volume as u8);
        Ok(())
    }
    fn media_midi_short_event(
        &mut self,
        player_id: ObjectId,
        status: i32,
        data1: i32,
        data2: i32,
    ) -> Result<(), StringFault> {
        if !(0x80..=0xEF).contains(&status)
            || !(0..=127).contains(&data1)
            || !(0..=127).contains(&data2)
        {
            return Err(StringFault::Guest(ClassId::IllegalArgumentException));
        }
        self.midi_state_mut(player_id)?
            .short_midi_event(status as u8, data1 as u8, data2 as u8);
        Ok(())
    }
    fn media_midi_long_event(
        &mut self,
        player_id: ObjectId,
        data: &[u8],
    ) -> Result<i32, StringFault> {
        let consumed = self.midi_state_mut(player_id)?.long_midi_event(data);
        Ok(consumed as i32)
    }
    fn media_set_stop_time(
        &mut self,
        player_id: ObjectId,
        stop_time_micros: i64,
        now: Option<u64>,
    ) -> Result<(), StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        if let Some(now) = now {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            } else {
                player.sync(now);
            }
        }
        // JSR-135 StopTimeControl: illegal to call setStopTime on a started Player
        // if a media stop-time has already been set.
        if player.phase == Phase::Started && player.stop_time.is_some() {
            return Err(WRONG_STATE);
        }
        if stop_time_micros == i64::MAX {
            player.stop_time = None;
            return Ok(());
        }
        let target_nanos = (stop_time_micros.max(0) as u64).saturating_mul(1_000);
        if player.phase == Phase::Started && player.position >= target_nanos {
            if !player.events.listeners.is_empty() {
                player.events.reserve(1)?;
                player.events.emit(Kind::StoppedAtTime, player.position);
            }
            player.phase = Phase::Prefetched;
            player.anchor = 0;
            player.stop_time = None;
            player.reset_midi_playback();
            return Ok(());
        }
        player.stop_time = Some(target_nanos);
        Ok(())
    }
    fn media_get_stop_time(
        &mut self,
        player_id: ObjectId,
        now: Option<u64>,
    ) -> Result<i64, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&self.objects, self.profile.arena_mut()?, player_id)?;
        if let Some(now) = now {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            } else {
                player.sync(now);
            }
        }
        Ok(player
            .stop_time
            .map_or(i64::MAX, |ns| (ns / 1_000).min(i64::MAX as u64) as i64))
    }
    fn media_metadata_keys(&mut self, player_id: ObjectId) -> Result<Value, StringFault> {
        self.require_live_player(player_id)?;
        let count = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .metadata
            .len();
        let class = self
            .program
            .class_environment
            .reference_array_of(ClassId::String)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let array_id = self.allocate_array(class, count)?;
        for idx in 0..count {
            let units: Vec<u16> = {
                let state = get(&self.objects, self.profile.arena(), player_id)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let Some((key, _)) = state.metadata.get(idx) else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                key.encode_utf16().collect()
            };
            let java =
                JavaString::from_units(&units).map_err(|_| ExecutionError::AllocationFailed)?;
            let text = self.allocate_string(java, false)?;
            let ObjectBody::ReferenceArray(values) =
                &mut heap_object_mut(&mut self.objects, array_id)
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .body
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            values[idx] = text;
        }
        Ok(Value::Object(array_id))
    }
    fn media_metadata_value(
        &mut self,
        player_id: ObjectId,
        key_val: Value,
    ) -> Result<Value, StringFault> {
        self.require_live_player(player_id)?;
        if key_val == Value::Null {
            return Err(INVALID);
        }
        let key_units = self.string_value(key_val)?.as_units();
        let state = get(&self.objects, self.profile.arena(), player_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let found_units: Option<Vec<u16>> = state.metadata.iter().find_map(|(k, v)| {
            k.encode_utf16()
                .eq(key_units.iter().copied())
                .then(|| v.encode_utf16().collect())
        });
        let Some(units) = found_units else {
            return Err(INVALID);
        };
        let java = JavaString::from_units(&units).map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.allocate_string(java, false)?;
        Ok(Value::Object(id))
    }
}

pub(crate) fn metadata_keys_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    arena: &crate::profile::vm::MidpObjectArena,
) -> gc::AllocationNeed {
    let Some(Value::Object(player_id)) = frame.locals.first().copied().flatten() else {
        return gc::AllocationNeed::Object;
    };
    let Some(state) = get(objects, arena, player_id) else {
        return gc::AllocationNeed::Object;
    };
    let count = state.metadata.len();
    let string_bytes = state
        .metadata
        .iter()
        .map(|(k, _)| k.encode_utf16().count().saturating_mul(2))
        .fold(0usize, usize::saturating_add);
    gc::AllocationNeed::ArrayStringBatch {
        objects: count.saturating_add(1),
        array_bytes: count.saturating_mul(ArrayKind::Reference.element_bytes()),
        string_bytes,
    }
}

pub(super) fn extract_player_metadata(
    services: Option<&dyn SessionServiceHandler>,
    bytes: &[u8],
    hint: Option<AudioFormat>,
) -> Box<[(Box<str>, Box<str>)]> {
    let Some(decoder) = services.and_then(SessionServiceHandler::audio_decoder) else {
        return Box::new([]);
    };
    decoder
        .extract_metadata(bytes, hint)
        .into_iter()
        .map(|(k, v)| (k.into_boxed_str(), v.into_boxed_str()))
        .collect::<Vec<_>>()
        .into_boxed_slice()
}

fn map_fault(fault: StringFault) -> NativeFault {
    match fault {
        StringFault::Guest(class) => NativeFault::Guest(class),
        StringFault::Host(reason) => NativeFault::Host(reason),
    }
}

fn local_native_int(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<i32, NativeFault> {
    match machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
    {
        Some(Value::Int(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(crate) fn invoke_control_native(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let Some(Value::Object(player_id)) = machine.frames[frame_index]
        .locals
        .first()
        .copied()
        .flatten()
    else {
        return Err(NativeFault::Guest(ClassId::IllegalStateException));
    };
    let now = services.map(SessionServiceHandler::now_nanos);
    match id {
        NativeId::MediaSetRate => {
            let rate = local_native_int(machine, frame_index, 1)?;
            let actual = machine
                .media_set_rate(player_id, rate, now)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(actual)))
        }
        NativeId::MediaGetRate => {
            let value = machine.media_get_rate(player_id).map_err(map_fault)?;
            Ok(Some(Value::Int(value)))
        }
        NativeId::MediaSetTempo => {
            let tempo = local_native_int(machine, frame_index, 1)?;
            let actual = machine
                .media_set_tempo(player_id, tempo, now)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(actual)))
        }
        NativeId::MediaGetTempo => {
            let value = machine.media_get_tempo(player_id).map_err(map_fault)?;
            Ok(Some(Value::Int(value)))
        }
        NativeId::MediaSetPitch => {
            let pitch = local_native_int(machine, frame_index, 1)?;
            let actual = machine
                .media_set_pitch(player_id, pitch)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(actual)))
        }
        NativeId::MediaGetPitch => {
            let value = machine.media_get_pitch(player_id).map_err(map_fault)?;
            Ok(Some(Value::Int(value)))
        }
        NativeId::MediaMidiGetProgram => {
            let ch = local_native_int(machine, frame_index, 1)?;
            let value = machine
                .media_midi_get_program(player_id, ch)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(value)))
        }
        NativeId::MediaMidiGetChannelVolume => {
            let ch = local_native_int(machine, frame_index, 1)?;
            let value = machine
                .media_midi_get_channel_volume(player_id, ch)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(value)))
        }
        NativeId::MediaMidiSetProgram => {
            let ch = local_native_int(machine, frame_index, 1)?;
            let bank = local_native_int(machine, frame_index, 2)?;
            let prog = local_native_int(machine, frame_index, 3)?;
            machine
                .media_midi_set_program(player_id, ch, bank, prog)
                .map_err(map_fault)?;
            Ok(None)
        }
        NativeId::MediaMidiShortEvent => {
            let status = local_native_int(machine, frame_index, 1)?;
            let data1 = local_native_int(machine, frame_index, 2)?;
            let data2 = local_native_int(machine, frame_index, 3)?;
            machine
                .media_midi_short_event(player_id, status, data1, data2)
                .map_err(map_fault)?;
            Ok(None)
        }
        NativeId::MediaMidiLongEvent => {
            let Some(Value::Object(arr_id)) =
                machine.frames[frame_index].locals.get(1).copied().flatten()
            else {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            };
            let offset = local_native_int(machine, frame_index, 2)?;
            let length = local_native_int(machine, frame_index, 3)?;
            let raw = machine
                .byte_array(arr_id)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Ok(start) = usize::try_from(offset) else {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            };
            let Ok(len) = usize::try_from(length) else {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            };
            let Some(slice) = start.checked_add(len).and_then(|end| raw.get(start..end)) else {
                return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
            };
            let bytes: Vec<u8> = slice.iter().map(|&b| b as u8).collect();
            let consumed = machine
                .media_midi_long_event(player_id, &bytes)
                .map_err(map_fault)?;
            Ok(Some(Value::Int(consumed)))
        }
        NativeId::MediaMidiSetChannelVolume => {
            let ch = local_native_int(machine, frame_index, 1)?;
            let volume = local_native_int(machine, frame_index, 2)?;
            machine
                .media_midi_set_channel_volume(player_id, ch, volume)
                .map_err(map_fault)?;
            Ok(None)
        }
        NativeId::MediaSetStopTime => {
            let Some(Value::Long(stop_time)) =
                machine.frames[frame_index].locals.get(1).copied().flatten()
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            machine
                .media_set_stop_time(player_id, stop_time, now)
                .map_err(map_fault)?;
            Ok(None)
        }
        NativeId::MediaGetStopTime => {
            let stop_time = machine
                .media_get_stop_time(player_id, now)
                .map_err(map_fault)?;
            Ok(Some(Value::Long(stop_time)))
        }
        NativeId::MediaMetaDataKeys => {
            let keys = machine.media_metadata_keys(player_id).map_err(map_fault)?;
            Ok(Some(keys))
        }
        NativeId::MediaMetaDataValue => {
            let key_val = machine.frames[frame_index]
                .locals
                .get(1)
                .copied()
                .flatten()
                .unwrap_or(Value::Null);
            let value = machine
                .media_metadata_value(player_id, key_val)
                .map_err(map_fault)?;
            Ok(Some(value))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}
