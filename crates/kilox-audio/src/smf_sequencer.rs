// SPDX-License-Identifier: MPL-2.0
//! Clean-room Standard MIDI File (SMF) sequencer directly driving `rustysynth::Synthesizer`.
//!
//! Direct synthesizer ownership enables:
//! - Instant O(events) seeking to any song position without rendering discarded audio blocks.
//! - Real-time `MIDIControl` channel messages (`setChannelVolume`, `setProgram`, `shortMidiEvent`)
//!   acting directly on the playing SMF synthesizer.
//! - Sub-block event/loop alignment, SysEx GM/GS/XG Reset & Master Volume handling, clean
//!   controller resets across loops, and natural release-tail decay when non-looping songs end.

use std::sync::Arc;

use kilox_host::LiveMidiEvent;
use rustysynth::Synthesizer;

use crate::live_midi::LiveMidiQueue;
pub(crate) use crate::smf::ParsedSmf;
use crate::smf::{self, EventKind};
use crate::{MidiSynthConfig, SoundBank};

const BLOCK_FRAMES: usize = 64;
/// Matches `rustysynth::Synthesizer`'s default headroom master volume.
const DEFAULT_MASTER_VOLUME: f32 = 0.5;
const MAX_TAIL_NANOS: f64 = 500_000_000.0;
const TAIL_SILENCE_THRESHOLD: f32 = 1e-4;

impl ParsedSmf {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        smf::parse_timed(bytes)
    }
}

fn dispatch_channel_event(
    messages: &mut LiveMidiQueue,
    synth: &mut Synthesizer,
    channel: u8,
    command: u8,
    data1: u8,
    data2: u8,
) {
    let data2 = if command == 0xB0 && data1 == 0x00 {
        match (channel, data2) {
            // GM2/SP-MIDI rhythm bank MSB 0x78 maps to SF2 percussion bank 128 (+0 in rustysynth).
            (9, 0x78) => 0,
            // GM2/SP-MIDI melody bank MSB 0x79 maps to SF2 melody bank 0.
            (ch, 0x79) if ch != 9 => 0,
            _ => data2,
        }
    } else {
        data2
    };
    messages.channels.record(channel, command, data1, data2);
    synth.process_midi_message(
        i32::from(channel),
        i32::from(command),
        i32::from(data1),
        i32::from(data2),
    );
}

fn dispatch_event(messages: &mut LiveMidiQueue, synth: &mut Synthesizer, kind: EventKind) {
    match kind {
        EventKind::Channel {
            channel,
            command,
            data1,
            data2,
        } => dispatch_channel_event(messages, synth, channel, command, data1, data2),
        EventKind::SystemReset => {
            *messages.channels = Default::default();
            synth.reset();
            synth.set_master_volume(DEFAULT_MASTER_VOLUME);
        }
        EventKind::MasterVolume(val14) => {
            let scale = f32::from(val14.min(16_383)) / 16_383.0;
            synth.set_master_volume(DEFAULT_MASTER_VOLUME * scale);
        }
    }
}

pub(crate) struct SmfSequencer {
    pub(crate) synth: Synthesizer,
    smf: Arc<ParsedSmf>,
    sample_rate_hz: u32,
    event_index: usize,
    current_nanos: f64,
    speed: f64,
    looping: bool,
    ended: bool,
    tail_started: bool,
    tail_done: bool,
    tail_nanos: f64,
    pub(crate) live_messages: LiveMidiQueue,
}

impl SmfSequencer {
    pub(crate) fn new(
        smf: Arc<ParsedSmf>,
        bank: &SoundBank,
        sample_rate_hz: u32,
        looping: bool,
        speed: f64,
        midi_config: MidiSynthConfig,
    ) -> Option<Self> {
        let settings = midi_config.to_synthesizer_settings(sample_rate_hz);
        let synth = Synthesizer::new(&bank.font, &settings).ok()?;
        Some(Self {
            synth,
            smf,
            sample_rate_hz,
            event_index: 0,
            current_nanos: 0.0,
            speed: speed.clamp(0.25, 4.0),
            looping,
            ended: false,
            tail_started: false,
            tail_done: false,
            tail_nanos: 0.0,
            live_messages: LiveMidiQueue::default(),
        })
    }

