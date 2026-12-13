// SPDX-License-Identifier: GPL-3.0-only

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

fn basic_song(patterns: u32, count: u32) -> Vec<u8> {
    song_with_style(patterns, count, true)
}

fn song_with_style(patterns: u32, count: u32, style: bool) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.push(2, 8);
    w.push(0x4a, 8);
    w.push(0x1d, 7);
    w.push(1, 3);
    w.push(0, 4); // Empty title
    w.push(patterns, 8);
    w.push(0, 9);
    w.push(count, 8);
    w.push(4, 3);
    w.push(16, 5); // 160 BPM
    w.push(2, 3);
    w.push(0, 2); // A4 = 440 Hz
    if style {
        w.push(3, 3);
        w.push(0, 2);
    } // Natural
    w.push(5, 3);
    w.push(9, 4);
    for (pitch, duration) in [(10, 2), (0, 3), (10, 3)] {
        w.push(1, 3);
        w.push(pitch, 4);
        w.push(duration, 3);
        w.push(0, 2);
    }
    let mut bytes = w.finish();
    bytes.push(0); // Aligned command end
    bytes
}

#[test]
fn ota_final_padding_after_complete_notes_preserves_timing_pitch_and_volume() {
    let reference = decode(&basic_song(1, 7)).unwrap();
    assert_eq!(reference.duration(), 750_000_000);
    assert_eq!(reference.samples.len(), 12_000);
    let samples = &reference.samples;
    let rising = samples[400..5200]
        .windows(2)
        .filter(|w| w[0] <= 0 && w[1] > 0)
        .count();
    assert!((131..=133).contains(&rising)); // 440 Hz over 300 ms
    let peak = samples.iter().map(|v| v.unsigned_abs()).max().unwrap();
    // 9/15 gain on the buzzer wave 1.3 sin(x) - 0.6 sin(x)^3.
    let peak_sine = (1.3_f64 / 1.8).sqrt();
    let predicted = 9600.0 * (1.3 * peak_sine - 0.6 * peak_sine.powi(3));
    assert!((f64::from(peak) - predicted).abs() < 2.0, "peak={peak}");
    assert!(samples[5400..9000].iter().all(|&s| s == 0));
    assert!(samples[9000..11700].iter().any(|&s| s != 0));
    assert!(samples[11700..].iter().all(|&s| s == 0));
    let overcounted = decode(&basic_song(1, 13)).unwrap();
    assert_eq!(overcounted, reference);
}

#[test]
fn ota_overcount_needs_a_final_pattern_and_an_intact_aligned_terminator() {
    let data = basic_song(1, 13);
    let last = data.len() - 1;
    for (index, mask) in [(last, 1), (last - 1, 1), (last - 1, 2), (last - 1, 14)] {
        let mut invalid = data.clone();
        invalid[index] |= mask;
        assert_eq!(decode(&invalid), Err(AudioDecodeError::Invalid));
    }
    assert_eq!(decode(&data[..last]), Err(AudioDecodeError::Invalid));
    assert_eq!(decode(&basic_song(2, 13)), Err(AudioDecodeError::Invalid));
    // Omitting style leaves one padding bit. Reading a zero ID must
    // not consume part of the end marker even with an extra zero byte.
    let mut crossed = song_with_style(1, 13, false);
    crossed.push(0);
    assert_eq!(decode(&crossed), Err(AudioDecodeError::Invalid));
    let mut extra = data;
    extra.push(0);
    assert_eq!(decode(&extra), Err(AudioDecodeError::Invalid));
}

fn scale_led_song(prefix: u32, extra_bits: u8, declared: u32) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.push(2, 8);
    w.push(0x4a, 8);
    w.push(0x1d, 7);
    w.push(1, 3);
    w.push(0, 4);
    w.push(1, 8);
    w.push(0, 9);
    w.push(declared, 8);
    w.push(prefix, extra_bits);
    w.push(2, 3);
    w.push(0, 2); // Scale 1
    w.push(5, 3);
    w.push(6, 4);
    w.push(4, 3);
    w.push(16, 5); // 160 bpm
    for pitch in [10, 0, 10] {
        w.push(1, 3);
        w.push(pitch, 4);
        w.push(2, 3);
        w.push(0, 2);
    }
    let mut data = w.finish();
    data.push(0);
    data
}

