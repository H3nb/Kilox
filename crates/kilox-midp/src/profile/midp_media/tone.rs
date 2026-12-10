// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room JSR-135 ToneControl sequence parser and PCM tone synthesizer.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_host::audio::{AudioDecodeError, PcmClip, MAX_DECODED_AUDIO_BYTES};

pub(super) const TONE_SAMPLE_RATE: u32 = 16_000;
pub(super) const MAX_TONE_MS: i32 = 4_000;
const MAX_SEQUENCE_SAMPLES: usize = 16_000 * 120; // Cap synthesized sequence at 120 seconds.
const MAX_BLOCKS: usize = 128;

const SILENCE: i8 = -1;
const VERSION: i8 = -2;
const TEMPO: i8 = -3;
const RESOLUTION: i8 = -4;
const BLOCK_START: i8 = -5;
const BLOCK_END: i8 = -6;
const PLAY_BLOCK: i8 = -7;
const SET_VOLUME: i8 = -8;
const REPEAT: i8 = -9;

pub(super) fn tone_sample_count(duration_ms: i32) -> usize {
    if duration_ms <= 0 {
        return 0;
    }
    let clamped = duration_ms.min(MAX_TONE_MS) as usize;
    ((clamped * TONE_SAMPLE_RATE as usize) / 1_000).max(1)
}

/// Synthesizes a single MIDI note (`0..=127`) as 16 kHz mono 16-bit PCM.
pub(super) fn synthesize_midi_note(
    note: i32,
    duration_ms: i32,
) -> Result<PcmClip, AudioDecodeError> {
    if !(0..=127).contains(&note) || duration_ms <= 0 {
        return Err(AudioDecodeError::Invalid);
    }
    let freq_hz = 440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0);
    synthesize_tone_hz(freq_hz, tone_sample_count(duration_ms))
}

/// Synthesizes an explicit frequency in Hz (used by Nokia `Sound(int freq, long duration)`).
pub(super) fn synthesize_frequency_tone(
    freq_hz: i32,
    duration_ms: i64,
) -> Result<PcmClip, AudioDecodeError> {
    if freq_hz < 0 || duration_ms <= 0 {
        return Err(AudioDecodeError::Invalid);
    }
    let clamped_ms = duration_ms.min(i64::from(MAX_TONE_MS)) as i32;
    let count = tone_sample_count(clamped_ms);
    if freq_hz == 0 {
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| AudioDecodeError::AllocationFailed)?;
        samples.resize(count, 0);
        return Ok(PcmClip {
            rate: TONE_SAMPLE_RATE,
            channels: 1,
            samples: samples.into_boxed_slice(),
        });
    }
    synthesize_tone_hz(f64::from(freq_hz), count)
}

fn synthesize_tone_hz(freq_hz: f64, sample_count: usize) -> Result<PcmClip, AudioDecodeError> {
    if sample_count == 0 || sample_count.saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let fade_samples = (TONE_SAMPLE_RATE as usize / 200)
        .max(1)
        .min(sample_count / 2);
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_count)
        .map_err(|_| AudioDecodeError::AllocationFailed)?;
    for index in 0..sample_count {
        let phase = (index as f64) * freq_hz / f64::from(TONE_SAMPLE_RATE);
        let wave = (std::f64::consts::TAU * phase).sin();
        let env = if fade_samples == 0 {
            1.0
        } else if index < fade_samples {
            index as f64 / fade_samples as f64
        } else if sample_count - 1 - index < fade_samples {
            (sample_count - 1 - index) as f64 / fade_samples as f64
        } else {
            1.0
        };
        samples.push((wave * env * 19_000.0) as i16);
    }
    Ok(PcmClip {
        rate: TONE_SAMPLE_RATE,
        channels: 1,
        samples: samples.into_boxed_slice(),
    })
}

#[derive(Clone, Copy)]
enum ToneEvent {
    Note { note: i8, duration: u8 },
    Volume(u8),
}

