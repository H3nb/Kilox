// SPDX-License-Identifier: MPL-2.0
//! Real-time `MIDIControl` / `device://midi` SF2 synthesizer voice management.

use std::collections::VecDeque;

use kilox_host::MAX_LIVE_MIDI_BACKLOG;
use rustysynth::Synthesizer;

use crate::mixer::GainRamp;
use crate::{LiveMidiEvent, LiveMidiVoiceInput, MidiSynthConfig, SoundBank};

const MAX_MESSAGES_PER_RENDER: usize = 256;

#[derive(Default)]
pub(crate) struct LiveMidiQueue {
    pub(crate) channels: Box<crate::midi_state::Channels>,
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

    pub(crate) fn deliver(&mut self, synth: &mut Synthesizer, standalone: bool) -> bool {
        let mut reset = false;
        let count = self.pending.len().min(MAX_MESSAGES_PER_RENDER);
        for event in self.pending.drain(..count) {
            if event.is_stream_reset() {
                if standalone {
                    *self.channels = Default::default();
                    synth.reset();
                    reset = true;
                } else {
                    self.channels.release();
                    synth.note_off_all(true);
                    for channel in 0..16 {
                        synth.process_midi_message(channel, 0xB0, 64, 0);
                    }
                }
            } else {
                self.channels
                    .record(event.channel, event.command, event.data1, event.data2);
                synth.process_midi_message(
                    i32::from(event.channel),
                    i32::from(event.command),
                    i32::from(event.data1),
                    i32::from(event.data2),
                );
            }
            self.delivered_seq = event.seq;
        }
        reset
    }
}

pub(crate) struct ActiveLiveMidi {
    pub(crate) handle: u64,
    pub(crate) synth: Synthesizer,
    synth_sample_rate: u32,
    pub(crate) messages: LiveMidiQueue,
    gain: GainRamp,
    pitch_milli: i32,
    pub(crate) source: SourcePhase,
}

