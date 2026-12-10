// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_host::audio::MAX_DECODED_AUDIO_BYTES;

use crate::profile::vm::{
    heap_object, profile_handle, ExecutionError, HostObjectHandle, MidpObjectArena, ObjectId,
    ObjectRecord, SchedulerMachine, TAG_PLAYER,
};

use super::midi_device::LiveMidiEvent;
use super::player::{MediaClip, Phase, Player};

fn player_slot(objects: &[ObjectRecord], id: ObjectId) -> Option<u32> {
    let (tag, slot) = profile_handle(&heap_object(objects, id)?.body)?;
    (tag == TAG_PLAYER).then_some(slot)
}

pub(crate) fn get<'a>(
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    id: ObjectId,
) -> Option<&'a Player> {
    arena.player(player_slot(objects, id)?)
}

pub(crate) fn player_deadlines<'a>(
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    player_objects: &'a [ObjectId],
) -> impl Iterator<Item = u64> + 'a {
    player_objects
        .iter()
        .filter_map(move |&id| get(objects, arena, id))
        .filter_map(|player| player.deadline())
}

pub(crate) fn finish_due(
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    player_objects: &[ObjectId],
    now: u64,
) -> Result<(), ExecutionError> {
    for &id in player_objects {
        let Some(slot) = player_slot(objects, id) else {
            continue;
        };
        if let Some(player) = arena.player_mut(slot) {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn has_playing(
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    player_objects: &[ObjectId],
) -> bool {
    player_objects
        .iter()
        .any(|&id| get(objects, arena, id).is_some_and(|player| player.phase == Phase::Started))
}

/// Interleaved PCM and the current playback offset on the session clock.
pub struct PlayingAudio<'a> {
    pub player: HostObjectHandle,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub samples: &'a [i16],
    pub frame: usize,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active Standard MIDI File (SMF) stream and clock position on the session clock.
pub struct PlayingMidi<'a> {
    pub player: HostObjectHandle,
    pub smf_bytes: &'a [u8],
    pub content_hash: u64,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
    /// Real-time `MIDIControl` messages targeting this SMF synthesizer.
    pub live_events: &'a [LiveMidiEvent],
}

/// Active compressed MPEG audio (MP3/MP2/MP1) stream and clock position on the session clock.
pub struct PlayingMp3<'a> {
    pub player: HostObjectHandle,
    pub mp3_bytes: &'a [u8],
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active compressed AAC (MP4/M4A/3GPP/ADTS) stream and clock position on the session clock.
pub struct PlayingAac<'a> {
    pub player: HostObjectHandle,
    pub aac_bytes: &'a [u8],
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_isobmff: bool,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active real-time MIDIControl / `device://midi` synthesizer event stream.
pub struct PlayingLiveMidi<'a> {
    pub player: HostObjectHandle,
    pub events: &'a [LiveMidiEvent],
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

impl PlayingAudio<'_> {
    /// Copies whole frames from the current offset, applying gain and loop count.
    /// Returns the number of interleaved samples copied into `output`.
    pub fn write_interleaved(&self, output: &mut [i16]) -> usize {
        let channels = usize::from(self.channels);
        if channels == 0 || self.samples.is_empty() || !self.samples.len().is_multiple_of(channels)
        {
            return 0;
        }
        let start = self.frame.saturating_mul(channels).min(self.samples.len());
        let whole_samples = output.len() / channels * channels;
        let available = if self.remaining_passes == -1 {
            usize::MAX
        } else if self.remaining_passes > 0 {
            self.samples
                .len()
                .saturating_mul(self.remaining_passes as usize)
                .saturating_sub(start)
        } else {
            0
        };
        let count = whole_samples.min(available);
        let gain = self.volume.clamp(0, 100);
        let samples = self.samples[start..]
            .iter()
            .chain(self.samples.iter().cycle());
        for (slot, &sample) in output[..count].iter_mut().zip(samples) {
            *slot = (i32::from(sample) * gain / 100) as i16;
        }
        count
    }
}

pub trait AudioPlaybackExt {
    fn playing_audio(&self, now: u64) -> impl Iterator<Item = PlayingAudio<'_>>;
    fn playing_midi(&self, now: u64) -> impl Iterator<Item = PlayingMidi<'_>>;
    fn playing_mp3(&self, now: u64) -> impl Iterator<Item = PlayingMp3<'_>>;
    fn playing_aac(&self, now: u64) -> impl Iterator<Item = PlayingAac<'_>>;
    fn playing_live_midi(&self, now: u64) -> impl Iterator<Item = PlayingLiveMidi<'_>>;
    fn acknowledge_midi_delivery(&mut self, delivered: impl FnMut(HostObjectHandle) -> u64);
    fn stop_audio(&mut self, now: u64);
}

impl AudioPlaybackExt for SchedulerMachine {
    fn playing_audio(&self, now: u64) -> impl Iterator<Item = PlayingAudio<'_>> {
        self.engine
            .profile
            .player_objects()
            .iter()
            .filter_map(move |&id| {
                let player = self.engine.profile_player(id)?;
                let (position, remaining_passes, active) = player.project(now);
                let clip = player
                    .clip
                    .as_ref()
                    .filter(|_| active)
                    .and_then(MediaClip::pcm_clip)?;
                Some(PlayingAudio {
                    player: self.engine.host_handle(id),
                    sample_rate_hz: clip.rate,
                    channels: clip.channels,
                    samples: &clip.samples,
                    frame: clip.frame_at(position),
                    remaining_passes,
                    volume: if player.muted { 0 } else { player.volume },
                    speed_milli: player.effective_speed_milli(),
                    pitch_milli: player.pitch_milli,
                })
            })
    }
    fn playing_midi(&self, now: u64) -> impl Iterator<Item = PlayingMidi<'_>> {
        self.engine
            .profile
            .player_objects()
            .iter()
            .filter_map(move |&id| {
                let player = self.engine.profile_player(id)?;
                let (position_nanos, remaining_passes, active) = player.project(now);
                let Some(MediaClip::Midi(midi)) = player.clip.as_ref().filter(|_| active) else {
                    return None;
                };
                Some(PlayingMidi {
                    player: self.engine.host_handle(id),
                    smf_bytes: &midi.bytes,
                    content_hash: midi.fnv64,
                    position_nanos,
                    duration_nanos: midi.duration_nanos,
                    remaining_passes,
                    volume: if player.muted { 0 } else { player.volume },
                    speed_milli: player.effective_speed_milli(),
                    pitch_milli: player.pitch_milli,
                    live_events: player
                        .midi_state
                        .as_deref()
                        .map_or(&[], super::midi_device::MidiDeviceState::events),
                })
            })
    }
    fn playing_mp3(&self, now: u64) -> impl Iterator<Item = PlayingMp3<'_>> {
        self.engine
            .profile
            .player_objects()
            .iter()
            .filter_map(move |&id| {
                let player = self.engine.profile_player(id)?;
                let (position_nanos, remaining_passes, active) = player.project(now);
                let Some(MediaClip::Mp3(mp3)) = player.clip.as_ref().filter(|_| active) else {
                    return None;
                };
                Some(PlayingMp3 {
                    player: self.engine.host_handle(id),
                    mp3_bytes: &mp3.bytes,
                    content_hash: mp3.fnv64,
                    sample_rate_hz: mp3.sample_rate_hz,
                    channels: mp3.channels,
                    position_nanos,
                    duration_nanos: mp3.duration_nanos,
                    remaining_passes,
                    volume: if player.muted { 0 } else { player.volume },
                    speed_milli: player.effective_speed_milli(),
                    pitch_milli: player.pitch_milli,
                })
            })
    }
    fn playing_aac(&self, now: u64) -> impl Iterator<Item = PlayingAac<'_>> {
        self.engine
            .profile
            .player_objects()
            .iter()
            .filter_map(move |&id| {
                let player = self.engine.profile_player(id)?;
                let (position_nanos, remaining_passes, active) = player.project(now);
                let Some(MediaClip::Aac(aac)) = player.clip.as_ref().filter(|_| active) else {
                    return None;
                };
                Some(PlayingAac {
                    player: self.engine.host_handle(id),
                    aac_bytes: &aac.bytes,
                    content_hash: aac.fnv64,
                    sample_rate_hz: aac.sample_rate_hz,
                    channels: aac.channels,
                    is_isobmff: aac.is_isobmff,
                    position_nanos,
                    duration_nanos: aac.duration_nanos,
                    remaining_passes,
                    volume: if player.muted { 0 } else { player.volume },
                    speed_milli: player.effective_speed_milli(),
                    pitch_milli: player.pitch_milli,
                })
            })
    }
    fn playing_live_midi(&self, now: u64) -> impl Iterator<Item = PlayingLiveMidi<'_>> {
        self.engine
            .profile
            .player_objects()
            .iter()
            .filter_map(move |&id| {
                let player = self.engine.profile_player(id)?;
                let (_, _, active) = player.project(now);
                if !active || !player.is_midi_device() {
                    return None;
                }
                let midi_state = player.midi_state.as_deref()?;
                Some(PlayingLiveMidi {
                    player: self.engine.host_handle(id),
                    events: midi_state.events(),
                    volume: if player.muted { 0 } else { player.volume },
                    pitch_milli: player.pitch_milli,
                })
            })
    }
    fn acknowledge_midi_delivery(&mut self, mut delivered: impl FnMut(HostObjectHandle) -> u64) {
        for index in 0..self.engine.profile.player_objects().len() {
            let id = self.engine.profile.player_objects()[index];
            let handle = self.engine.host_handle(id);
            if let Some(player) = self.engine.profile_player_mut(id) {
                if let Some(midi) = &mut player.midi_state {
                    midi.acknowledge(delivered(handle));
                }
            }
        }
    }
    fn stop_audio(&mut self, now: u64) {
        for index in 0..self.engine.profile.player_objects().len() {
            let id = self.engine.profile.player_objects()[index];
            if let Some(player) = self.engine.profile_player_mut(id) {
                player.stop(now);
            }
        }
    }
}

