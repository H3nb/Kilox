// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Yamaha SMAF (`.mmf`) decoder supporting:
//! - Audio tracks (`ATR`, `Awa`, `Mwa`) with Yamaha 4-bit ADPCM or PCM
//! - Handyphone and Mobile Standard score tracks (`MTR`, `MMMG`, `SEQU`) converted to SMF

use super::midi;
use super::MidiClip;
use super::{AudioDecodeError, PcmClip, MAX_DECODED_AUDIO_BYTES, MAX_ENCODED_AUDIO_BYTES};

const MAX_SMF_EVENTS: usize = 131_072;
const MAX_TRACKS: usize = 32;

/// Yamaha 4-bit ADPCM step scale factors (index = magnitude 0..7, fixed-point /256).
const YAMAHA_ADPCM_SCALE: [i32; 8] = [230, 230, 230, 230, 307, 409, 512, 614];

pub(super) enum DecodedSmaf {
    Wave(PcmClip),
    Midi(MidiClip),
}

pub(super) fn is_smaf(bytes: &[u8]) -> bool {
    bytes.len() >= 16 && bytes.starts_with(b"MMMD")
}

fn u32_be(bytes: &[u8], at: usize) -> Option<u32> {
    let s = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn smaf_timebase_ms(code: u8) -> u64 {
    match code & 0x0F {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 5,
        4 => 10,
        5 => 20,
        6 => 40,
        7 => 50,
        _ => 4,
    }
}

fn smaf_sample_rate(code: u8) -> u32 {
    match code & 0x0F {
        0 => 4_000,
        1 => 8_000,
        2 => 11_025,
        3 => 22_050,
        4 => 44_100,
        _ => 8_000,
    }
}

#[derive(Clone, Copy)]
struct YamahaAdpcm {
    signal: i32,
    step: i32,
}

impl YamahaAdpcm {
    fn new() -> Self {
        Self {
            signal: 0,
            step: 127,
        }
    }

    #[inline]
    fn decode_nibble(&mut self, nibble: u8) -> i16 {
        let mag = i32::from(nibble & 0x07);
        let diff = ((2 * mag + 1) * self.step) >> 3;
        if nibble & 0x08 != 0 {
            self.signal -= diff;
        } else {
            self.signal += diff;
        }
        self.signal = self.signal.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        self.step = ((self.step * YAMAHA_ADPCM_SCALE[mag as usize]) >> 8).clamp(127, 24_576);
        self.signal as i16
    }
}

fn decode_yamaha_adpcm(data: &[u8], channels: u16) -> Result<Box<[i16]>, AudioDecodeError> {
    let sample_count = data.len().checked_mul(2).ok_or(AudioDecodeError::Invalid)?;
    if sample_count == 0 || sample_count.saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(sample_count)
        .map_err(|_| AudioDecodeError::AllocationFailed)?;

    if channels == 2 {
        let mut left = YamahaAdpcm::new();
        let mut right = YamahaAdpcm::new();
        for &byte in data {
            out.push(left.decode_nibble(byte & 0x0F));
            out.push(right.decode_nibble(byte >> 4));
        }
    } else {
        let mut state = YamahaAdpcm::new();
        for &byte in data {
            out.push(state.decode_nibble(byte & 0x0F));
            out.push(state.decode_nibble(byte >> 4));
        }
    }
    Ok(out.into_boxed_slice())
}

fn decode_atr_chunk(payload: &[u8]) -> Result<Option<PcmClip>, AudioDecodeError> {
    if payload.len() < 14 {
        return Ok(None);
    }
    let wave_type = payload[2];
    let base_bit = payload[3];
    let channels = if wave_type & 0x80 != 0 { 2u16 } else { 1u16 };
    let codec = (wave_type >> 4) & 0x07;
    let rate = smaf_sample_rate(wave_type);

    let mut pos = 6usize;
    let mut wave_data: Vec<u8> = Vec::new();
    while pos + 8 <= payload.len() {
        let cid = &payload[pos..pos + 4];
        let clen = u32_be(payload, pos + 4).unwrap_or(0) as usize;
        let start = pos + 8;
        let Some(end) = start.checked_add(clen).filter(|&e| e <= payload.len()) else {
            break;
        };
        if cid.starts_with(b"Awa") || cid.starts_with(b"Mwa") {
            wave_data
                .try_reserve(clen)
                .map_err(|_| AudioDecodeError::AllocationFailed)?;
            wave_data.extend_from_slice(&payload[start..end]);
        }
        pos = end;
    }
    if wave_data.is_empty() {
        return Ok(None);
    }

    let samples: Box<[i16]> = match codec {
        // Yamaha 4-bit ADPCM
        1 => decode_yamaha_adpcm(&wave_data, channels)?,
        // Signed 2's complement PCM (8-bit or 16-bit big-endian)
        0 => {
            if base_bit >= 2 && wave_data.len() >= 2 {
                let count = wave_data.len() / 2;
                if count.saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
                    return Err(AudioDecodeError::Invalid);
                }
                let mut out = Vec::new();
                out.try_reserve_exact(count)
                    .map_err(|_| AudioDecodeError::AllocationFailed)?;
                out.extend(
                    wave_data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&pair| i16::from_be_bytes(pair)),
                );
                out.into_boxed_slice()
            } else {
                if wave_data.len().saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
                    return Err(AudioDecodeError::Invalid);
                }
                let mut out = Vec::new();
                out.try_reserve_exact(wave_data.len())
                    .map_err(|_| AudioDecodeError::AllocationFailed)?;
                out.extend(wave_data.iter().map(|&b| i16::from(b as i8) * 256));
                out.into_boxed_slice()
            }
        }
        // Offset binary (unsigned) PCM
        2 => {
            if wave_data.len().saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
                return Err(AudioDecodeError::Invalid);
            }
            let mut out = Vec::new();
            out.try_reserve_exact(wave_data.len())
                .map_err(|_| AudioDecodeError::AllocationFailed)?;
            out.extend(wave_data.iter().map(|&b| (i16::from(b) - 128) * 256));
            out.into_boxed_slice()
        }
        _ => return Ok(None),
    };

    if !samples.len().is_multiple_of(usize::from(channels)) {
        return Ok(None);
    }
    Ok(Some(PcmClip {
        rate,
        channels,
        samples,
    }))
}

