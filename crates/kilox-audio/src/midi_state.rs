// SPDX-License-Identifier: MPL-2.0
//! Fixed-size channel state for hot bank replacement. No callback allocation.
use rustysynth::Synthesizer;

pub(crate) struct Channels {
    notes: [[u8; 128]; 16],
    controls: [[Option<u8>; 120]; 16],
    program: [Option<u8>; 16],
    bend: [Option<(u8, u8)>; 16],
}
impl Default for Channels {
    fn default() -> Self {
        Self {
            notes: [[0; 128]; 16],
            controls: [[None; 120]; 16],
            program: [None; 16],
            bend: [None; 16],
        }
    }
}
impl Channels {
    pub(crate) fn release(&mut self) {
        self.notes.fill([0; 128]);
        for cc in &mut self.controls {
            cc[64] = None;
        }
    }
    pub(crate) fn record(&mut self, channel: u8, command: u8, key: u8, value: u8) {
        let c = usize::from(channel);
        let k = usize::from(key);
        if c >= 16 || k >= 128 {
            return;
        }
        match command {
            0x80 => self.notes[c][k] = 0,
            0x90 => self.notes[c][k] = value,
            0xB0 if k < 120 => self.controls[c][k] = Some(value),
            0xB0 if k == 121 => {
                self.controls[c].fill(None);
                self.bend[c] = None;
            }
            0xB0 if k == 120 || k == 123 => self.notes[c].fill(0),
            0xC0 => self.program[c] = Some(key),
            0xE0 => self.bend[c] = Some((key, value)),
            _ => {}
        }
    }
    pub(crate) fn restore(&self, synth: &mut Synthesizer) {
        for c in 0..16 {
            let mut send =
                |cmd, k: u8, v: u8| synth.process_midi_message(c as i32, cmd, k.into(), v.into());
            for (k, v) in self.controls[c].iter().enumerate() {
                if let Some(v) = v {
                    send(0xB0, k as u8, *v);
                }
            }
            if let Some(p) = self.program[c] {
                send(0xC0, p, 0);
            }
            if let Some((k, v)) = self.bend[c] {
                send(0xE0, k, v);
            }
            for (k, &v) in self.notes[c].iter().enumerate() {
                if v != 0 {
                    send(0x90, k as u8, v);
                }
            }
        }
    }
}

use crate::{mixer, AudioError, AudioMixer, SoundBank};
impl AudioMixer {
    /// Revoices active and parked MIDI in place. Held keys attack again at the
    /// current sequence position. Release tails and effects are discarded.
    /// Removal drops MIDI voices. Reselecting a bank starts at the next sync.
    pub fn set_sound_bank(&mut self, bank: Option<SoundBank>) -> Result<(), AudioError> {
        if let Some(bank) = bank {
            mixer::replace_bank(&self.state, &bank)?;
            self.sound_bank = Some(bank);
        } else {
            self.remove_sound_bank();
        }
        Ok(())
    }

    /// Remove MIDI voices and return each player's final delivered sequence.
    /// Use this when the host keeps a queue of unacknowledged live messages.
    pub fn remove_sound_bank(&mut self) -> Vec<(u64, u64)> {
        let delivered = mixer::remove_bank(&self.state);
        self.sound_bank = None;
        delivered
    }
}