pub(crate) fn player_mut<'a>(
    objects: &[ObjectRecord],
    arena: &'a mut MidpObjectArena,
    id: ObjectId,
) -> Result<&'a mut Player, ExecutionError> {
    let slot = player_slot(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    arena
        .player_mut(slot)
        .ok_or(ExecutionError::InvalidHeapState)
}

pub(crate) fn audio_bytes_for_players(
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    player_objects: &[ObjectId],
) -> usize {
    player_objects
        .iter()
        .filter_map(|&id| get(objects, arena, id))
        .filter_map(|player| player.clip.as_ref())
        .map(|clip| clip.audio_bytes())
        .sum()
}

pub(crate) fn audio_bytes(objects: &[ObjectRecord], arena: &MidpObjectArena) -> usize {
    objects
        .iter()
        .filter_map(|object| {
            let (tag, slot) = profile_handle(&object.body)?;
            let player = arena.player(slot)?;
            (tag == TAG_PLAYER)
                .then_some(player)?
                .clip
                .as_ref()
                .map(|clip| clip.audio_bytes())
        })
        .sum()
}

pub(crate) fn active_player(player: &Player) -> bool {
    player.phase == Phase::Started
        || !player.events.pending.is_empty()
        || player.events.source_cleanup.is_some()
}

pub(crate) fn owns_context(objects: &[ObjectRecord], arena: &MidpObjectArena, id: u64) -> bool {
    objects
        .iter()
        .any(|object| match profile_handle(&object.body) {
            Some((TAG_PLAYER, slot)) => arena.player(slot).is_some_and(|player| {
                player.events.active == Some(id)
                    || player
                        .events
                        .source_cleanup
                        .is_some_and(|cleanup| cleanup.context == Some(id))
            }),
            _ => false,
        })
}

pub(crate) fn player_references(player: &Player) -> impl Iterator<Item = ObjectId> + '_ {
    player
        .source
        .into_iter()
        .chain(player.events.source_cleanup.map(|cleanup| cleanup.source))
        .chain(player.events.listeners.iter().copied())
        .chain(
            player
                .events
                .pending
                .iter()
                .map(|delivery| delivery.listener),
        )
}

pub(crate) fn audio_under_pressure_for_players(
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    player_objects: &[ObjectId],
    requested: usize,
) -> bool {
    audio_bytes_for_players(objects, arena, player_objects).saturating_add(requested)
        > MAX_DECODED_AUDIO_BYTES
}
