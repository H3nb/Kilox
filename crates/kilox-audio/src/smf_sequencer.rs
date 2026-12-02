// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Standard MIDI File (SMF) sequencer directly driving `rustysynth::Synthesizer`.
//!
//! Direct synthesizer ownership enables:
//! - Instant O(events) seeking to any song position without rendering discarded audio blocks.
//! - Real-time `MIDIControl` channel messages (`setChannelVolume`, `setProgram`, `shortMidiEvent`)
//!   acting directly on the playing SMF synthesizer.

use std::sync::Arc;

use kilox_host::LiveMidiEvent;
use rustysynth::{Synthesizer, SynthesizerSettings};

use crate::SoundBank;

const MAX_TRACKS: usize = 128;
const MAX_TEMPO_EVENTS: usize = 4_096;
const MAX_SMF_EVENTS: usize = 262_144;
const MAX_PENDING_LIVE: usize = 256;
const DEFAULT_TEMPO_MICROS: u64 = 500_000;
const MIN_DURATION_NANOS: u64 = 1_000_000;
const BLOCK_FRAMES: usize = 64;

#[derive(Clone, Copy)]
enum Division {
    Tpqn(u16),
    Smpte { fps: u16, subticks: u16 },
}

#[derive(Clone, Copy)]
struct RawEvent {
    tick: u64,
    order: u32,
    channel: u8,
    command: u8,
    data1: u8,
    data2: u8,
}

#[derive(Clone, Copy)]
struct TimedEvent {
    time_nanos: u64,
    channel: u8,
    command: u8,
    data1: u8,
    data2: u8,
}

pub(crate) struct ParsedSmf {
    events: Box<[TimedEvent]>,
    duration_nanos: u64,
}

impl ParsedSmf {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 14 || &bytes[..4] != b"MThd" {
            return None;
        }
        let header_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let header_end = 8usize.checked_add(header_len)?;
        if header_len < 6 || header_end > bytes.len() {
            return None;
        }
        let format = u16::from_be_bytes([bytes[8], bytes[9]]);
        let tracks = u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
        let raw_division = u16::from_be_bytes([bytes[12], bytes[13]]);
        if format > 1 || tracks == 0 || tracks > MAX_TRACKS || raw_division == 0 {
            return None;
        }
        let division = if raw_division & 0x8000 == 0 {
            Division::Tpqn(raw_division)
        } else {
            let neg_fps = ((raw_division >> 8) as u8) as i8;
            let fps = u16::try_from(-i16::from(neg_fps)).ok()?;
            let subticks = raw_division & 0x00FF;
            if fps == 0 || subticks == 0 {
                return None;
            }
            Division::Smpte { fps, subticks }
        };

        let mut pos = header_end;
        let mut parsed_tracks = 0usize;
        let mut max_tick = 0u64;
        let mut tempos: Vec<(u64, u64)> = Vec::new();
        let mut raw_events: Vec<RawEvent> = Vec::new();
        let mut next_order = 0u32;

        while parsed_tracks < tracks {
            let chunk_header = bytes.get(pos..pos + 8)?;
            let chunk_len = u32::from_be_bytes([
                chunk_header[4],
                chunk_header[5],
                chunk_header[6],
                chunk_header[7],
            ]) as usize;
            let chunk_start = pos + 8;
            let chunk_end = chunk_start.checked_add(chunk_len)?;
            let chunk = bytes.get(chunk_start..chunk_end)?;
            pos = chunk_end;
            if &chunk_header[..4] != b"MTrk" {
                continue;
            }
            let track_ticks = parse_track(chunk, &mut tempos, &mut raw_events, &mut next_order)?;
            max_tick = max_tick.max(track_ticks);
            parsed_tracks += 1;
        }

        tempos.sort_by_key(|&(tick, _)| tick);
        raw_events.sort_by_key(|ev| (ev.tick, ev.order));