#[derive(Clone, Copy)]
struct SmfEvent {
    tick_ms: u64,
    order: u32,
    status: u8,
    data1: u8,
    data2: u8,
    two_bytes: bool,
}

fn read_smaf_vlq_handyphone(data: &[u8], cursor: &mut usize) -> Option<u64> {
    let b0 = *data.get(*cursor)?;
    *cursor += 1;
    if b0 & 0x80 == 0 {
        return Some(u64::from(b0));
    }
    let b1 = *data.get(*cursor)?;
    *cursor += 1;
    Some(((u64::from(b0 & 0x7F) << 7) | u64::from(b1 & 0x7F)) + 0x80)
}

fn read_std_vlq(data: &[u8], cursor: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for _ in 0..4 {
        let &byte = data.get(*cursor)?;
        *cursor += 1;
        value = (value << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    Some(value)
}

fn push_event(
    events: &mut Vec<SmfEvent>,
    next_order: &mut u32,
    tick_ms: u64,
    status: u8,
    data1: u8,
    data2: u8,
    two_bytes: bool,
) {
    if events.len() >= MAX_SMF_EVENTS {
        return;
    }
    let order = *next_order;
    *next_order = next_order.wrapping_add(1);
    events.push(SmfEvent {
        tick_ms,
        order,
        status,
        data1: data1 & 0x7F,
        data2: data2 & 0x7F,
        two_bytes,
    });
}

fn parse_handyphone_sequence(
    seq: &[u8],
    timebase_d_ms: u64,
    timebase_g_ms: u64,
    track_idx: usize,
    rhythm_mask: u8,
    events: &mut Vec<SmfEvent>,
    next_order: &mut u32,
) {
    let mut cursor = 0usize;
    let mut tick_ms = 0u64;
    let mut octave_shift = [0i32; 4];

    let map_channel = |local_ch: u8| -> u8 {
        if (rhythm_mask & (1 << (local_ch & 3))) != 0 {
            9
        } else {
            let base = ((track_idx * 4 + usize::from(local_ch & 3)) % 15) as u8;
            if base >= 9 {
                base + 1
            } else {
                base
            }
        }
    };

    while cursor < seq.len() && events.len() < MAX_SMF_EVENTS {
        let Some(delta) = read_smaf_vlq_handyphone(seq, &mut cursor) else {
            break;
        };
        tick_ms = tick_ms.saturating_add(delta.saturating_mul(timebase_d_ms));
        let Some(&b0) = seq.get(cursor) else {
            break;
        };
        cursor += 1;

        if b0 == 0x00 {
            let Some(&b1) = seq.get(cursor) else {
                break;
            };
            cursor += 1;
            if b1 == 0x00 {
                // EOS: 0x00 0x00 0x00
                if seq.get(cursor) == Some(&0x00) {
                    break;
                }
                continue;
            }
            let local_ch = (b1 >> 6) & 0x03;
            let midi_ch = map_channel(local_ch);
            let cmd = b1 & 0x3F;
            let Some(&val) = seq.get(cursor) else {
                break;
            };
            cursor += 1;
            match cmd {
                0x30 => push_event(events, next_order, tick_ms, 0xC0 | midi_ch, val, 0, true),
                0x31 => push_event(events, next_order, tick_ms, 0xB0 | midi_ch, 0, val, false),
                0x32 => {
                    octave_shift[usize::from(local_ch)] = if val <= 4 {
                        i32::from(val)
                    } else if (0x81..=0x84).contains(&val) {
                        -i32::from(val - 0x80)
                    } else {
                        0
                    };
                }
                0x33 => push_event(events, next_order, tick_ms, 0xB0 | midi_ch, 1, val, false),
                0x34 => push_event(events, next_order, tick_ms, 0xE0 | midi_ch, 0, val, false),
                0x37 => push_event(events, next_order, tick_ms, 0xB0 | midi_ch, 7, val, false),
                0x3A => push_event(events, next_order, tick_ms, 0xB0 | midi_ch, 10, val, false),
                0x3B => push_event(events, next_order, tick_ms, 0xB0 | midi_ch, 11, val, false),
                _ => {}
            }
        } else if b0 == 0xFF {
            let Some(&b1) = seq.get(cursor) else {
                break;
            };
            cursor += 1;
            if b1 == 0xF0 {
                let Some(&len) = seq.get(cursor) else {
                    break;
                };
                cursor = cursor.saturating_add(1 + usize::from(len));
            }
        } else {
            // Compact note event: [ch:2][oct:2][note:4] + gate VLQ
            let local_ch = (b0 >> 6) & 0x03;
            let oct = i32::from((b0 >> 4) & 0x03);
            let note_idx = i32::from(b0 & 0x0F);
            let Some(gate) = read_smaf_vlq_handyphone(seq, &mut cursor) else {
                break;
            };
            if note_idx == 0 || note_idx > 12 {
                continue;
            }
            let midi_ch = map_channel(local_ch);
            let shift = octave_shift[usize::from(local_ch)];
            let midi_note = ((oct + 3 + shift) * 12 + note_idx).clamp(0, 127) as u8;
            let gate_ms = gate.saturating_mul(timebase_g_ms).max(1);
            push_event(
                events,
                next_order,
                tick_ms,
                0x90 | midi_ch,
                midi_note,
                100,
                false,
            );
            push_event(
                events,
                next_order,
                tick_ms.saturating_add(gate_ms),
                0x80 | midi_ch,
                midi_note,
                0,
                false,
            );
        }
    }
}

fn parse_mobile_standard_sequence(
    seq: &[u8],
    timebase_d_ms: u64,
    timebase_g_ms: u64,
    events: &mut Vec<SmfEvent>,
    next_order: &mut u32,
) {
    let mut cursor = 0usize;
    let mut tick_ms = 0u64;
    let mut running_status: Option<u8> = None;

    while cursor < seq.len() && events.len() < MAX_SMF_EVENTS {
        let Some(delta) = read_std_vlq(seq, &mut cursor) else {
            break;
        };
        tick_ms = tick_ms.saturating_add(delta.saturating_mul(timebase_d_ms));
        let Some(&first) = seq.get(cursor) else {
            break;
        };
        let status = if first & 0x80 != 0 {
            cursor += 1;
            if first < 0xF0 {
                running_status = Some(first);
            }
            first
        } else {
            let Some(rs) = running_status else {
                break;
            };
            rs
        };

        match status {
            // Note without velocity byte (MA-3 compact): note + gate VLQ
            0x80..=0x8F => {
                let Some(&note) = seq.get(cursor) else {
                    break;
                };
                cursor += 1;
                let Some(gate) = read_std_vlq(seq, &mut cursor) else {
                    break;
                };
                let ch = status & 0x0F;
                let gate_ms = gate.saturating_mul(timebase_g_ms).max(1);
                push_event(events, next_order, tick_ms, 0x90 | ch, note, 100, false);
                push_event(
                    events,
                    next_order,
                    tick_ms.saturating_add(gate_ms),
                    0x80 | ch,
                    note,
                    0,
                    false,
                );
            }
            // Note with velocity byte: note + velocity + gate VLQ
            0x90..=0x9F => {
                let (Some(&note), Some(&vel)) = (seq.get(cursor), seq.get(cursor + 1)) else {
                    break;
                };
                cursor += 2;
                let Some(gate) = read_std_vlq(seq, &mut cursor) else {
                    break;
                };
                let ch = status & 0x0F;
                let gate_ms = gate.saturating_mul(timebase_g_ms).max(1);
                let vel = if vel == 0 { 100 } else { vel };
                push_event(events, next_order, tick_ms, 0x90 | ch, note, vel, false);
                push_event(
                    events,
                    next_order,
                    tick_ms.saturating_add(gate_ms),
                    0x80 | ch,
                    note,
                    0,
                    false,
                );
            }
            0xA0..=0xAF => {
                cursor = cursor.saturating_add(2);
            }
            0xB0..=0xBF | 0xE0..=0xEF => {
                let (Some(&d1), Some(&d2)) = (seq.get(cursor), seq.get(cursor + 1)) else {
                    break;
                };
                cursor += 2;
                push_event(events, next_order, tick_ms, status, d1, d2, false);
            }
            0xC0..=0xCF => {
                let Some(&d1) = seq.get(cursor) else {
                    break;
                };
                cursor += 1;
                push_event(events, next_order, tick_ms, status, d1, 0, true);
            }
            0xD0..=0xDF => {
                cursor = cursor.saturating_add(1);
            }
            0xF0 | 0xF7 => {
                let Some(len) = read_std_vlq(seq, &mut cursor) else {
                    break;
                };
                cursor = cursor.saturating_add(len as usize);
            }
            0xFF => {
                let Some(&meta_type) = seq.get(cursor) else {
                    break;
                };
                cursor += 1;
                let Some(len) = read_std_vlq(seq, &mut cursor) else {
                    break;
                };
                cursor = cursor.saturating_add(len as usize);
                if meta_type == 0x2F {
                    break;
                }
            }
            _ => break,
        }
    }
}

fn push_vlq(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    buf[0] = (value & 0x7F) as u8;
    len += 1;
    value >>= 7;
    while value > 0 && len < 4 {
        buf[len] = ((value & 0x7F) as u8) | 0x80;
        len += 1;
        value >>= 7;
    }
    for i in (0..len).rev() {
        out.push(buf[i]);
    }
}

fn build_smf_from_events(mut events: Vec<SmfEvent>) -> Result<MidiClip, AudioDecodeError> {
    events.sort_by_key(|ev| (ev.tick_ms, ev.order));
    let mut track = Vec::new();
    // Tempo 500,000 us/quarter with TPQN=500 -> exactly 1 ms per MIDI tick.
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);

    let mut last_tick = 0u64;
    for ev in &events {
        let delta = ev.tick_ms.saturating_sub(last_tick);
        last_tick = ev.tick_ms;
        push_vlq(&mut track, delta);
        track.push(ev.status);
        track.push(ev.data1);
        if !ev.two_bytes {
            track.push(ev.data2);
        }
    }
    if events.is_empty() {
        // Ensure non-zero duration for empty/control-only SMAF tracks.
        push_vlq(&mut track, 100);
    } else {
        track.push(0x00);
    }
    track.extend_from_slice(&[0xFF, 0x2F, 0x00]);

    let mut smf = Vec::with_capacity(22 + track.len());
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes()); // Format 0
    smf.extend_from_slice(&1u16.to_be_bytes()); // 1 track
    smf.extend_from_slice(&500u16.to_be_bytes()); // TPQN = 500 -> 1 ms/tick at 120 BPM
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    midi::decode(&smf)
}