    pub(crate) fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.25, 4.0);
    }

    pub(crate) fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
        if looping && self.ended {
            self.restart();
        }
    }

    pub(crate) fn end_of_sequence(&self) -> bool {
        self.ended
    }

    /// Releases any held notes when the final non-looping pass ends so release/reverb tails
    /// decay naturally instead of being hard-cut.
    pub(crate) fn begin_tail(&mut self) {
        if !self.tail_started {
            self.live_messages.channels.release();
            self.synth.note_off_all(false);
            self.tail_started = true;
            self.tail_done = false;
            self.tail_nanos = 0.0;
        }
    }

    pub(crate) fn tail_finished(&self) -> bool {
        self.tail_done
    }

    /// Instant O(events) seek to `target_nanos`, replaying only non-note control/program/SysEx
    /// state without rendering discarded audio blocks.
    pub(crate) fn seek_nanos(&mut self, target_nanos: u64) {
        *self.live_messages.channels = Default::default();
        self.synth.reset();
        self.synth.set_master_volume(DEFAULT_MASTER_VOLUME);
        self.event_index = 0;
        self.ended = false;
        self.tail_started = false;
        self.tail_done = false;
        self.tail_nanos = 0.0;
        let clamped = target_nanos.min(self.smf.duration_nanos);
        while self.event_index < self.smf.events.len() {
            let ev = self.smf.events[self.event_index];
            if ev.time_nanos >= clamped {
                break;
            }
            match ev.kind {
                EventKind::Channel {
                    command: 0xB0 | 0xC0 | 0xE0,
                    ..
                }
                | EventKind::SystemReset
                | EventKind::MasterVolume(_) => {
                    dispatch_event(&mut self.live_messages, &mut self.synth, ev.kind)
                }
                EventKind::Channel { .. } => {}
            }
            self.event_index += 1;
        }
        self.current_nanos = clamped as f64;
    }

    pub(crate) fn restart(&mut self) {
        self.restart_with_overshoot(0.0);
    }

    fn restart_with_overshoot(&mut self, overshoot_nanos: f64) {
        *self.live_messages.channels = Default::default();
        self.synth.reset();
        self.synth.set_master_volume(DEFAULT_MASTER_VOLUME);
        self.event_index = 0;
        let duration = self.smf.duration_nanos as f64;
        self.current_nanos = if overshoot_nanos > 0.0 && duration > 0.0 {
            overshoot_nanos.rem_euclid(duration)
        } else {
            0.0
        };
        self.ended = false;
        self.tail_started = false;
        self.tail_done = false;
        self.tail_nanos = 0.0;
    }

    /// Queues real-time `MIDIControl` messages targeting this SMF synthesizer.
    pub(crate) fn push_live_events(&mut self, events: &[LiveMidiEvent]) {
        self.live_messages.enqueue(events);
    }

    pub(crate) fn deliver_live_events(&mut self) {
        self.live_messages.deliver(&mut self.synth, false);
    }

    pub(crate) fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let total = left.len().min(right.len());
        let nanos_per_frame = 1_000_000_000.0 / f64::from(self.sample_rate_hz);
        let nanos_per_frame_eff = nanos_per_frame * self.speed;
        let duration_f64 = self.smf.duration_nanos as f64;
        let mut offset = 0usize;

        while offset < total {
            let max_block = (total - offset).min(BLOCK_FRAMES);

            if !self.ended {
                while self.event_index < self.smf.events.len() {
                    let ev = self.smf.events[self.event_index];
                    if (ev.time_nanos as f64) > self.current_nanos {
                        break;
                    }
                    dispatch_event(&mut self.live_messages, &mut self.synth, ev.kind);
                    self.event_index += 1;
                }
            }

            let step = if self.ended {
                max_block
            } else {
                let next_target = self
                    .smf
                    .events
                    .get(self.event_index)
                    .map_or(duration_f64, |ev| (ev.time_nanos as f64).min(duration_f64));
                let delta = next_target - self.current_nanos;
                if delta <= 0.0 {
                    1
                } else {
                    let frames = (delta / nanos_per_frame_eff).ceil();
                    if frames >= max_block as f64 {
                        max_block
                    } else {
                        (frames as usize).clamp(1, max_block)
                    }
                }
            };

            let out_l = &mut left[offset..offset + step];
            let out_r = &mut right[offset..offset + step];
            self.synth.render(out_l, out_r);

            if !self.ended {
                self.current_nanos += (step as f64) * nanos_per_frame_eff;
                if self.event_index >= self.smf.events.len() && self.current_nanos >= duration_f64 {
                    if self.looping {
                        let overshoot = self.current_nanos - duration_f64;
                        self.restart_with_overshoot(overshoot);
                    } else {
                        self.ended = true;
                    }
                }
            } else if self.tail_started && !self.tail_done {
                self.tail_nanos += (step as f64) * nanos_per_frame;
                let peak = out_l
                    .iter()
                    .chain(out_r.iter())
                    .fold(0.0f32, |acc, s| acc.max(s.abs()));
                if peak < TAIL_SILENCE_THRESHOLD || self.tail_nanos >= MAX_TAIL_NANOS {
                    self.tail_done = true;
                }
            }

            offset += step;
        }
    }
}

#[cfg(test)]
mod tests;
