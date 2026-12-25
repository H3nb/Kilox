// SPDX-License-Identifier: MPL-2.0

use std::sync::{Arc, Mutex};

use crate::live_midi::ActiveLiveMidi;
use crate::{
    AacVoiceInput, LiveMidiVoiceInput, MidiSynthConfig, MidiVoiceInput, Mp3VoiceInput,
    PcmVoiceInput, PlaybackFailure, SoundBank,
};

use super::dsp::{lock_unpoisoned, GainRamp, LowPass1Pole};
use super::streams::StreamBatch;
use super::voices::{ActiveMidi, ActivePcm, MidiFingerprint, PcmFingerprint};
use super::{BufferedStreams, MixerState};

pub(crate) struct SyncBatch<'a> {
    pub(crate) pcm: &'a [PcmVoiceInput<'a>],
    pub(crate) midi: &'a [MidiVoiceInput<'a>],
    pub(crate) mp3: &'a [Mp3VoiceInput<'a>],
    pub(crate) aac: &'a [AacVoiceInput<'a>],
    pub(crate) live_midi: &'a [LiveMidiVoiceInput<'a>],
    pub(crate) suspend_live_midi: bool,
    pub(crate) buffered: Option<&'a Mutex<BufferedStreams>>,
}

pub(crate) fn delivered_midi_sequence(state: &Mutex<MixerState>, handle: u64) -> u64 {
    let guard = lock_unpoisoned(state);
    guard
        .live_midi
        .iter()
        .find(|voice| voice.handle == handle)
        .map(|voice| voice.messages.delivered_seq)
        .or_else(|| {
            guard
                .midi
                .iter()
                .chain(&guard.paused_midi)
                .find(|voice| voice.handle == handle)
                .map(|voice| voice.sequencer.live_messages.delivered_seq)
        })
        .unwrap_or(0)
}

pub(crate) fn take_playback_failures(state: &Mutex<MixerState>) -> Vec<PlaybackFailure> {
    lock_unpoisoned(state).streams.take_failures()
}

pub(crate) fn set_midi_config(state: &Mutex<MixerState>, config: MidiSynthConfig) {
    lock_unpoisoned(state).midi_config = config;
}

// Detach and capture final delivery at the same mixer boundary. A device
// pull between the previous host sync and removal may have consumed messages.
pub(crate) fn remove_bank(state: &Mutex<MixerState>) -> Vec<(u64, u64)> {
    let mut g = lock_unpoisoned(state);
    let midi = std::mem::take(&mut g.midi);
    let paused = std::mem::take(&mut g.paused_midi);
    let live = std::mem::take(&mut g.live_midi);
    drop(g);
    midi.iter()
        .chain(&paused)
        .map(|v| (v.handle, v.sequencer.live_messages.delivered_seq))
        .chain(live.iter().map(|v| (v.handle, v.messages.delivered_seq)))
        .collect()
}

