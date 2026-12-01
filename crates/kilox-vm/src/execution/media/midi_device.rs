// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic VM-owned real-time MIDIControl / `device://midi` channel state and event log.

const MAX_LIVE_EVENTS: usize = 256;

/// Single real-time MIDI channel message emitted by `MIDIControl` with a monotonic sequence ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMidiEvent {
    pub seq: u64,
    pub channel: u8,
    pub command: u8,
    pub data1: u8,
    pub data2: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MidiDeviceState {
    channel_volume: [u8; 16],
    channel_bank: [u16; 16],
    channel_program: [u8; 16],
    next_seq: u64,
    events: Vec<LiveMidiEvent>,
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
    pub fn events(&self) -> &[LiveMidiEvent] {
        &self.events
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
        let vol = volume & 0x7F;
        self.channel_volume[channel] = vol;
        self.push_event(channel as u8, 0xB0, 7, vol);
    }

    pub fn short_midi_event(&mut self, status: u8, data1: u8, data2: u8) {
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
    }

    /// Parses one or more MIDI messages from `data`, applying channel messages and
    /// skipping SysEx messages (`0xF0..=0xF7`). Returns bytes consumed.
    pub fn long_midi_event(&mut self, data: &[u8]) -> usize {
        let mut pos = 0usize;
        let mut running_status: Option<u8> = None;
        while pos < data.len() {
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
                    pos += 1;
                    self.short_midi_event(status, d1, 0);
                }
                0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => {
                    let (Some(&d1), Some(&d2)) = (data.get(pos), data.get(pos + 1)) else {
                        break;
                    };
                    pos += 2;
                    self.short_midi_event(status, d1, d2);
                }
                _ => break,
            }
        }
        pos
    }

    fn push_event(&mut self, channel: u8, command: u8, data1: u8, data2: u8) {
        if self.events.len() >= MAX_LIVE_EVENTS {
            self.events.remove(0);
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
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
}
