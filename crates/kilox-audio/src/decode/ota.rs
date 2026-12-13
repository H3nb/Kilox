// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Nokia Smart Messaging 2.0/3.0 OTA ringtone bitstream decoder
//! synthesizing monophonic 16 kHz 16-bit PCM.

use super::{AudioDecodeError, PcmClip, MAX_DECODED_AUDIO_BYTES, MAX_ENCODED_AUDIO_BYTES};

const OTA_SAMPLE_RATE: u32 = 16_000;
const MAX_OTA_SAMPLES: usize = 16_000 * 60; // Cap rendered ringtone at 60 seconds.
const MAX_PATTERNS: usize = 4;
const MAX_INSTRUCTIONS: usize = 256;

/// Nokia Smart Messaging 3.0 tempo table (5-bit index -> BPM).
const OTA_TEMPO_BPM: [u16; 32] = [
    25, 28, 31, 35, 40, 45, 50, 56, 63, 70, 80, 90, 100, 112, 125, 140, 160, 180, 200, 225, 250,
    285, 320, 355, 400, 450, 500, 565, 635, 715, 800, 900,
];

/// Base octave-1 (C4..B4) frequencies in Hz for note values 1..=12.
const BASE_NOTE_FREQ_HZ: [f64; 12] = [
    261.625_565, // C
    277.182_631, // C#
    293.664_768, // D
    311.126_984, // D#
    329.627_557, // E
    349.228_231, // F
    369.994_423, // F#
    391.995_436, // G
    415.304_698, // G#
    440.000_000, // A
    466.163_762, // A#
    493.883_301, // B
];

#[derive(Clone, Copy)]
struct BitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, bit_pos: 0 }
    }

    fn read_bits(&mut self, count: u8) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte_idx = self.bit_pos / 8;
            let bit_in_byte = 7 - (self.bit_pos % 8);
            let byte = *self.bytes.get(byte_idx)?;
            value = (value << 1) | u32::from((byte >> bit_in_byte) & 1);
            self.bit_pos += 1;
        }
        Some(value)
    }

    // Filler must be followed by a complete byte-aligned command end (§3.6).
    fn at_zero_padding_before_end(&self, padding_start: usize) -> bool {
        let aligned = padding_start.div_ceil(8);
        if self.bit_pos > aligned * 8 || self.bytes.len() != aligned + 1 || self.bytes[aligned] != 0
        {
            return false;
        }
        let remaining = aligned * 8 - self.bit_pos;
        remaining == 0 || self.bytes[aligned - 1] & ((1u8 << remaining) - 1) == 0
    }

    fn skip_bits(&mut self, count: usize) -> Option<()> {
        let next = self.bit_pos.checked_add(count)?;
        if next > self.bytes.len().saturating_mul(8) {
            return None;
        }
        self.bit_pos = next;
        Some(())
    }
}

#[derive(Clone, Copy)]
enum OtaInstruction {
    Note {
        pitch: u8,
        duration: u8,
        specifier: u8,
    },
    Scale(u8),
    Style(u8),
    Tempo(u8),
    Volume(u8),
}

struct SynthState {
    scale: u8,
    style: u8,
    bpm: u16,
    volume: u8,
    samples: Vec<i16>,
}

impl SynthState {
    fn new() -> Self {
        Self {
            scale: 1,  // Scale-2 (A = 880 Hz) is the Nokia OTA default.
            style: 0,  // Natural
            bpm: 63,   // Nokia OTA default tempo
            volume: 7, // Default mid-level volume (0..15)
            samples: Vec::new(),
        }
    }

