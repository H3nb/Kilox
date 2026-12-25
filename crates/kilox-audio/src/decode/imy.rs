// SPDX-License-Identifier: MPL-2.0
//! Clean-room IrDA/EMS iMelody 1.0–1.2 text ringtone decoder synthesizing 16 kHz mono 16-bit PCM.

use super::{AudioDecodeError, PcmClip, MAX_DECODED_AUDIO_BYTES, MAX_ENCODED_AUDIO_BYTES};

const IMY_SAMPLE_RATE: u32 = 16_000;
const MAX_IMY_SAMPLES: usize = 16_000 * 60; // Cap rendered melody at 60 seconds.
const MAX_REPEAT_COUNT: usize = 16;
const MAX_IMY_STEPS: usize = 65_536; // Bound total parser steps even on zero-sample nested repeats.

pub(super) fn is_imelody(bytes: &[u8]) -> bool {
    let trimmed = trim_leading_ascii_ws(bytes);
    trimmed.len() >= 13 && trimmed[..13].eq_ignore_ascii_case(b"BEGIN:IMELODY")
}

fn trim_leading_ascii_ws(mut bytes: &[u8]) -> &[u8] {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        bytes = rest;
    }
    while let Some((&first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

struct ImySynth {
    bpm: u16,
    style: u8,  // 0 = natural, 1 = continuous, 2 = staccato
    volume: u8, // 0..=15
    steps: usize,
    samples: Vec<i16>,
}

impl ImySynth {
    fn new(bpm: u16, style: u8, volume: u8) -> Self {
        Self {
            bpm: bpm.clamp(25, 900),
            style: style.min(2),
            volume: volume.min(15),
            steps: 0,
            samples: Vec::new(),
        }
    }

    fn render_note(
        &mut self,
        midi_note: Option<i32>,
        duration_code: u8,
        modifier: Option<u8>,
    ) -> Result<(), AudioDecodeError> {
        let whole_note_secs = 240.0 / f64::from(self.bpm.max(25));
        let divisor = match duration_code {
            0 => 1.0,
            1 => 2.0,
            2 => 4.0,
            3 => 8.0,
            4 => 16.0,
            5 => 32.0,
            _ => 4.0,
        };
        let scale = match modifier {
            Some(b'.') => 1.5,
            Some(b':') => 1.75,
            Some(b';') => 2.0 / 3.0,
            _ => 1.0,
        };
        let secs = (whole_note_secs / divisor) * scale;
        let total = ((secs * f64::from(IMY_SAMPLE_RATE)).round() as usize).max(1);
        let remaining = MAX_IMY_SAMPLES.saturating_sub(self.samples.len());
        if remaining == 0 {
            return Ok(());
        }
        let count = total.min(remaining);
        if self.samples.len().saturating_add(count).saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
            return Err(AudioDecodeError::Invalid);
        }
        self.samples
            .try_reserve(count)
            .map_err(|_| AudioDecodeError::AllocationFailed)?;

        let Some(note) = midi_note else {
            self.samples.resize(self.samples.len() + count, 0);
            return Ok(());
        };
        if self.volume == 0 {
            self.samples.resize(self.samples.len() + count, 0);
            return Ok(());
        }

        let freq_hz = 440.0 * 2.0f64.powf((f64::from(note) - 69.0) / 12.0);
        let gate_samples = match self.style {
            1 => count,
            2 => (count / 2).max(1),
            _ => (count * 20 / 21).max(1),
        };
        let amp = (f64::from(self.volume) / 15.0) * 16_000.0;
        let fade = (IMY_SAMPLE_RATE as usize / 250)
            .max(1)
            .min(gate_samples / 2);

        for i in 0..count {
            if i >= gate_samples {
                self.samples.push(0);
                continue;
            }
            let theta = std::f64::consts::TAU * (i as f64) * freq_hz / f64::from(IMY_SAMPLE_RATE);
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
        Ok(())
    }

    fn render_sequence(&mut self, seq: &[u8], depth: u8) -> Result<(), AudioDecodeError> {
        if depth > 4 {
            return Ok(());
        }
        let mut i = 0usize;
        while i < seq.len() && self.samples.len() < MAX_IMY_SAMPLES && self.steps < MAX_IMY_STEPS {
            self.steps += 1;
            let b = seq[i];
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            // Repeat block: ( <inner> @<count> [V+|V-] )
            if b == b'(' {
                let start = i + 1;
                let mut nest = 1usize;
                let mut end = start;
                while end < seq.len() && nest > 0 {
                    if seq[end] == b'(' {
                        nest += 1;
                    } else if seq[end] == b')' {
                        nest -= 1;
                        if nest == 0 {
                            break;
                        }
                    }
                    end += 1;
                }
                let block = &seq[start..end];
                i = (end + 1).min(seq.len());
                let (inner, repeat_count, vol_step) = parse_repeat_block(block);
                for _ in 0..repeat_count {
                    if self.samples.len() >= MAX_IMY_SAMPLES || self.steps >= MAX_IMY_STEPS {
                        break;
                    }
                    self.render_sequence(inner, depth + 1)?;
                    if vol_step > 0 {
                        self.volume = (self.volume + 1).min(15);
                    } else if vol_step < 0 {
                        self.volume = self.volume.saturating_sub(1);
                    }
                }
                continue;
            }
            // Hardware keywords: vibeon/vibeoff/ledon/ledoff/backon/backoff
            if let Some(skip) = match_keyword(&seq[i..]) {
                i += skip;
                continue;
            }
            // Inline volume change: V+, V-, V0..V15
            if b == b'V' || b == b'v' {
                i += 1;
                if i < seq.len() {
                    match seq[i] {
                        b'+' => {
                            self.volume = (self.volume + 1).min(15);
                            i += 1;
                        }
                        b'-' => {
                            self.volume = self.volume.saturating_sub(1);
                            i += 1;
                        }
                        d if d.is_ascii_digit() => {
                            let mut val = d - b'0';
                            i += 1;
                            if i < seq.len() && seq[i].is_ascii_digit() {
                                val = val.saturating_mul(10).saturating_add(seq[i] - b'0');
                                i += 1;
                            }
                            self.volume = val.min(15);
                        }
                        _ => {}
                    }
                }
                continue;
            }

            // Optional octave prefix (*0..*8), default 4 per iMelody spec (resets after each note).
            let mut octave: i32 = 4;
            if b == b'*' {
                i += 1;
                if i < seq.len() && seq[i].is_ascii_digit() {
                    octave = i32::from(seq[i] - b'0');
                    i += 1;
                }
            }
            if i >= seq.len() {
                break;
            }
            // Optional accidental: # (sharp) or & (flat)
            let mut accidental: i32 = 0;
            if seq[i] == b'#' {
                accidental = 1;
                i += 1;
            } else if seq[i] == b'&' {
                accidental = -1;
                i += 1;
            }
            if i >= seq.len() {
                break;
            }
            let pitch_char = seq[i].to_ascii_lowercase();
            let note_opt = match pitch_char {
                b'c' => Some(0),
                b'd' => Some(2),
                b'e' => Some(4),
                b'f' => Some(5),
                b'g' => Some(7),
                b'a' => Some(9),
                b'b' => Some(11),
                b'r' => None,
                _ => {
                    i += 1;
                    continue;
                }
            };
            i += 1;
            let duration_code = if i < seq.len() && (b'0'..=b'5').contains(&seq[i]) {
                let d = seq[i] - b'0';
                i += 1;
                d
            } else {
                2 // Default quarter note
            };
            let modifier = if i < seq.len() && matches!(seq[i], b'.' | b':' | b';') {
                let m = seq[i];
                i += 1;
                Some(m)
            } else {
                None
            };
            let midi_note =
                note_opt.map(|semi| ((octave + 1) * 12 + semi + accidental).clamp(0, 127));
            self.render_note(midi_note, duration_code, modifier)?;
        }
        Ok(())
    }
}

fn match_keyword(slice: &[u8]) -> Option<usize> {
    const KEYWORDS: &[&[u8]] = &[
        b"vibeoff", b"vibeon", b"backoff", b"backon", b"ledoff", b"ledon",
    ];
    for &kw in KEYWORDS {
        if slice.len() >= kw.len() && slice[..kw.len()].eq_ignore_ascii_case(kw) {
            return Some(kw.len());
        }
    }
    None
}

fn parse_repeat_block(block: &[u8]) -> (&[u8], usize, i8) {
    let Some(at_pos) = block.iter().rposition(|&b| b == b'@') else {
        return (block, 1, 0);
    };
    let inner = &block[..at_pos];
    let tail = &block[at_pos + 1..];
    let mut digits_end = 0usize;
    let mut count = 0usize;
    while digits_end < tail.len() && tail[digits_end].is_ascii_digit() {
        count = count
            .saturating_mul(10)
            .saturating_add(usize::from(tail[digits_end] - b'0'));
        digits_end += 1;
    }
    let repeat_count = if digits_end == 0 {
        1
    } else if count == 0 {
        4 // @0 means infinite loop; render 4 bounded repetitions
    } else {
        count.min(MAX_REPEAT_COUNT)
    };
    let after = &tail[digits_end..];
    let vol_step = if after.len() >= 2 && after[0].eq_ignore_ascii_case(&b'v') {
        match after[1] {
            b'+' => 1,
            b'-' => -1,
            _ => 0,
        }
    } else {
        0
    };
    (inner, repeat_count, vol_step)
}

pub(super) fn decode(bytes: &[u8]) -> Result<PcmClip, AudioDecodeError> {
    if bytes.is_empty() || bytes.len() > MAX_ENCODED_AUDIO_BYTES || !is_imelody(bytes) {
        return Err(AudioDecodeError::Invalid);
    }
    let text = String::from_utf8_lossy(bytes);
    let mut bpm = 120u16;
    let mut style = 0u8;
    let mut volume = 7u8;
    let mut melody = String::new();
    let mut in_melody = false;
    let mut saw_melody = false;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:IMELODY") {
            break;
        }
        if in_melody {
            if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
                melody.push_str(trimmed);
                continue;
            }
            in_melody = false;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key.eq_ignore_ascii_case("BEAT") {
            if let Ok(parsed) = value.parse::<u16>() {
                bpm = parsed.clamp(25, 900);
            }
        } else if key.eq_ignore_ascii_case("STYLE") {
            let v = value.to_ascii_uppercase();
            style = match v.as_str() {
                "S1" | "1" => 1,
                "S2" | "2" => 2,
                _ => 0,
            };
        } else if key.eq_ignore_ascii_case("VOLUME") {
            let digits = value.strip_prefix(['V', 'v']).unwrap_or(value);
            if let Ok(parsed) = digits.parse::<u8>() {
                volume = parsed.min(15);
            }
        } else if key.eq_ignore_ascii_case("MELODY") {
            melody.push_str(value);
            in_melody = true;
            saw_melody = true;
        }
    }

    if !saw_melody {
        return Err(AudioDecodeError::Invalid);
    }

    let mut synth = ImySynth::new(bpm, style, volume);
    synth.render_sequence(melody.as_bytes(), 0)?;
    if synth.samples.is_empty() {
        synth.samples.push(0);
    }
    Ok(PcmClip {
        rate: IMY_SAMPLE_RATE,
        channels: 1,
        samples: synth.samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_imelody_notes_keywords_and_repeats() {
        let imy = b"BEGIN:IMELODY\r\nVERSION:1.2\r\nFORMAT:CLASS1.0\r\nBEAT:400\r\nSTYLE:S1\r\nVOLUME:V15\r\nMELODY:r2backonvibeon*4e3r4*4e0vibeoff\r\nEND:IMELODY";
        assert!(is_imelody(imy));
        let clip = decode(imy).expect("decode valid iMelody");
        assert_eq!((clip.rate, clip.channels), (16_000, 1));
        assert!(clip.samples.len() > 1_000);
        let peak = clip
            .samples
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 5_000, "expected audible iMelody output, got {peak}");

        // Rest/effect-only iMelody still produces bounded valid PCM.
        let silent =
            b"BEGIN:IMELODY \r\nVERSION:1.2 \r\nMelody:(backoffr0@100)\r\nEND:IMELODY \r\n";
        let sclip = decode(silent).expect("decode rest-only iMelody");
        assert!(!sclip.samples.is_empty());

        // Deeply nested zero-sample repeat blocks must terminate quickly via step cap.
        let dos = b"BEGIN:IMELODY\r\nVERSION:1.2\r\nMELODY:(((((vibeon@16)@16)@16)@16)@16)\r\nEND:IMELODY";
        let dclip = decode(dos).expect("bounded decode on zero-sample nested repeats");
        assert!(!dclip.samples.is_empty());
        assert!(!sclip.samples.is_empty());
        assert_eq!(decode(b"NOT_IMELODY"), Err(AudioDecodeError::Invalid));
    }
}