        let mut timed = Vec::with_capacity(raw_events.len());
        match division {
            Division::Smpte { fps, subticks } => {
                let ticks_per_sec = u128::from(fps) * u128::from(subticks);
                for ev in raw_events {
                    let nanos =
                        u64::try_from(u128::from(ev.tick) * 1_000_000_000u128 / ticks_per_sec)
                            .unwrap_or(u64::MAX / 2);
                    timed.push(TimedEvent {
                        time_nanos: nanos,
                        channel: ev.channel,
                        command: ev.command,
                        data1: ev.data1,
                        data2: ev.data2,
                    });
                }
                let duration =
                    u64::try_from(u128::from(max_tick) * 1_000_000_000u128 / ticks_per_sec)
                        .unwrap_or(u64::MAX / 2)
                        .max(MIN_DURATION_NANOS);
                Some(Self {
                    events: timed.into_boxed_slice(),
                    duration_nanos: duration,
                })
            }
            Division::Tpqn(tpqn) => {
                let tpqn = u128::from(tpqn);
                let mut tempo_idx = 0usize;
                let mut cur_tick = 0u64;
                let mut cur_tempo = DEFAULT_TEMPO_MICROS;
                let mut cur_nanos = 0u128;

                let advance_to = |target_tick: u64,
                                  tempo_idx: &mut usize,
                                  cur_tick: &mut u64,
                                  cur_tempo: &mut u64,
                                  cur_nanos: &mut u128| {
                    while *tempo_idx < tempos.len() && tempos[*tempo_idx].0 <= target_tick {
                        let (t_tick, t_micros) = tempos[*tempo_idx];
                        if t_tick > *cur_tick {
                            let delta = u128::from(t_tick - *cur_tick);
                            *cur_nanos = cur_nanos
                                .saturating_add(delta * u128::from(*cur_tempo) * 1_000u128 / tpqn);
                            *cur_tick = t_tick;
                        }
                        *cur_tempo = t_micros;
                        *tempo_idx += 1;
                    }
                    if target_tick > *cur_tick {
                        let delta = u128::from(target_tick - *cur_tick);
                        *cur_nanos = cur_nanos
                            .saturating_add(delta * u128::from(*cur_tempo) * 1_000u128 / tpqn);
                        *cur_tick = target_tick;
                    }
                    u64::try_from(*cur_nanos).unwrap_or(u64::MAX / 2)
                };

                for ev in raw_events {
                    let time_nanos = advance_to(
                        ev.tick,
                        &mut tempo_idx,
                        &mut cur_tick,
                        &mut cur_tempo,
                        &mut cur_nanos,
                    );
                    timed.push(TimedEvent {
                        time_nanos,
                        channel: ev.channel,
                        command: ev.command,
                        data1: ev.data1,
                        data2: ev.data2,
                    });
                }
                let duration = advance_to(
                    max_tick,
                    &mut tempo_idx,
                    &mut cur_tick,
                    &mut cur_tempo,
                    &mut cur_nanos,
                )
                .max(MIN_DURATION_NANOS);
                Some(Self {
                    events: timed.into_boxed_slice(),
                    duration_nanos: duration,
                })
            }
        }
    }
}

