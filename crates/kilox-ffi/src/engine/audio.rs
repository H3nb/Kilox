// SPDX-License-Identifier: MPL-2.0

use kilox::execution::HostObjectHandle;
use kilox_audio::{MidiVoiceInput, PcmVoiceInput, PlaybackFailure, SoundBank};

use super::KiloxEngine;
use crate::types::FfiError;

impl KiloxEngine {
    /// Loads an in-memory SoundFont SF2 bank for MIDI synthesis.
    pub fn set_sound_bank_bytes(&mut self, sf2_bytes: &[u8]) -> Result<(), FfiError> {
        let bank = SoundBank::from_bytes(sf2_bytes).map_err(FfiError::Audio)?;
        self.set_sound_bank(Some(bank))
    }

    /// Selects or removes a bank without replacing the device renderer.
    /// Existing MIDI keys retrigger. With no bank, MIDI resumes on a later sync.
    pub fn set_sound_bank(&mut self, bank: Option<SoundBank>) -> Result<(), FfiError> {
        self.flush_audio_failures()?;
        self.mixer.set_sound_bank(bank).map_err(FfiError::Audio)
    }

    /// Renders interleaved stereo `i16` PCM audio into `out_interleaved_stereo`.
    ///
    /// Returns the number of stereo frames written (`out_interleaved_stereo.len() / 2`).
    pub fn pull_audio_pcm(&mut self, out_interleaved_stereo: &mut [i16]) -> usize {
        self.renderer
            .render_interleaved_i16(out_interleaved_stereo, 2);
        out_interleaved_stereo.len() / 2
    }

    pub(super) fn flush_audio_failures(&mut self) -> Result<(), FfiError> {
        self.runtime.acknowledge_midi_delivery(|player| {
            self.mixer.delivered_midi_sequence(player.logical_id())
        });
        let pending = std::mem::take(&mut self.paused_audio_failures);
        self.report_audio_failures(&[], pending)?;
        if self.audio_players.is_empty() {
            return Ok(());
        }
        self.report_audio_failures(&[], self.mixer.take_playback_failures())
    }

    fn report_audio_failures(
        &mut self,
        current: &[HostObjectHandle],
        failures: Vec<PlaybackFailure>,
    ) -> Result<(), FfiError> {
        for failure in failures {
            if let Some(&player) = current
                .iter()
                .chain(&self.audio_players)
                .find(|player| player.logical_id() == failure.handle)
            {
                self.runtime
                    .report_audio_playback_failure(player)
                    .map_err(FfiError::PlaybackReport)?;
            }
        }
        Ok(())
    }

    pub(super) fn sync_audio(&mut self) -> Result<bool, FfiError> {
        if self.runtime.session().is_paused() {
            self.report_audio_failures(&[], self.mixer.suspend_voices())?;
            self.audio_players.clear();
            return Ok(false);
        }
        let mut players = Vec::new();
        let pcm: Vec<PcmVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_audio()
            .map(|voice| PcmVoiceInput {
                handle: voice.player.logical_id(),
                sample_rate_hz: voice.sample_rate_hz,
                channels: voice.channels,
                samples: voice.samples,
                frame: voice.frame,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
            })
            .collect();
        let midi: Vec<MidiVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_midi()
            .map(|voice| MidiVoiceInput {
                handle: voice.player.logical_id(),
                smf_bytes: voice.smf_bytes,
                content_hash: voice.content_hash,
                position_nanos: voice.position_nanos,
                duration_nanos: voice.duration_nanos,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
                live_events: voice.live_events,
            })
            .collect();
        let mp3: Vec<kilox_audio::Mp3VoiceInput<'_>> = self
            .runtime
            .session()
            .playing_mp3()
            .map(|voice| {
                players.push(voice.player);
                kilox_audio::Mp3VoiceInput {
                    handle: voice.player.logical_id(),
                    mp3_bytes: voice.mp3_bytes,
                    content_hash: voice.content_hash,
                    sample_rate_hz: voice.sample_rate_hz,
                    channels: voice.channels,
                    position_nanos: voice.position_nanos,
                    duration_nanos: voice.duration_nanos,
                    remaining_passes: voice.remaining_passes,
                    volume: voice.volume,
                    speed_milli: voice.speed_milli,
                    pitch_milli: voice.pitch_milli,
                }
            })
            .collect();
        let aac: Vec<kilox_audio::AacVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_aac()
            .map(|voice| {
                players.push(voice.player);
                kilox_audio::AacVoiceInput {
                    handle: voice.player.logical_id(),
                    aac_bytes: voice.aac_bytes,
                    content_hash: voice.content_hash,
                    sample_rate_hz: voice.sample_rate_hz,
                    channels: voice.channels,
                    is_isobmff: voice.is_isobmff,
                    position_nanos: voice.position_nanos,
                    duration_nanos: voice.duration_nanos,
                    remaining_passes: voice.remaining_passes,
                    volume: voice.volume,
                    speed_milli: voice.speed_milli,
                    pitch_milli: voice.pitch_milli,
                }
            })
            .collect();
        let live_midi: Vec<kilox_audio::LiveMidiVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_live_midi()
            .map(|voice| kilox_audio::LiveMidiVoiceInput {
                handle: voice.player.logical_id(),
                events: voice.events,
                volume: voice.volume,
                pitch_milli: voice.pitch_milli,
            })
            .collect();
        let uncompressed_active = !pcm.is_empty() || !midi.is_empty() || !live_midi.is_empty();
        let failures = self
            .mixer
            .sync_voices_report_failures(&pcm, &midi, &mp3, &aac, &live_midi);
        let compressed_active = if failures.is_empty() {
            !players.is_empty()
        } else {
            self.report_audio_failures(&players, failures)?;
            self.runtime.session().playing_mp3().next().is_some()
                || self.runtime.session().playing_aac().next().is_some()
        };
        self.audio_players = players;
        Ok(uncompressed_active || compressed_active)
    }
}