// The caller owns &mut AudioMixer. Renderers may move playback forward
// during preparation, but cannot change the number of staged instruments.
pub(crate) fn replace_bank(
    state: &Mutex<MixerState>,
    bank: &SoundBank,
) -> Result<(), crate::AudioError> {
    let (count, settings) = {
        let g = lock_unpoisoned(state);
        (
            g.midi.len() + g.paused_midi.len() + g.live_midi.len(),
            g.midi_config
                .to_synthesizer_settings(g.output_sample_rate_hz.clamp(16_000, 192_000)),
        )
    };
    let mut prepared = (0..count)
        .map(|_| {
            rustysynth::Synthesizer::new(&bank.font, &settings)
                .map_err(crate::AudioError::Synthesizer)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut guard = lock_unpoisoned(state);
    let MixerState {
        midi,
        paused_midi,
        live_midi,
        ..
    } = &mut *guard;
    let files = midi.iter_mut().chain(paused_midi).map(|v| {
        (
            &mut v.sequencer.synth,
            &v.sequencer.live_messages,
            &mut v.source,
        )
    });
    let live = live_midi
        .iter_mut()
        .map(|v| (&mut v.synth, &v.messages, &mut v.source));
    for ((old, messages, phase), new) in files.chain(live).zip(&mut prepared) {
        new.set_master_volume(old.get_master_volume());
        messages.channels.restore(new);
        std::mem::swap(old, new);
        *phase = Default::default();
    }
    drop(guard);
    Ok(())
}

pub(crate) fn reset_voices(state: &Mutex<MixerState>, buffered: Option<&Mutex<BufferedStreams>>) {
    let mut producer = buffered.map(lock_unpoisoned);
    if let Some(producer) = &mut producer {
        producer.reset();
    }
    let mut guard = lock_unpoisoned(state);
    guard.pcm.clear();
    guard.midi.clear();
    guard.paused_midi.clear();
    guard.live_midi.clear();
    guard.live_midi_suspended = false;
    let _ = guard.streams.clear();
    guard.buffered_streams.clear();
}

pub(crate) fn sync_voices(
    state: &Arc<Mutex<MixerState>>,
    output_rate_hz: u32,
    bank: Option<&SoundBank>,
    batch: SyncBatch<'_>,
) -> Vec<PlaybackFailure> {
    let SyncBatch {
        pcm: pcm_inputs,
        midi: midi_inputs,
        mp3: mp3_inputs,
        aac: aac_inputs,
        live_midi: live_midi_inputs,
        suspend_live_midi,
        buffered,
    } = batch;
    // Compressed parsing, seeks and refill work happen before taking the
    // mixer lock when the frontend is driving a device callback.
    // Serialize buffered updates until their PCM handles have been published.
    let mut producer = buffered.map(lock_unpoisoned);
    let (buffered_pcm, mut buffered_failures) = if let Some(producer) = &mut producer {
        producer.prepare(mp3_inputs, aac_inputs)
    } else {
        (Vec::new(), Vec::new())
    };
    let (mp3_inputs, aac_inputs) = if buffered.is_some() {
        (&[][..], &[][..])
    } else {
        (mp3_inputs, aac_inputs)
    };
    if pcm_inputs.is_empty()
        && midi_inputs.is_empty()
        && mp3_inputs.is_empty()
        && aac_inputs.is_empty()
        && live_midi_inputs.is_empty()
    {
        let (old_pcm, old_live, old_buffered, evicted_midi) = {
            let mut guard = lock_unpoisoned(state);
            let old_pcm = std::mem::take(&mut guard.pcm);
            buffered_failures.extend(guard.streams.clear());
            let old_buffered = std::mem::replace(&mut guard.buffered_streams, buffered_pcm);
            guard.live_midi_suspended = suspend_live_midi;
            let old_live = if !suspend_live_midi {
                std::mem::take(&mut guard.live_midi)
            } else {
                Vec::new()
            };
            let active_midi = std::mem::take(&mut guard.midi);
            let mut evicted = Vec::new();
            for voice in active_midi {
                if let Some(old) = guard.park_midi(voice) {
                    evicted.push(old);
                }
            }
            (old_pcm, old_live, old_buffered, evicted)
        };
        drop((old_pcm, old_live, old_buffered, evicted_midi));
        return buffered_failures;
    }

    let pcm_fingerprints: Vec<PcmFingerprint> = pcm_inputs.iter().map(PcmFingerprint::of).collect();
    let midi_fingerprints: Vec<MidiFingerprint> =
        midi_inputs.iter().map(MidiFingerprint::of).collect();
    let streams = StreamBatch::new(mp3_inputs, aac_inputs);

    // Identify brand-new voices (and paused MIDI voices needing a seek) so parsing,
    // synth construction, and O(events) seeking all run off-lock.
    let (
        new_pcm_indices,
        new_midi_indices,
        mut paused_to_seek,
        new_streams,
        new_live_indices,
        midi_config,
    ) = {
        let mut guard = lock_unpoisoned(state);
        let new_pcm: Vec<usize> = pcm_inputs
            .iter()
            .zip(&pcm_fingerprints)
            .enumerate()
            .filter_map(|(idx, (v, &fp))| {
                (!guard
                    .pcm
                    .iter()
                    .any(|active| active.handle == v.handle && active.fingerprint == fp))
                .then_some(idx)
            })
            .collect();
        let mut new_midi = Vec::new();
        let mut to_seek = Vec::new();
        for (idx, (v, &fp)) in midi_inputs.iter().zip(&midi_fingerprints).enumerate() {
            let in_active = guard
                .midi
                .iter()
                .any(|active| active.handle == v.handle && active.fingerprint == fp);
            if in_active {
                continue;
            }
            if let Some(pos) = guard
                .paused_midi
                .iter()
                .position(|paused| paused.handle == v.handle && paused.fingerprint == fp)
            {
                if !guard.paused_midi[pos].can_resume_from_pause(v) {
                    let voice = guard.paused_midi.remove(pos);
                    to_seek.push((voice, v.position_nanos));
                }
            } else {
                new_midi.push(idx);
            }
        }
        let new_live: Vec<usize> = live_midi_inputs
            .iter()
            .enumerate()
            .filter_map(|(idx, v)| {
                (!guard
                    .live_midi
                    .iter()
                    .any(|active| active.handle == v.handle))
                .then_some(idx)
            })
            .collect();
        (
            new_pcm,
            new_midi,
            to_seek,
            guard.streams.missing(&streams),
            new_live,
            guard.midi_config,
        )
    };

    let mut prepared_pcm = Vec::with_capacity(new_pcm_indices.len());
    for idx in new_pcm_indices {
        let voice = &pcm_inputs[idx];
        prepared_pcm.push(ActivePcm {
            handle: voice.handle,
            fingerprint: pcm_fingerprints[idx],
            samples: Arc::from(voice.samples),
            cursor_fp: voice.frame as f64,
            last_vm_frame: voice.frame,
            last_vm_remaining: voice.remaining_passes,
            remaining_passes: voice.remaining_passes,
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            speed_milli: if voice.speed_milli == 0 {
                100_000
            } else {
                voice.speed_milli
            },
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
            lpf: LowPass1Pole::for_rates(voice.sample_rate_hz, output_rate_hz),
            finished: false,
        });
    }

    let mut prepared_midi = Vec::with_capacity(new_midi_indices.len() + paused_to_seek.len());
    for (mut resumed, pos_nanos) in paused_to_seek.drain(..) {
        resumed.seek(pos_nanos);
        resumed.finished = false;
        prepared_midi.push(resumed);
    }
    let mut prepared_live = Vec::with_capacity(new_live_indices.len());
    if let Some(bank) = bank {
        for idx in new_midi_indices {
            if let Some(active) = ActiveMidi::new(
                &midi_inputs[idx],
                midi_fingerprints[idx],
                bank,
                output_rate_hz,
                midi_config,
            ) {
                prepared_midi.push(active);
            }
        }
        for idx in new_live_indices {
            if let Some(active) =
                ActiveLiveMidi::new(&live_midi_inputs[idx], bank, output_rate_hz, midi_config)
            {
                prepared_live.push(active);
            }
        }
    }

    let prepared_streams = new_streams.prepare();

    let mut retired_pcm = Vec::new();
    let mut retired_midi = Vec::new();
    let mut retired_live = Vec::new();
    let old_buffered;
    {
        let mut guard = lock_unpoisoned(state);
        let prev_pcm = std::mem::take(&mut guard.pcm);
        for active in prev_pcm {
            if pcm_inputs
                .iter()
                .zip(&pcm_fingerprints)
                .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint)
            {
                guard.pcm.push(active);
            } else {
                retired_pcm.push(active);
            }
        }
        for active in &mut guard.pcm {
            if let Some(v) = pcm_inputs.iter().find(|v| v.handle == active.handle) {
                active.update_from(v);
            }
        }
        for item in prepared_pcm {
            if !guard.pcm.iter().any(|a| a.handle == item.handle) {
                guard.pcm.push(item);
            } else {
                retired_pcm.push(item);
            }
        }

        // Park removed MIDI voices instead of destroying them so pause/resume is instant.
        let existing_midi = std::mem::take(&mut guard.midi);
        for active in existing_midi {
            let still_active = midi_inputs
                .iter()
                .zip(&midi_fingerprints)
                .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint);
            if still_active {
                guard.midi.push(active);
            } else if let Some(evicted) = guard.park_midi(active) {
                retired_midi.push(evicted);
            }
        }
        // Restore any matching paused MIDI voices (instant resume; seeks already ran off-lock).
        for (v, &fp) in midi_inputs.iter().zip(&midi_fingerprints) {
            if guard.midi.iter().any(|a| a.handle == v.handle) {
                continue;
            }
            if let Some(pos) = guard
                .paused_midi
                .iter()
                .position(|p| p.handle == v.handle && p.fingerprint == fp)
            {
                let mut resumed = guard.paused_midi.remove(pos);
                if !resumed.can_resume_from_pause(v) {
                    resumed.seek(v.position_nanos);
                    resumed.finished = false;
                }
                guard.midi.push(resumed);
            }
        }
        for item in prepared_midi {
            let prev_paused = std::mem::take(&mut guard.paused_midi);
            for p in prev_paused {
                if p.handle == item.handle && p.fingerprint == item.fingerprint {
                    retired_midi.push(p);
                } else {
                    guard.paused_midi.push(p);
                }
            }
            if let Some(slot) = guard.midi.iter_mut().find(|a| a.handle == item.handle) {
                retired_midi.push(std::mem::replace(slot, item));
            } else {
                guard.midi.push(item);
            }
        }
        for active in &mut guard.midi {
            if let Some(v) = midi_inputs.iter().find(|v| v.handle == active.handle) {
                active.update_metadata(v);
            }
        }

        buffered_failures.extend(guard.streams.sync(&streams, prepared_streams));
        old_buffered = std::mem::replace(&mut guard.buffered_streams, buffered_pcm);

        guard.live_midi_suspended = false;
        let prev_live = std::mem::take(&mut guard.live_midi);
        for active in prev_live {
            if live_midi_inputs.iter().any(|v| v.handle == active.handle) {
                guard.live_midi.push(active);
            } else {
                retired_live.push(active);
            }
        }
        for active in &mut guard.live_midi {
            if let Some(v) = live_midi_inputs.iter().find(|v| v.handle == active.handle) {
                active.update_from(v);
            }
        }
        for item in prepared_live {
            if !guard.live_midi.iter().any(|a| a.handle == item.handle) {
                guard.live_midi.push(item);
            } else {
                retired_live.push(item);
            }
        }
    }
    drop((retired_pcm, retired_midi, retired_live, old_buffered));
    buffered_failures
}