fn read_vlq(data: &[u8], cursor: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for _ in 0..4 {
        let &byte = data.get(*cursor)?;
        *cursor += 1;
        value = (value << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn parse_track(
    track: &[u8],
    tempos: &mut Vec<(u64, u64)>,
    events: &mut Vec<RawEvent>,
    next_order: &mut u32,
) -> Option<u64> {
    let mut cursor = 0usize;
    let mut tick = 0u64;
    let mut running_status: Option<u8> = None;

    while cursor < track.len() {
        let delta = read_vlq(track, &mut cursor)?;
        tick = tick.saturating_add(delta);
        let first = *track.get(cursor)?;
        let status = if first & 0x80 != 0 {
            cursor += 1;
            if first < 0xF0 {
                running_status = Some(first);
            } else if first < 0xF8 {
                running_status = None;
            }
            first
        } else {
            running_status?
        };

        match status {
            0x80..=0xBF | 0xE0..=0xEF => {
                let d1 = *track.get(cursor)?;
                let d2 = *track.get(cursor + 1)?;
                cursor += 2;
                if events.len() < MAX_SMF_EVENTS {
                    let order = *next_order;
                    *next_order = next_order.wrapping_add(1);
                    events.push(RawEvent {
                        tick,
                        order,
                        channel: status & 0x0F,
                        command: status & 0xF0,
                        data1: d1 & 0x7F,
                        data2: d2 & 0x7F,
                    });
                }
            }
            0xC0..=0xDF => {
                let d1 = *track.get(cursor)?;
                cursor += 1;
                if events.len() < MAX_SMF_EVENTS {
                    let order = *next_order;
                    *next_order = next_order.wrapping_add(1);
                    events.push(RawEvent {
                        tick,
                        order,
                        channel: status & 0x0F,
                        command: status & 0xF0,
                        data1: d1 & 0x7F,
                        data2: 0,
                    });
                }
            }
            0xF0 | 0xF7 => {
                let len = usize::try_from(read_vlq(track, &mut cursor)?).ok()?;
                let end = cursor.checked_add(len)?;
                if end > track.len() {
                    return None;
                }
                cursor = end;
            }
            0xFF => {
                let meta_type = *track.get(cursor)?;
                cursor += 1;
                let len = usize::try_from(read_vlq(track, &mut cursor)?).ok()?;
                let end = cursor.checked_add(len)?;
                let payload = track.get(cursor..end)?;
                cursor = end;
                if meta_type == 0x51 && payload.len() == 3 {
                    let micros = (u64::from(payload[0]) << 16)
                        | (u64::from(payload[1]) << 8)
                        | u64::from(payload[2]);
                    if micros > 0 && tempos.len() < MAX_TEMPO_EVENTS {
                        tempos.push((tick, micros));
                    }
                } else if meta_type == 0x2F {
                    return Some(tick);
                }
            }
            _ => return None,
        }
    }
    Some(tick)
}

pub(crate) struct SmfSequencer {
    synth: Synthesizer,
    smf: Arc<ParsedSmf>,
    sample_rate_hz: u32,
    event_index: usize,
    current_nanos: f64,
    speed: f64,
    looping: bool,
    ended: bool,
    live_last_seq: u64,
    pending_live: Vec<LiveMidiEvent>,
}

impl SmfSequencer {
    pub(crate) fn new(
        smf: Arc<ParsedSmf>,
        bank: &SoundBank,
        sample_rate_hz: u32,
        looping: bool,
        speed: f64,
    ) -> Option<Self> {
        let settings = SynthesizerSettings::new(sample_rate_hz as i32);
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
            live_last_seq: 0,
            pending_live: Vec::new(),
        })
    }

    pub(crate) fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.25, 4.0);
    }

    pub(crate) fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub(crate) fn end_of_sequence(&self) -> bool {
        self.ended
    }

    /// Instant O(events) seek to `target_nanos`, replaying only non-note control/program state
    /// without rendering discarded audio blocks.
    pub(crate) fn seek_nanos(&mut self, target_nanos: u64) {
        self.synth.reset();
        self.event_index = 0;
        self.ended = false;
        let clamped = target_nanos.min(self.smf.duration_nanos);
        while self.event_index < self.smf.events.len() {
            let ev = self.smf.events[self.event_index];
            if ev.time_nanos >= clamped {
                break;
            }
            if matches!(ev.command, 0xB0 | 0xC0 | 0xE0) {
                self.synth.process_midi_message(
                    i32::from(ev.channel),
                    i32::from(ev.command),
                    i32::from(ev.data1),
                    i32::from(ev.data2),
                );
            }
            self.event_index += 1;
        }
        self.current_nanos = clamped as f64;
    }

    pub(crate) fn restart(&mut self) {
        self.synth.note_off_all(false);
        self.event_index = 0;
        self.current_nanos = 0.0;
        self.ended = false;
    }

    /// Queues real-time `MIDIControl` messages targeting this SMF synthesizer.
    pub(crate) fn push_live_events(&mut self, events: &[LiveMidiEvent]) {
        for &ev in events {
            if ev.seq > self.live_last_seq {
                if self.pending_live.len() < MAX_PENDING_LIVE {
                    self.pending_live.push(ev);
                }
                self.live_last_seq = ev.seq;
            }
        }
    }

    pub(crate) fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for ev in self.pending_live.drain(..) {
            self.synth.process_midi_message(
                i32::from(ev.channel),
                i32::from(ev.command),
                i32::from(ev.data1),
                i32::from(ev.data2),
            );
        }

        let total = left.len().min(right.len());
        let nanos_per_frame = 1_000_000_000.0 / f64::from(self.sample_rate_hz);
        let mut offset = 0usize;
        while offset < total {
            let block = (total - offset).min(BLOCK_FRAMES);
            if !self.ended {
                while self.event_index < self.smf.events.len() {
                    let ev = self.smf.events[self.event_index];
                    if (ev.time_nanos as f64) > self.current_nanos {
                        break;
                    }
                    self.synth.process_midi_message(
                        i32::from(ev.channel),
                        i32::from(ev.command),
                        i32::from(ev.data1),
                        i32::from(ev.data2),
                    );
                    self.event_index += 1;
                }
            }
            self.synth.render(
                &mut left[offset..offset + block],
                &mut right[offset..offset + block],
            );
            if !self.ended {
                self.current_nanos += (block as f64) * nanos_per_frame * self.speed;
                if self.event_index >= self.smf.events.len()
                    && self.current_nanos >= self.smf.duration_nanos as f64
                {
                    if self.looping {
                        self.restart();
                    } else {
                        self.ended = true;
                    }
                }
            }
            offset += block;
        }
    }
}
