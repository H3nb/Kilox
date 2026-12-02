// SPDX-License-Identifier: GPL-3.0-only
//! Real-time `MIDIControl` / `device://midi` SF2 synthesizer voice management.

use std::collections::VecDeque;

use kilox_host::MAX_LIVE_MIDI_BACKLOG;
use rustysynth::{Synthesizer, SynthesizerSettings};

use crate::mixer::GainRamp;
use crate::{LiveMidiEvent, LiveMidiVoiceInput, SoundBank};

const MAX_MESSAGES_PER_RENDER: usize = 256;

#[derive(Default)]
pub(crate) struct LiveMidiQueue {
    last_seq: u64,
    pub(crate) delivered_seq: u64,
    pending: VecDeque<LiveMidiEvent>,
}

impl LiveMidiQueue {
    pub(crate) fn enqueue(&mut self, events: &[LiveMidiEvent]) {
        if events
            .first()
            .is_some_and(|event| event.is_stream_reset() && event.seq > self.last_seq)
        {
            self.pending.clear();
        }
        let first = events.partition_point(|event| event.seq <= self.last_seq);
        // Allow the VM's full backlog and one playback boundary to be staged at once.
        let remaining = MAX_LIVE_MIDI_BACKLOG + 1 - self.pending.len();
        let count = (events.len() - first).min(remaining);
        if count > 0 {
            let new = &events[first..first + count];
            self.pending.extend(new.iter().copied());
            self.last_seq = new[count - 1].seq;
        }
    }

    pub(crate) fn deliver(&mut self, synth: &mut Synthesizer, standalone: bool) {
        let count = self.pending.len().min(MAX_MESSAGES_PER_RENDER);
        for event in self.pending.drain(..count) {
            if event.is_stream_reset() {
                if standalone {
                    synth.reset();
                } else {
                    synth.note_off_all(true);
                    for channel in 0..16 {
                        synth.process_midi_message(channel, 0xB0, 64, 0);
                    }
                }
            } else {
                synth.process_midi_message(
                    i32::from(event.channel),
                    i32::from(event.command),
                    i32::from(event.data1),
                    i32::from(event.data2),
                );
            }
            self.delivered_seq = event.seq;
        }
    }
}

pub(crate) struct ActiveLiveMidi {
    pub(crate) handle: u64,
    synth: Synthesizer,
    synth_sample_rate: u32,
    pub(crate) messages: LiveMidiQueue,
    gain: GainRamp,
    pitch_milli: i32,
}

impl ActiveLiveMidi {
    pub(crate) fn new(
        voice: &LiveMidiVoiceInput<'_>,
        bank: &SoundBank,
        output_rate_hz: u32,
    ) -> Option<Self> {
        let synth_rate = output_rate_hz.clamp(16_000, 192_000);
        let settings = SynthesizerSettings::new(synth_rate as i32);
        let synth = Synthesizer::new(&bank.font, &settings).ok()?;
        let mut active = Self {
            handle: voice.handle,
            synth,
            synth_sample_rate: synth_rate,
            messages: LiveMidiQueue::default(),
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
        };
        active.update_from(voice);
        Some(active)
    }

    pub(crate) fn update_from(&mut self, voice: &LiveMidiVoiceInput<'_>) {
        self.gain
            .set_target(voice.volume.clamp(0, 100) as f32 / 100.0);
        self.pitch_milli = voice.pitch_milli.clamp(-12_000, 12_000);
        self.messages.enqueue(voice.events);
    }

    pub(crate) fn mix_into(
        &mut self,
        output_rate_hz: u32,
        scratch_left: &mut Vec<f32>,
        scratch_right: &mut Vec<f32>,
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) {
        self.messages.deliver(&mut self.synth, true);
        let out_frames = out_left.len();
        let slew = GainRamp::step_for_rate(output_rate_hz);
        let pitch_factor = if self.pitch_milli == 0 {
            1.0
        } else {
            2.0_f64.powf(f64::from(self.pitch_milli) / 12_000.0)
        };
        if self.synth_sample_rate == output_rate_hz && self.pitch_milli == 0 {
            if scratch_left.len() < out_frames {
                scratch_left.resize(out_frames, 0.0);
                scratch_right.resize(out_frames, 0.0);
            }
            let sl = &mut scratch_left[..out_frames];
            let sr = &mut scratch_right[..out_frames];
            self.synth.render(sl, sr);
            for ((dl, dr), (&l, &r)) in out_left
                .iter_mut()
                .zip(out_right.iter_mut())
                .zip(sl.iter().zip(sr.iter()))
            {
                let g = self.gain.next(slew);
                if g > 0.0 {
                    *dl += l * g;
                    *dr += r * g;
                }
            }
        } else {
            let ratio =
                (f64::from(self.synth_sample_rate) / f64::from(output_rate_hz)) * pitch_factor;
            let synth_frames = ((out_frames as f64) * ratio).ceil().max(1.0) as usize;
            if scratch_left.len() < synth_frames {
                scratch_left.resize(synth_frames, 0.0);
                scratch_right.resize(synth_frames, 0.0);
            }
            let sl = &mut scratch_left[..synth_frames];
            let sr = &mut scratch_right[..synth_frames];
            self.synth.render(sl, sr);
            for frame in 0..out_frames {
                let g = self.gain.next(slew);
                if g > 0.0 {
                    let pos = (frame as f64) * ratio;
                    let idx0 = (pos.floor() as usize).min(synth_frames - 1);
                    let idx1 = (idx0 + 1).min(synth_frames - 1);
                    let frac = (pos - idx0 as f64) as f32;
                    let l = sl[idx0] + (sl[idx1] - sl[idx0]) * frac;
                    let r = sr[idx0] + (sr[idx1] - sr[idx0]) * frac;
                    out_left[frame] += l * g;
                    out_right[frame] += r * g;
                }
            }
        }
    }
}