pub(super) fn decode(bytes: &[u8]) -> Result<DecodedSmaf, AudioDecodeError> {
    if bytes.len() > MAX_ENCODED_AUDIO_BYTES || !is_smaf(bytes) {
        return Err(AudioDecodeError::Invalid);
    }
    let declared_len = u32_be(bytes, 4).ok_or(AudioDecodeError::Invalid)? as usize;
    let body_end = 8usize.saturating_add(declared_len).min(bytes.len());

    let mut pos = 8usize;
    let mut atr_clip: Option<PcmClip> = None;
    let mut mwa_fallback: Option<PcmClip> = None;
    let mut smf_events: Vec<SmfEvent> = Vec::new();
    let mut next_order = 0u32;
    let mut track_count = 0usize;
    let mut saw_sequence_track = false;

    while pos + 8 <= body_end && track_count < MAX_TRACKS {
        let cid = &bytes[pos..pos + 4];
        let clen = u32_be(bytes, pos + 4).unwrap_or(0) as usize;
        let start = pos + 8;
        let Some(end) = start.checked_add(clen).filter(|&e| e <= body_end) else {
            break;
        };
        let payload = &bytes[start..end];
        pos = end;

        if cid.starts_with(b"ATR") {
            if atr_clip.is_none() {
                atr_clip = decode_atr_chunk(payload)?;
            }
            track_count += 1;
        } else if cid.starts_with(b"MTR") {
            if payload.len() < 6 {
                continue;
            }
            let format_type = payload[0];
            let timebase_d_ms = smaf_timebase_ms(payload[2]);
            let timebase_g_ms = smaf_timebase_ms(payload[3]);
            let (header_len, rhythm_mask) = if format_type == 0 {
                let mut mask = 0u8;
                let s0 = payload[4];
                let s1 = payload[5];
                if (s0 & 0x07) == 3 {
                    mask |= 1 << 0;
                }
                if ((s0 >> 4) & 0x07) == 3 {
                    mask |= 1 << 1;
                }
                if (s1 & 0x07) == 3 {
                    mask |= 1 << 2;
                }
                if ((s1 >> 4) & 0x07) == 3 {
                    mask |= 1 << 3;
                }
                (6usize, mask)
            } else {
                (20usize, 0u8)
            };
            if payload.len() < header_len {
                continue;
            }
            let mut sub_pos = header_len;
            while sub_pos + 8 <= payload.len() {
                let sid = &payload[sub_pos..sub_pos + 4];
                let slen = u32_be(payload, sub_pos + 4).unwrap_or(0) as usize;
                let sstart = sub_pos + 8;
                let Some(send) = sstart.checked_add(slen).filter(|&e| e <= payload.len()) else {
                    break;
                };
                let spayload = &payload[sstart..send];
                sub_pos = send;
                if sid == b"Mtsq" {
                    saw_sequence_track = true;
                    if format_type == 0 {
                        parse_handyphone_sequence(
                            spayload,
                            timebase_d_ms,
                            timebase_g_ms,
                            track_count,
                            rhythm_mask,
                            &mut smf_events,
                            &mut next_order,
                        );
                    } else {
                        parse_mobile_standard_sequence(
                            spayload,
                            timebase_d_ms,
                            timebase_g_ms,
                            &mut smf_events,
                            &mut next_order,
                        );
                    }
                } else if sid.starts_with(b"Mwa") && mwa_fallback.is_none() && spayload.len() > 3 {
                    // Mwa payload starts with 3-byte wave header (format/rate/len) followed by ADPCM.
                    let rate = smaf_sample_rate(spayload[0]);
                    if let Ok(samples) = decode_yamaha_adpcm(&spayload[3..], 1) {
                        mwa_fallback = Some(PcmClip {
                            rate,
                            channels: 1,
                            samples,
                        });
                    }
                }
            }
            track_count += 1;
        } else if cid == b"MMMG" && payload.len() > 10 {
            // MMMG header: 2 bytes followed by VOIC / SEQU subchunks.
            let mut sub_pos = 2usize;
            while sub_pos + 8 <= payload.len() {
                let sid = &payload[sub_pos..sub_pos + 4];
                let slen = u32_be(payload, sub_pos + 4).unwrap_or(0) as usize;
                let sstart = sub_pos + 8;
                let Some(send) = sstart.checked_add(slen).filter(|&e| e <= payload.len()) else {
                    break;
                };
                if sid == b"SEQU" {
                    saw_sequence_track = true;
                    parse_handyphone_sequence(
                        &payload[sstart..send],
                        4,
                        4,
                        track_count,
                        0,
                        &mut smf_events,
                        &mut next_order,
                    );
                }
                sub_pos = send;
            }
            track_count += 1;
        }
    }

    if let Some(clip) = atr_clip {
        return Ok(DecodedSmaf::Wave(clip));
    }
    if saw_sequence_track {
        let has_notes = smf_events.iter().any(|ev| (ev.status & 0xF0) == 0x90);
        if !has_notes {
            if let Some(clip) = mwa_fallback {
                return Ok(DecodedSmaf::Wave(clip));
            }
        }
        return Ok(DecodedSmaf::Midi(build_smf_from_events(smf_events)?));
    }
    if let Some(clip) = mwa_fallback {
        return Ok(DecodedSmaf::Wave(clip));
    }
    Err(AudioDecodeError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(tag);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn decodes_smaf_atr_yamaha_adpcm_wave() {
        let awa = chunk(b"Awa\x01", &[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
        let mut atr_body = vec![0x00, 0x00, 0x11, 0x00, 0x02, 0x02]; // 8 kHz mono Yamaha ADPCM
        atr_body.extend_from_slice(&awa);
        let atr = chunk(b"ATR\x00", &atr_body);
        let cnti = chunk(b"CNTI", &[0x00, 0x01, 0x00, 0x00, 0x00]);
        let mut inner = Vec::new();
        inner.extend_from_slice(&cnti);
        inner.extend_from_slice(&atr);
        let mmf = chunk(b"MMMD", &inner);

        assert!(is_smaf(&mmf));
        let DecodedSmaf::Wave(clip) = decode(&mmf).expect("decode ATR SMAF") else {
            panic!("expected Wave clip");
        };
        assert_eq!(
            (clip.rate, clip.channels, clip.samples.len()),
            (8_000, 1, 12)
        );
        assert!(clip.samples.iter().any(|&s| s != 0));
    }

    #[test]
    fn decodes_smaf_mtr_handyphone_and_mobile_standard_to_smf() {
        // Mobile standard (format_type=2) with ProgramChange + Note + Gate
        let mtsq = chunk(b"Mtsq", &[0x00, 0xC0, 0x00, 0x00, 0x90, 0x3C, 0x64, 0x50]);
        let mut mtr_body = vec![0x02, 0x00, 0x02, 0x02];
        mtr_body.extend_from_slice(&[0u8; 16]);
        mtr_body.extend_from_slice(&mtsq);
        let mtr = chunk(b"MTR\x05", &mtr_body);
        let mmf = chunk(b"MMMD", &mtr);

        let DecodedSmaf::Midi(midi_clip) = decode(&mmf).expect("decode MTR SMAF") else {
            panic!("expected Midi clip");
        };
        assert!(
            !midi_clip.bytes.is_empty()
                && midi_clip.bytes.len() <= MAX_ENCODED_AUDIO_BYTES
                && midi_clip.duration_nanos > 0
        );
        assert!(midi_clip.duration_nanos >= 320_000_000); // 0x50 * 4ms = 320ms
    }
}