    fn render_instruction(&mut self, inst: OtaInstruction) -> Result<(), AudioDecodeError> {
        match inst {
            OtaInstruction::Scale(s) => self.scale = s.min(3),
            OtaInstruction::Style(s) => self.style = s.min(2),
            OtaInstruction::Tempo(idx) => {
                self.bpm = OTA_TEMPO_BPM[usize::from(idx).min(OTA_TEMPO_BPM.len() - 1)];
            }
            OtaInstruction::Volume(v) => self.volume = v.min(15),
            OtaInstruction::Note {
                pitch,
                duration,
                specifier,
            } => {
                let whole_note_secs = 240.0 / f64::from(self.bpm.max(25));
                let divisor = match duration {
                    0 => 1.0,
                    1 => 2.0,
                    2 => 4.0,
                    3 => 8.0,
                    4 => 16.0,
                    5 => 32.0,
                    _ => 4.0,
                };
                let modifier = match specifier {
                    1 => 1.5,
                    2 => 1.75,
                    3 => 2.0 / 3.0,
                    _ => 1.0,
                };
                let secs = (whole_note_secs / divisor) * modifier;
                let total_samples = ((secs * f64::from(OTA_SAMPLE_RATE)).round() as usize).max(1);
                let remaining = MAX_OTA_SAMPLES.saturating_sub(self.samples.len());
                if remaining == 0 {
                    return Ok(());
                }
                let count = total_samples.min(remaining);
                if self.samples.len().saturating_add(count).saturating_mul(2)
                    > MAX_DECODED_AUDIO_BYTES
                {
                    return Err(AudioDecodeError::Invalid);
                }
                self.samples
                    .try_reserve(count)
                    .map_err(|_| AudioDecodeError::AllocationFailed)?;

                if pitch == 0 || pitch > 12 || self.volume == 0 {
                    self.samples.resize(self.samples.len() + count, 0);
                    return Ok(());
                }

                let octave_mult = f64::from(1u32 << self.scale);
                let freq_hz = BASE_NOTE_FREQ_HZ[usize::from(pitch - 1)] * octave_mult;
                let gate_samples = match self.style {
                    1 => count,                     // Continuous
                    2 => (count * 65 / 100).max(1), // Staccato
                    _ => (count * 90 / 100).max(1), // Natural
                };
                let amp = (f64::from(self.volume) / 15.0) * 16_000.0;
                let fade = (OTA_SAMPLE_RATE as usize / 250)
                    .max(1)
                    .min(gate_samples / 2);

                for i in 0..count {
                    if i >= gate_samples {
                        self.samples.push(0);
                        continue;
                    }
                    let phase = (i as f64) * freq_hz / f64::from(OTA_SAMPLE_RATE);
                    // Classic mobile buzzer feel: fundamental sine + gentle 3rd harmonic.
                    let theta = std::f64::consts::TAU * phase;
                    let wave = theta.sin() * 0.85 + (3.0 * theta).sin() * 0.15;
                    let env = if fade == 0 {
                        1.0
                    } else if i < fade {
                        i as f64 / fade as f64
                    } else if gate_samples - 1 - i < fade {
                        (gate_samples - 1 - i) as f64 / fade as f64
                    } else {
                        1.0
                    };
                    self.samples.push((wave * env * amp) as i16);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<PcmClip, AudioDecodeError> {
    if bytes.len() < 4 || bytes.len() > MAX_ENCODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let mut reader = BitReader::new(bytes);
    let command_count = reader.read_bits(8).ok_or(AudioDecodeError::Invalid)? as usize;
    if command_count == 0 || command_count > 16 {
        return Err(AudioDecodeError::Invalid);
    }

    let mut unicode_title = false;
    let mut found_sound = false;
    let mut commands_seen = 0usize;

    while commands_seen < command_count {
        let cmd_id = reader.read_bits(7).ok_or(AudioDecodeError::Invalid)?;
        commands_seen += 1;
        match cmd_id {
            0x25 => {
                // RingingToneProgramming: 1-bit command-end/filler
                let _ = reader.read_bits(1).ok_or(AudioDecodeError::Invalid)?;
            }
            0x22 => {
                // Unicode command
                unicode_title = true;
                let _ = reader.read_bits(1).ok_or(AudioDecodeError::Invalid)?;
            }
            0x05 => {
                // Cancel command
                let _ = reader.read_bits(1).ok_or(AudioDecodeError::Invalid)?;
            }
            0x1D => {
                // Sound command — song follows immediately without filler bit
                found_sound = true;
                break;
            }
            _ => return Err(AudioDecodeError::Invalid),
        }
    }
    if !found_sound {
        return Err(AudioDecodeError::Invalid);
    }

    let song_type = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)?;
    if !matches!(song_type, 1 | 2) {
        return Err(AudioDecodeError::Invalid);
    }
    if song_type == 1 {
        // BasicSongType includes a title string.
        let title_len = reader.read_bits(4).ok_or(AudioDecodeError::Invalid)? as usize;
        let char_bits = if unicode_title { 16 } else { 8 };
        reader
            .skip_bits(title_len * char_bits)
            .ok_or(AudioDecodeError::Invalid)?;
    }

    let pattern_seq_len = reader.read_bits(8).ok_or(AudioDecodeError::Invalid)? as usize;
    if pattern_seq_len == 0 {
        return Err(AudioDecodeError::Invalid);
    }

    let mut patterns: [Vec<OtaInstruction>; MAX_PATTERNS] = Default::default();
    let mut synth = SynthState::new();

    for pattern_index in 0..pattern_seq_len {
        let header_id = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)?;
        if header_id != 0 {
            return Err(AudioDecodeError::Invalid);
        }
        let pattern_id = reader.read_bits(2).ok_or(AudioDecodeError::Invalid)? as usize;
        let loop_val = reader.read_bits(4).ok_or(AudioDecodeError::Invalid)? as usize;
        let specifier = reader.read_bits(8).ok_or(AudioDecodeError::Invalid)? as usize;
        let repeat_count = if loop_val == 15 { 1 } else { loop_val + 1 };

        if specifier > 0 {
            let count = specifier.min(MAX_INSTRUCTIONS);
            let mut insts = Vec::new();
            insts
                .try_reserve_exact(count)
                .map_err(|_| AudioDecodeError::AllocationFailed)?;
            // A single Basic Song pattern can have two stray zero bits before
            // its initial scale. 000 is never a legal first instruction here.
            // Require the exact declared count and an intact terminator below.
            let padded_scale =
                song_type == 1 && commands_seen == command_count && pattern_seq_len == 1 && {
                    let mut probe = reader;
                    probe.read_bits(5) == Some(0b00_010)
                };
            if padded_scale {
                reader.skip_bits(2).ok_or(AudioDecodeError::Invalid)?;
            }
            for _ in 0..specifier {
                let instruction_start = reader.bit_pos;
                let inst_id = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)?;
                // Some Basic Songs overstate the final instruction count.
                // Accept only complete notes followed by zero alignment and
                // command end. Never treat a partial ID or note as padding.
                if !padded_scale
                    && inst_id == 0
                    && song_type == 1
                    && commands_seen == command_count
                    && pattern_index + 1 == pattern_seq_len
                    && matches!(
                        insts.last(),
                        Some(OtaInstruction::Note {
                            pitch: 1..=12,
                            duration: 0..=5,
                            ..
                        })
                    )
                    && reader.at_zero_padding_before_end(instruction_start)
                {
                    break;
                }
                let parsed = match inst_id {
                    1 => {
                        let pitch = reader.read_bits(4).ok_or(AudioDecodeError::Invalid)? as u8;
                        let duration = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)? as u8;
                        let spec = reader.read_bits(2).ok_or(AudioDecodeError::Invalid)? as u8;
                        OtaInstruction::Note {
                            pitch,
                            duration,
                            specifier: spec,
                        }
                    }
                    2 => OtaInstruction::Scale(
                        reader.read_bits(2).ok_or(AudioDecodeError::Invalid)? as u8,
                    ),
                    3 => OtaInstruction::Style(
                        reader.read_bits(2).ok_or(AudioDecodeError::Invalid)? as u8,
                    ),
                    4 => OtaInstruction::Tempo(
                        reader.read_bits(5).ok_or(AudioDecodeError::Invalid)? as u8,
                    ),
                    5 => OtaInstruction::Volume(
                        reader.read_bits(4).ok_or(AudioDecodeError::Invalid)? as u8,
                    ),
                    _ => return Err(AudioDecodeError::Invalid),
                };
                if insts.len() < MAX_INSTRUCTIONS {
                    insts.push(parsed);
                }
            }
            if padded_scale
                && (!reader.at_zero_padding_before_end(reader.bit_pos)
                    || !matches!(
                        insts.last(),
                        Some(OtaInstruction::Note { pitch: 1..=12, .. })
                    )
                    || insts.iter().any(|inst| {
                        matches!(
                            inst,
                            OtaInstruction::Note { pitch: 13.., .. }
                                | OtaInstruction::Note { duration: 6.., .. }
                                | OtaInstruction::Style(3)
                        )
                    }))
            {
                return Err(AudioDecodeError::Invalid);
            }
            patterns[pattern_id] = insts;
        } else if patterns[pattern_id].is_empty() {
            // Smart Messaging 3.0 §3.6: zero refers to a previously defined pattern.
            return Err(AudioDecodeError::Invalid);
        }

        for _ in 0..repeat_count {
            for &inst in &patterns[pattern_id] {
                synth.render_instruction(inst)?;
            }
            if synth.samples.len() >= MAX_OTA_SAMPLES {
                break;
            }
        }
    }

    if synth.samples.is_empty() {
        return Err(AudioDecodeError::Invalid);
    }
    Ok(PcmClip {
        rate: OTA_SAMPLE_RATE,
        channels: 1,
        samples: synth.samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod tests;