impl ActiveLiveMidi {
    pub(crate) fn new(
        voice: &LiveMidiVoiceInput<'_>,
        bank: &SoundBank,
        output_rate_hz: u32,
        midi_config: MidiSynthConfig,
    ) -> Option<Self> {
        let synth_rate = output_rate_hz.clamp(16_000, 192_000);
        let settings = midi_config.to_synthesizer_settings(synth_rate);
        let synth = Synthesizer::new(&bank.font, &settings).ok()?;
        let mut active = Self {
            handle: voice.handle,
            synth,
            synth_sample_rate: synth_rate,
            messages: LiveMidiQueue::default(),
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
            source: SourcePhase::default(),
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

    pub(crate) fn begin_pull(&mut self) {
        if self.messages.deliver(&mut self.synth, true) {
            self.source = SourcePhase::default();
        }
    }

    pub(crate) fn mix_into(
        &mut self,
        output_rate_hz: u32,
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) {
        let ratio = (f64::from(self.synth_sample_rate) / f64::from(output_rate_hz))
            * crate::mixer::pitch_ratio(self.pitch_milli);
        self.source.mix(
            ratio,
            GainRamp::step_for_rate(output_rate_hz),
            &mut self.gain,
            out_left,
            out_right,
            |left, right| self.synth.render(left, right),
        );
    }
}

fn advance_source(
    render: &mut impl FnMut(&mut [f32], &mut [f32]),
    left: &mut [f32; 128],
    right: &mut [f32; 128],
    mut frames: usize,
) -> [f32; 2] {
    while frames > left.len() {
        render(left, right);
        frames -= left.len();
    }
    render(&mut left[..frames], &mut right[..frames]);
    [left[frames - 1], right[frames - 1]]
}

/// Source cursor relative to the current whole sample, with at most one
/// sample of lookahead. Neither rounding nor speculative rendering depends
/// on how many output frames the caller requests at once.
#[derive(Default)]
pub(crate) struct SourcePhase {
    position: f64,
    current: Option<[f32; 2]>,
    next: Option<[f32; 2]>,
}

impl SourcePhase {
    pub(crate) fn mix(
        &mut self,
        ratio: f64,
        slew: f32,
        gain: &mut GainRamp,
        out_left: &mut [f32],
        out_right: &mut [f32],
        mut render: impl FnMut(&mut [f32], &mut [f32]),
    ) {
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let mut output = out_left.iter_mut().zip(out_right);
        if ratio == 1.0 && self.position.fract() == 0.0 {
            // Consume any retained sample first. The synth and the cursor then
            // point at the same next source frame, so unity can render in bulk.
            if let Some((l, r)) = output.next() {
                let sample = self.next(ratio, |frames| {
                    advance_source(&mut render, &mut left, &mut right, frames)
                });
                let gain = gain.next(slew);
                *l += sample[0] * gain;
                *r += sample[1] * gain;
            }
            while output.len() > 0 {
                let count = output.len().min(left.len());
                render(&mut left[..count], &mut right[..count]);
                for ((l, r), (&src_l, &src_r)) in output
                    .by_ref()
                    .take(count)
                    .zip(left[..count].iter().zip(&right[..count]))
                {
                    let gain = gain.next(slew);
                    *l += src_l * gain;
                    *r += src_r * gain;
                }
                self.current = Some([left[count - 1], right[count - 1]]);
            }
        } else {
            for (l, r) in output {
                let sample = self.next(ratio, |frames| {
                    advance_source(&mut render, &mut left, &mut right, frames)
                });
                let gain = gain.next(slew);
                *l += sample[0] * gain;
                *r += sample[1] * gain;
            }
        }
    }
    fn next(&mut self, ratio: f64, mut advance: impl FnMut(usize) -> [f32; 2]) -> [f32; 2] {
        let mut whole = self.position as usize;
        self.position -= whole as f64;
        if whole != 0 {
            if let Some(next) = self.next.take() {
                self.current = Some(next);
                whole -= 1;
            }
            if whole != 0 {
                self.current = Some(advance(whole));
            }
        }
        let current = *self.current.get_or_insert_with(|| advance(1));
        let fraction = self.position as f32;
        self.position += ratio;
        if fraction == 0.0 {
            current
        } else {
            let next = *self.next.get_or_insert_with(|| advance(1));
            [
                current[0] + (next[0] - current[0]) * fraction,
                current[1] + (next[1] - current[1]) * fraction,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_cursor_retains_neighbors_and_matches_absolute_source_position() {
        let mut cursor = SourcePhase::default();
        let mut source = 0;
        let mut position = 0.0_f64;
        for (count, ratio) in [
            (512, 0.75),
            (513, 1.375),
            (257, 1.0),
            (8192, 1.2),
            (8192, 0.7),
        ] {
            for _ in 0..count {
                let [left, right] = cursor.next(ratio, |frames| {
                    source += frames;
                    [(source - 1) as f32, -((source - 1) as f32)]
                });
                assert!((f64::from(left) - position).abs() < 0.002);
                assert_eq!(right, -left);
                position += ratio;
            }
        }
        assert_eq!(source, (position - 0.7).ceil() as usize + 1);
    }

    #[test]
    fn rate_changes_and_reset_do_not_replay_a_cached_sample() {
        let bank =
            SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
                .unwrap();
        let events = [LiveMidiEvent {
            seq: 1,
            channel: 0,
            command: 0x90,
            data1: 60,
            data2: 110,
        }];
        let input = LiveMidiVoiceInput {
            handle: 1,
            events: &events,
            volume: 100,
            pitch_milli: 7000,
        };
        let cfg = MidiSynthConfig::default();
        let mut whole = ActiveLiveMidi::new(&input, &bank, 48_000, cfg).unwrap();
        let mut split = ActiveLiveMidi::new(&input, &bank, 48_000, cfg).unwrap();
        let reset = [
            LiveMidiEvent::stream_reset(2),
            LiveMidiEvent {
                seq: 3,
                ..events[0]
            },
        ];
        for (rate, count, pitch, events) in [
            (48_000, 731, 7000, events.as_slice()),
            (47_000, 509, 0, &[]),
            (48_000, 1833, 0, &[]),
            (48_000, 301, -4000, &[]),
            (48_000, 1001, 0, reset.as_slice()),
        ] {
            let input = LiveMidiVoiceInput {
                pitch_milli: pitch,
                events,
                ..input
            };
            whole.update_from(&input);
            split.update_from(&input);
            let (mut a, mut b) = (vec![0.0; count], vec![0.0; count]);
            let (mut c, mut d) = (vec![0.0; count], vec![0.0; count]);
            whole.begin_pull();
            whole.mix_into(rate, &mut a, &mut b);
            split.mix_into(rate, &mut [], &mut []);
            for (l, r) in c.chunks_mut(23).zip(d.chunks_mut(23)) {
                split.begin_pull();
                split.mix_into(rate, l, r);
            }
            assert_eq!(a, c);
            assert_eq!(b, d);
        }
        let mut fresh = ActiveLiveMidi::new(
            &LiveMidiVoiceInput {
                pitch_milli: 0,
                events: &reset,
                ..input
            },
            &bank,
            48_000,
            cfg,
        )
        .unwrap();
        let mut reset_voice = ActiveLiveMidi::new(&input, &bank, 48_000, cfg).unwrap();
        reset_voice.begin_pull();
        reset_voice.mix_into(48_000, &mut [0.0; 73], &mut [0.0; 73]);
        reset_voice.update_from(&LiveMidiVoiceInput {
            pitch_milli: 0,
            events: &reset,
            ..input
        });
        let mut a = [0.0; 200];
        let mut b = [0.0; 200];
        reset_voice.begin_pull();
        fresh.begin_pull();
        reset_voice.mix_into(48_000, &mut a, &mut [0.0; 200]);
        fresh.mix_into(48_000, &mut b, &mut [0.0; 200]);
        assert_eq!(a, b);
    }
}