/// Validates and renders a JSR-135 `ToneControl` byte sequence into 16 kHz mono 16-bit PCM.
pub(super) fn decode_sequence(sequence: &[i8]) -> Result<PcmClip, AudioDecodeError> {
    if sequence.len() < 2 || !sequence.len().is_multiple_of(2) {
        return Err(AudioDecodeError::Invalid);
    }
    if sequence[0] != VERSION || sequence[1] != 1 {
        return Err(AudioDecodeError::Invalid);
    }
    let mut pos = 2usize;
    let mut tempo: u32 = 30; // Default: 120 BPM (tempo * 4)
    let mut resolution: u32 = 64; // Default: 1/64 note

    if sequence.get(pos) == Some(&TEMPO) {
        let value = *sequence.get(pos + 1).ok_or(AudioDecodeError::Invalid)?;
        if value < 5 {
            return Err(AudioDecodeError::Invalid);
        }
        tempo = value as u32;
        pos += 2;
    }
    if sequence.get(pos) == Some(&RESOLUTION) {
        let value = *sequence.get(pos + 1).ok_or(AudioDecodeError::Invalid)?;
        if value < 1 {
            return Err(AudioDecodeError::Invalid);
        }
        resolution = value as u32;
        pos += 2;
    }

    let mut blocks: [Option<Vec<ToneEvent>>; MAX_BLOCKS] = [const { None }; MAX_BLOCKS];
    let mut current_block: Option<(usize, Vec<ToneEvent>)> = None;
    let mut timeline: Vec<ToneEvent> = Vec::new();

    while pos < sequence.len() {
        let ev = sequence[pos];
        let val = sequence[pos + 1];
        pos += 2;
        match ev {
            VERSION | TEMPO | RESOLUTION => return Err(AudioDecodeError::Invalid),
            BLOCK_START => {
                if current_block.is_some() || val < 0 {
                    return Err(AudioDecodeError::Invalid);
                }
                current_block = Some((val as usize, Vec::new()));
            }
            BLOCK_END => {
                let Some((id, events)) = current_block.take() else {
                    return Err(AudioDecodeError::Invalid);
                };
                if val < 0 || val as usize != id {
                    return Err(AudioDecodeError::Invalid);
                }
                blocks[id] = Some(events);
            }
            PLAY_BLOCK => {
                if current_block.is_some() || val < 0 {
                    return Err(AudioDecodeError::Invalid);
                }
                let Some(block_events) = &blocks[val as usize] else {
                    return Err(AudioDecodeError::Invalid);
                };
                timeline.extend_from_slice(block_events);
            }
            SET_VOLUME => {
                if !(0..=100).contains(&val) {
                    return Err(AudioDecodeError::Invalid);
                }
                let target = match &mut current_block {
                    Some((_, events)) => events,
                    None => &mut timeline,
                };
                target.push(ToneEvent::Volume(val as u8));
            }
            REPEAT => {
                if val < 2 || pos + 2 > sequence.len() {
                    return Err(AudioDecodeError::Invalid);
                }
                let note = sequence[pos];
                let dur = sequence[pos + 1];
                pos += 2;
                if note < SILENCE || dur < 1 {
                    return Err(AudioDecodeError::Invalid);
                }
                let target = match &mut current_block {
                    Some((_, events)) => events,
                    None => &mut timeline,
                };
                for _ in 0..(val as usize) {
                    target.push(ToneEvent::Note {
                        note,
                        duration: dur as u8,
                    });
                }
            }
            note if note >= SILENCE => {
                if val < 1 {
                    return Err(AudioDecodeError::Invalid);
                }
                let target = match &mut current_block {
                    Some((_, events)) => events,
                    None => &mut timeline,
                };
                target.push(ToneEvent::Note {
                    note,
                    duration: val as u8,
                });
            }
            _ => return Err(AudioDecodeError::Invalid),
        }
    }
    if current_block.is_some() {
        return Err(AudioDecodeError::Invalid);
    }

    // Duration of 1 unit = 60.0 / (tempo * resolution) seconds (since BPM = tempo * 4, whole note = 4 beats = 240/BPM = 60/tempo).
    let unit_secs = 60.0 / (f64::from(tempo) * f64::from(resolution));
    let mut volume = 100u8;
    let mut samples: Vec<i16> = Vec::new();

    for event in timeline {
        match event {
            ToneEvent::Volume(v) => volume = v,
            ToneEvent::Note { note, duration } => {
                let secs = unit_secs * f64::from(duration);
                let count = ((secs * f64::from(TONE_SAMPLE_RATE)).round() as usize).max(1);
                let remaining = MAX_SEQUENCE_SAMPLES.saturating_sub(samples.len());
                if remaining == 0 {
                    break;
                }
                let count = count.min(remaining);
                if samples.len().saturating_add(count).saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
                    return Err(AudioDecodeError::Invalid);
                }
                samples
                    .try_reserve(count)
                    .map_err(|_| AudioDecodeError::AllocationFailed)?;

                if note == SILENCE || volume == 0 {
                    samples.resize(samples.len() + count, 0);
                    continue;
                }
                let freq_hz = 440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0);
                let amp = (f64::from(volume) / 100.0) * 19_000.0;
                let gate = (count * 95 / 100).max(1);
                let fade = (TONE_SAMPLE_RATE as usize / 250).max(1).min(gate / 2);
                for i in 0..count {
                    if i >= gate {
                        samples.push(0);
                        continue;
                    }
                    let phase = (i as f64) * freq_hz / f64::from(TONE_SAMPLE_RATE);
                    let wave = (std::f64::consts::TAU * phase).sin();
                    let env = if fade == 0 {
                        1.0
                    } else if i < fade {
                        i as f64 / fade as f64
                    } else if gate - 1 - i < fade {
                        (gate - 1 - i) as f64 / fade as f64
                    } else {
                        1.0
                    };
                    samples.push((wave * env * amp) as i16);
                }
            }
        }
    }

    if samples.is_empty() {
        // Valid empty/metadata-only sequence produces minimal 1-sample silence so duration > 0.
        samples.push(0);
    }
    Ok(PcmClip {
        rate: TONE_SAMPLE_RATE,
        channels: 1,
        samples: samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_tone_control_sequence_with_blocks_and_repeats() {
        let seq: [i8; 22] = [
            VERSION,
            1,
            TEMPO,
            30,
            RESOLUTION,
            16,
            BLOCK_START,
            0,
            60,
            4,
            SILENCE,
            2,
            BLOCK_END,
            0,
            SET_VOLUME,
            80,
            PLAY_BLOCK,
            0,
            REPEAT,
            2,
            69,
            4,
        ];
        let clip = decode_sequence(&seq).expect("valid tone sequence");
        assert_eq!((clip.rate, clip.channels), (16_000, 1));
        // 16 units at 120 BPM (tempo=30, res=16 -> 1 unit = 0.125s): (4 + 2 + 2*4) = 14 units = 1.75s
        assert!((clip.duration() as i64 - 1_750_000_000).abs() < 5_000_000);
        let peak = clip
            .samples
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 10_000);

        // Invalid version rejected
        assert_eq!(
            decode_sequence(&[VERSION, 2, 60, 4]),
            Err(AudioDecodeError::Invalid)
        );
        // Unclosed block rejected
        assert_eq!(
            decode_sequence(&[VERSION, 1, BLOCK_START, 0, 60, 4]),
            Err(AudioDecodeError::Invalid)
        );
    }
}
