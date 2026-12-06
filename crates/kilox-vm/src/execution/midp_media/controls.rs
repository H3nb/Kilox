// SPDX-License-Identifier: GPL-3.0-only
//! VM-side handlers for JSR-135 RateControl, TempoControl, PitchControl, and MIDIControl.

use super::midi_device::MidiDeviceState;
use super::player::{
    Phase, MAX_PITCH_MILLI, MAX_RATE_MILLI, MAX_TEMPO_MILLI, MIN_PITCH_MILLI, MIN_RATE_MILLI,
    MIN_TEMPO_MILLI,
};
use super::{get, player_mut, WRONG_STATE};
use crate::execution::cldc::strings::StringFault;
use crate::execution::vm::{ClassId, ExecutionError, IntMachine, ObjectId};

impl IntMachine {
    fn require_live_player(&self, player_id: ObjectId) -> Result<(), StringFault> {
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(())
    }

    pub(in crate::execution) fn media_set_rate(
        &mut self,
        player_id: ObjectId,
        millirate: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&mut self.objects, player_id);
        if let Some(now) = now {
            player.sync(now);
        }
        let clamped = millirate.clamp(MIN_RATE_MILLI, MAX_RATE_MILLI);
        player.rate_milli = clamped;
        Ok(clamped)
    }

    pub(in crate::execution) fn media_get_rate(
        &self,
        player_id: ObjectId,
    ) -> Result<i32, StringFault> {
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state.rate_milli)
    }

    pub(in crate::execution) fn media_set_tempo(
        &mut self,
        player_id: ObjectId,
        millitempo: i32,
        now: Option<u64>,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&mut self.objects, player_id);
        if let Some(now) = now {
            player.sync(now);
        }
        let clamped = millitempo.clamp(MIN_TEMPO_MILLI, MAX_TEMPO_MILLI);
        player.tempo_milli = clamped;
        Ok(clamped)
    }

    pub(in crate::execution) fn media_get_tempo(
        &self,
        player_id: ObjectId,
    ) -> Result<i32, StringFault> {
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state.tempo_milli)
    }

    pub(in crate::execution) fn media_set_pitch(
        &mut self,
        player_id: ObjectId,
        millisemitones: i32,
    ) -> Result<i32, StringFault> {
        self.require_live_player(player_id)?;
        let player = player_mut(&mut self.objects, player_id);
        let clamped = millisemitones.clamp(MIN_PITCH_MILLI, MAX_PITCH_MILLI);
        player.pitch_milli = clamped;
        Ok(clamped)
    }

    pub(in crate::execution) fn media_get_pitch(
        &self,
        player_id: ObjectId,
    ) -> Result<i32, StringFault> {
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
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
        let player = player_mut(&mut self.objects, player_id);
        if player.midi_state.is_none() {
            player.midi_state = Some(Box::new(MidiDeviceState::default()));
        }
        player
            .midi_state
            .as_deref_mut()
            .ok_or_else(|| ExecutionError::InvalidHeapState.into())
    }

    pub(in crate::execution) fn media_midi_get_program(
        &self,
        player_id: ObjectId,
        channel: i32,
    ) -> Result<i32, StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state
            .midi_state
            .as_deref()
            .map_or(0, |ms| ms.get_program_packed(ch)))
    }

    pub(in crate::execution) fn media_midi_get_channel_volume(
        &self,
        player_id: ObjectId,
        channel: i32,
    ) -> Result<i32, StringFault> {
        let ch = Self::require_midi_channel(channel)?;
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return Err(WRONG_STATE);
        }
        Ok(state
            .midi_state
            .as_deref()
            .map_or(100, |ms| ms.get_channel_volume(ch)))
    }

    pub(in crate::execution) fn media_midi_set_program(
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

    pub(in crate::execution) fn media_midi_set_channel_volume(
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

    pub(in crate::execution) fn media_midi_short_event(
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

    pub(in crate::execution) fn media_midi_long_event(
        &mut self,
        player_id: ObjectId,
        data: &[u8],
    ) -> Result<i32, StringFault> {
        let consumed = self.midi_state_mut(player_id)?.long_midi_event(data);
        Ok(consumed as i32)
    }
}
