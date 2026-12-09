// SPDX-License-Identifier: GPL-3.0-only
use super::super::midi;
use super::super::{AudioDecodeError, MidiClip};
use super::MAX_SMF_EVENTS;

#[derive(Clone, Copy)]
pub(super) struct SmfEvent {
    tick_ms: u64,
    order: u32,
    pub(super) status: u8,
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

pub(super) fn parse_handyphone_sequence(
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

pub(super) fn parse_mobile_standard_sequence(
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

pub(super) fn build_smf_from_events(
    mut events: Vec<SmfEvent>,
) -> Result<MidiClip, AudioDecodeError> {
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
