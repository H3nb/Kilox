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

    for _ in 0..pattern_seq_len {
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
            for _ in 0..specifier {
                let inst_id = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)?;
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
mod tests {
    use super::*;

    struct BitWriter {
        bytes: Vec<u8>,
        cur: u8,
        bits: u8,
    }

    impl BitWriter {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                cur: 0,
                bits: 0,
            }
        }

        fn push(&mut self, value: u32, count: u8) {
            for i in (0..count).rev() {
                self.cur = (self.cur << 1) | (((value >> i) & 1) as u8);
                self.bits += 1;
                if self.bits == 8 {
                    self.bytes.push(self.cur);
                    self.cur = 0;
                    self.bits = 0;
                }
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.bytes.push(self.cur << (8 - self.bits));
            }
            self.bytes
        }
    }

    #[test]
    fn decodes_nokia_ota_ringtone_into_audible_pcm() {
        let mut w = BitWriter::new();
        w.push(2, 8); // 2 commands
        w.push(0x25, 7); // RingingToneProgramming
        w.push(0, 1); // filler
        w.push(0x1D, 7); // Sound
        w.push(1, 3); // BasicSongType
        w.push(2, 4); // title len = 2 ("Hi")
        w.push(b'H' as u32, 8);
        w.push(b'i' as u32, 8);
        w.push(1, 8); // 1 pattern in sequence
        w.push(0, 3); // PatternHeaderId
        w.push(0, 2); // Pattern A
        w.push(1, 4); // loop_val=1 -> play 2 times
        w.push(3, 8); // 3 instructions
        w.push(4, 3); // Tempo
        w.push(16, 5); // 160 BPM
        w.push(1, 3); // Note
        w.push(10, 4); // A
        w.push(2, 3); // quarter note
        w.push(0, 2); // normal
        w.push(1, 3); // Note
        w.push(0, 4); // pause
        w.push(3, 3); // eighth note
        w.push(0, 2);
        let ota = w.finish();

        let clip = decode(&ota).expect("decode OTA");
        assert_eq!((clip.rate, clip.channels), (16_000, 1));
        assert!(clip.duration() > 500_000_000);
        assert_eq!(clip.samples.len(), 18_000);
        for pattern in clip.samples.as_chunks::<9_000>().0 {
            assert!(pattern[..6_000].iter().any(|&sample| sample != 0));
            assert!(pattern[6_000..].iter().all(|&sample| sample == 0));
        }
        let peak = clip
            .samples
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 2_000, "expected audible OTA PCM, got peak {peak}");

        assert_eq!(decode(b"bad"), Err(AudioDecodeError::Invalid));
    }

    fn temporary_song(patterns: u32, instructions: u32) -> BitWriter {
        let mut w = BitWriter::new();
        w.push(2, 8);
        w.push(0x4a, 8);
        w.push(0x1d, 7);
        w.push(2, 3); // Temporary song, no title.
        w.push(patterns, 8);
        w.push(0, 9); // Pattern A, no repeat.
        w.push(instructions, 8);
        w.push(1, 3); // Note
        w.push(10, 4); // A
        w.push(2, 3); // Quarter note
        w.push(0, 2); // Normal duration, ends at bit offset 63.
        w
    }

    #[test]
    fn truncated_instruction_id_cannot_return_partial_pcm() {
        let valid = temporary_song(1, 1).finish();
        let clip = decode(&valid).unwrap();
        assert_eq!(clip.samples.len(), 15_238);
        assert!(clip.samples.iter().any(|&sample| sample != 0));

        // Only one padding bit remains for the second three-bit ID.
        let truncated = temporary_song(1, 2).finish();
        assert!(matches!(decode(&truncated), Err(AudioDecodeError::Invalid)));
        for id in [0, 1, 7] {
            let mut w = temporary_song(1, 2);
            w.push(id, 3); // Header, incomplete note, or unassigned ID.
            assert!(matches!(
                decode(&w.finish()),
                Err(AudioDecodeError::Invalid)
            ));
        }
    }

    #[test]
    fn zero_instruction_count_references_only_a_defined_pattern() {
        for id in [0, 1] {
            let mut w = temporary_song(2, 1);
            w.push(0, 3);
            w.push(id, 2);
            w.push(0, 12); // No repeat, reference an existing pattern.
            let mut data = w.finish();
            data.push(0); // Command end after byte alignment.
            if id == 0 {
                let clip = decode(&data).unwrap();
                assert_eq!(clip.samples.len(), 30_476);
                assert_eq!(clip.samples[..15_238], clip.samples[15_238..]);
            } else {
                assert!(matches!(decode(&data), Err(AudioDecodeError::Invalid)));
            }
        }
    }
}
