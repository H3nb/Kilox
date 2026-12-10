// SPDX-License-Identifier: GPL-3.0-only
//! VM-owned real-time MIDIControl channel state and undelivered messages.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub use kilox_host::LiveMidiEvent;
use kilox_host::MAX_LIVE_MIDI_BACKLOG;

// Stop can restore the bank, program, and volume for all channels without allocating.
const RESET_CAPACITY: usize = 1 + 16 * 4;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MidiDeviceState {
    channel_volume: [u8; 16],
    channel_bank: [u16; 16],
    channel_program: [u8; 16],
    next_seq: u64,
    events: Vec<LiveMidiEvent>,
}

impl Clone for MidiDeviceState {
    fn clone(&self) -> Self {
        let mut events = if self.next_seq == 1 {
            Vec::new()
        } else {
            Vec::with_capacity(self.events.len().max(RESET_CAPACITY))
        };
        events.extend_from_slice(&self.events);
        Self {
            channel_volume: self.channel_volume,
            channel_bank: self.channel_bank,
            channel_program: self.channel_program,
            next_seq: self.next_seq,
            events,
        }
    }
}

impl Default for MidiDeviceState {
    fn default() -> Self {
        Self {
            channel_volume: [100; 16],
            channel_bank: [0; 16],
            channel_program: [0; 16],
            next_seq: 1,
            events: Vec::new(),
        }
    }
}

impl MidiDeviceState {
    pub(crate) fn snapshot_parts(
        &self,
    ) -> (&[u8; 16], &[u16; 16], &[u8; 16], u64, &[LiveMidiEvent]) {
        (
            &self.channel_volume,
            &self.channel_bank,
            &self.channel_program,
            self.next_seq,
            &self.events,
        )
    }

    pub(crate) fn from_snapshot_parts(
        channel_volume: [u8; 16],
        channel_bank: [u16; 16],
        channel_program: [u8; 16],
        next_seq: u64,
        events: Vec<LiveMidiEvent>,
    ) -> Option<Self> {
        if next_seq == 0 || events.len() > MAX_LIVE_MIDI_BACKLOG + 1 {
            return None;
        }
        Some(Self {
            channel_volume,
            channel_bank,
            channel_program,
            next_seq,
            events,
        })
    }

    pub fn events(&self) -> &[LiveMidiEvent] {
        &self.events
    }

    pub fn acknowledge(&mut self, delivered_seq: u64) {
        // Keep the boundary visible to a mixer that missed the stopped interval.
        let first = self.first_message();
        let delivered = self.events[first..].partition_point(|event| event.seq <= delivered_seq);
        self.events.drain(first..first + delivered);
    }

    pub fn reset_playback(&mut self, standalone: bool) {
        if self.next_seq == 1 {
            return;
        }
        self.events.clear();
        let seq = self.take_sequence();
        self.events.push(LiveMidiEvent::stream_reset(seq));
        if standalone {
            // Restore the persistent MIDIControl settings on a fresh synth without replaying notes.
            for channel in 0..16 {
                let bank = self.channel_bank[channel];
                let program = self.channel_program[channel];
                if bank != 0 {
                    self.push_event(channel as u8, 0xB0, 0, (bank >> 7) as u8);
                    self.push_event(channel as u8, 0xB0, 32, (bank & 0x7F) as u8);
                }
                if bank != 0 || program != 0 {
                    self.push_event(channel as u8, 0xC0, program, 0);
                }
                let volume = self.channel_volume[channel];
                if volume != 100 {
                    self.push_event(channel as u8, 0xB0, 7, volume);
                }
            }
        }
    }

    fn first_message(&self) -> usize {
        usize::from(
            self.events
                .first()
                .is_some_and(|event| event.is_stream_reset()),
        )
    }

    fn reserve_messages(&mut self, count: usize) -> bool {
        self.events.len() - self.first_message() + count <= MAX_LIVE_MIDI_BACKLOG
            && self
                .events
                .try_reserve(count.max(RESET_CAPACITY.saturating_sub(self.events.len())))
                .is_ok()
    }

    pub fn get_program_packed(&self, channel: usize) -> i32 {
        let bank = i32::from(self.channel_bank[channel]);
        let prog = i32::from(self.channel_program[channel]);
        (bank << 8) | (prog & 0x7F)
    }

    pub fn get_channel_volume(&self, channel: usize) -> i32 {
        i32::from(self.channel_volume[channel])
    }

    pub fn set_program(&mut self, channel: usize, bank: i32, program: u8) {
        // JSR-135 permits silent transport failure for the underlying short messages.
        // Reject the entire command when full, before changing the channel or queue.
        if !self.reserve_messages(if bank >= 0 { 3 } else { 1 }) {
            return;
        }
        let ch = channel as u8;
        if bank >= 0 {
            let bank_u16 = (bank as u16) & 0x3FFF;
            self.channel_bank[channel] = bank_u16;
            let msb = ((bank_u16 >> 7) & 0x7F) as u8;
            let lsb = (bank_u16 & 0x7F) as u8;
            self.push_event(ch, 0xB0, 0, msb);
            self.push_event(ch, 0xB0, 32, lsb);
        }
        self.channel_program[channel] = program & 0x7F;
        self.push_event(ch, 0xC0, program & 0x7F, 0);
    }

    pub fn set_channel_volume(&mut self, channel: usize, volume: u8) {
        if !self.reserve_messages(1) {
            return;
        }
        let vol = volume & 0x7F;
        self.channel_volume[channel] = vol;
        self.push_event(channel as u8, 0xB0, 7, vol);
    }