#[test]
fn ota_leading_zero_pair_requires_the_entire_scale_led_pattern() {
    let valid = decode(&scale_led_song(0, 0, 6)).unwrap();
    let padded = decode(&scale_led_song(0, 2, 6)).unwrap();
    assert_eq!(padded, valid);
    assert_eq!(padded.samples.len(), 18_000);
    assert!(padded.samples[6000..12_000].iter().all(|&s| s == 0));
    assert_eq!(padded.samples[..6000], padded.samples[12000..]);
    assert!(padded.samples.iter().any(|&s| s > 4000));

    let mut no_end = scale_led_song(0, 2, 6);
    no_end.pop();
    let mut extra = scale_led_song(0, 2, 6);
    extra.push(0);
    for bad in [
        no_end,
        extra,
        scale_led_song(0, 2, 5),
        scale_led_song(0, 2, 7),
        scale_led_song(0, 3, 6),
    ] {
        assert_eq!(decode(&bad), Err(AudioDecodeError::Invalid));
    }
}

fn paired_song(controls: &[u32], count: u32, pitch: u32) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.push(2, 8);
    w.push(0x4a, 8);
    w.push(0x1d, 7);
    w.push(1, 3);
    w.push(0, 4);
    w.push(1, 8);
    w.push(0, 9);
    w.push(count, 8);
    w.push(4, 3);
    w.push(16, 5);
    for &control in controls {
        w.push(control, 5);
        w.push(1, 3);
        w.push(pitch, 4);
        w.push(4, 3);
        w.push(0, 2);
    }
    let mut data = w.finish();
    data.push(0);
    data
}

#[test]
fn ota_all_ones_control_preserves_scale_only_between_complete_paired_notes() {
    let data = paired_song(&[8, 31, 31, 9], 9, 10);
    let valid = decode(&paired_song(&[8, 8, 8, 9], 9, 10)).unwrap();
    let clip = decode(&data).unwrap();
    assert_eq!(clip, valid);
    assert_eq!(clip.samples.len(), 6000);
    let crossings = |s: &[i16]| s.windows(2).filter(|v| v[0] <= 0 && v[1] > 0).count();
    for note in clip.samples[..4500].as_chunks::<1500>().0 {
        assert_eq!(crossings(&note[100..1300]), 33);
    }
    assert_eq!(crossings(&clip.samples[4600..5800]), 66);
    let mut bad_end = data.clone();
    *bad_end.last_mut().unwrap() = 1;
    for bad in [
        bad_end,
        data[..data.len() - 1].to_vec(),
        paired_song(&[31, 8], 5, 10),
        paired_song(&[8, 30], 5, 10),
        paired_song(&[8, 31], 4, 10),
        paired_song(&[8, 31], 6, 10),
        paired_song(&[8, 31], 5, 13),
        paired_song(&[8, 31, 13], 7, 10),
    ] {
        assert_eq!(decode(&bad), Err(AudioDecodeError::Invalid));
    }
}

#[test]
fn ota_does_not_guess_an_incomplete_last_note_or_skip_internal_zero_runs() {
    // Both final notes have the same first nine bits. The missing bits
    // distinguish a quarter from an eighth note, even after repeated quarters.
    let song = |duration| {
        let mut w = BitWriter::new();
        w.push(2, 8);
        w.push(0x4a, 8);
        w.push(0x1d, 7);
        w.push(1, 3);
        w.push(0, 4);
        w.push(1, 8);
        w.push(0, 9);
        w.push(4, 8);
        w.push(4, 3);
        w.push(16, 5);
        for length in [2, 2, duration] {
            w.push(1, 3);
            w.push(10, 4);
            w.push(length, 3);
            w.push(0, 2);
        }
        w.finish()
    };
    let quarter = song(2);
    let eighth = song(3);
    assert_ne!(
        decode(&quarter).unwrap().duration(),
        decode(&eighth).unwrap().duration()
    );
    let partial = &quarter[..quarter.len() - 1];
    assert_eq!(partial, &eighth[..eighth.len() - 1]);
    assert_eq!(decode(partial), Err(AudioDecodeError::Invalid));

    let mut gap = temporary_song(1, 3);
    gap.push(0, 24);
    gap.push(1, 3);
    gap.push(10, 4);
    gap.push(4, 3);
    gap.push(0, 2);
    assert_eq!(decode(&gap.finish()), Err(AudioDecodeError::Invalid));
    assert_eq!(decode(&[0; 64]), Err(AudioDecodeError::Invalid));
}