    pub fn short_midi_event(&mut self, status: u8, data1: u8, data2: u8) -> bool {
        if !self.reserve_messages(1) {
            return false;
        }
        let cmd = status & 0xF0;
        let ch = status & 0x0F;
        let ch_idx = usize::from(ch);
        let d1 = data1 & 0x7F;
        let d2 = data2 & 0x7F;
        match cmd {
            0xC0 => {
                self.channel_program[ch_idx] = d1;
            }
            0xB0 if d1 == 7 => {
                self.channel_volume[ch_idx] = d2;
            }
            0xB0 if d1 == 0 => {
                let lsb = self.channel_bank[ch_idx] & 0x7F;
                self.channel_bank[ch_idx] = (u16::from(d2) << 7) | lsb;
            }
            0xB0 if d1 == 32 => {
                let msb = self.channel_bank[ch_idx] & 0x3F80;
                self.channel_bank[ch_idx] = msb | u16::from(d2);
            }
            _ => {}
        }
        self.push_event(ch, cmd, d1, d2);
        true
    }

    /// Parses one or more MIDI messages from `data`, applying channel messages and
    /// skipping SysEx messages (`0xF0..=0xF7`). Returns bytes consumed.
    pub fn long_midi_event(&mut self, data: &[u8]) -> usize {
        let mut pos = 0usize;
        let mut running_status: Option<u8> = None;
        while pos < data.len() {
            let message_start = pos;
            let byte = data[pos];
            if byte == 0xF0 {
                running_status = None;
                if let Some(rel_end) = data[pos + 1..].iter().position(|&b| b == 0xF7) {
                    pos += rel_end + 2;
                    continue;
                }
                return data.len();
            }
            if byte >= 0xF1 {
                if byte < 0xF8 {
                    running_status = None;
                }
                pos += 1;
                continue;
            }
            let status = if byte & 0x80 != 0 {
                running_status = Some(byte);
                pos += 1;
                byte
            } else if let Some(rs) = running_status {
                rs
            } else {
                break;
            };
            let cmd = status & 0xF0;
            match cmd {
                0xC0 | 0xD0 => {
                    let Some(&d1) = data.get(pos) else { break };
                    if !self.short_midi_event(status, d1, 0) {
                        return message_start;
                    }
                    pos += 1;
                }
                0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => {
                    let (Some(&d1), Some(&d2)) = (data.get(pos), data.get(pos + 1)) else {
                        break;
                    };
                    if !self.short_midi_event(status, d1, d2) {
                        return message_start;
                    }
                    pos += 2;
                }
                _ => break,
            }
        }
        pos
    }

    fn take_sequence(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        seq
    }

    fn push_event(&mut self, channel: u8, command: u8, data1: u8, data2: u8) {
        let seq = self.take_sequence();
        self.events.push(LiveMidiEvent {
            seq,
            channel,
            command,
            data1,
            data2,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_channel_program_volume_and_long_events() {
        let mut state = MidiDeviceState::default();
        assert_eq!(state.get_channel_volume(0), 100);
        state.set_program(2, 129, 42);
        assert_eq!(state.get_program_packed(2), (129 << 8) | 42);
        state.set_channel_volume(2, 88);
        assert_eq!(state.get_channel_volume(2), 88);
        state.short_midi_event(0x92, 60, 100);
        let consumed = state.long_midi_event(&[0xF0, 0x7E, 0x7F, 0xF7, 0x82, 60, 0]);
        assert_eq!(consumed, 7);
        assert_eq!(state.events().len(), 6);
        assert_eq!(state.events().last().unwrap().command, 0x80);
    }

    #[test]
    fn full_backlog_preserves_fifo_and_reports_a_partial_long_write() {
        let mut state = MidiDeviceState::default();
        for index in 0..MAX_LIVE_MIDI_BACKLOG - 1 {
            assert!(state.short_midi_event(0xB0, 1, (index % 128) as u8));
        }
        state.set_program(0, 129, 42);
        assert_eq!(state.get_program_packed(0), 0);
        assert_eq!(state.events().len(), MAX_LIVE_MIDI_BACKLOG - 1);
        assert_eq!(state.long_midi_event(&[0x90, 60, 110, 0x80, 60, 0]), 3);
        state.set_channel_volume(0, 30);
        assert_eq!(state.get_channel_volume(0), 100);
        assert_eq!(state.long_midi_event(&[0x80, 60, 0]), 0);
        for (index, event) in state.events().iter().enumerate() {
            assert_eq!(event.seq, index as u64 + 1);
        }
        assert_eq!(state.events().last().unwrap().command, 0x90);

        state.acknowledge(300);
        assert_eq!(state.events()[0].seq, 301);
        assert_eq!(state.long_midi_event(&[0x80, 60, 0]), 3);
        assert_eq!(state.events().last().unwrap().command, 0x80);
        state.set_program(0, 129, 42);
        state.set_channel_volume(0, 30);
        state.acknowledge(state.events().last().unwrap().seq);
        let mut fork = state.clone();
        assert!(fork.events().is_empty());
        fork.reset_playback(true);
        assert!(fork.events()[0].is_stream_reset());
        assert_eq!(
            fork.events()[1..]
                .iter()
                .map(|event| (event.command, event.data1, event.data2))
                .collect::<Vec<_>>(),
            [(0xB0, 0, 1), (0xB0, 32, 1), (0xC0, 42, 0), (0xB0, 7, 30)]
        );
        fork.acknowledge(fork.events().last().unwrap().seq);
        assert_eq!(fork.events().len(), 1);
        assert!(fork.events()[0].is_stream_reset());
        assert!(state.events().is_empty());
    }
}
