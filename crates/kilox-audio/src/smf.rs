// SPDX-License-Identifier: GPL-3.0-only
//! Shared bounded Standard MIDI File (SMF) parser used by both media validation
//! (`decode::midi`) and playback synthesis (`smf_sequencer`).

const MAX_TRACKS: usize = 128;
const MAX_TEMPO_EVENTS: usize = 4_096;
const MAX_SMF_EVENTS: usize = 262_144;
const DEFAULT_TEMPO_MICROS: u64 = 500_000;
const MIN_DURATION_NANOS: u64 = 1_000_000;

#[derive(Clone, Copy)]
enum Division {
    Tpqn(u16),
    Smpte { fps: u16, subticks: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EventKind {
    Channel {
        channel: u8,
        command: u8,
        data1: u8,
        data2: u8,
    },
    /// GM / GM2 / GS / XG System On reset SysEx.
    SystemReset,
    /// Universal Realtime Master Volume SysEx (14-bit value `0..=16383`).
    MasterVolume(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TimedEvent {
    pub(crate) time_nanos: u64,
    pub(crate) kind: EventKind,
}

pub(crate) struct ParsedSmf {
    pub(crate) events: Box<[TimedEvent]>,
    pub(crate) duration_nanos: u64,
}

pub(crate) struct SmfSummary<'a> {
    pub(crate) normalized_slice: &'a [u8],
    pub(crate) format: u16,
    pub(crate) tracks: usize,
    pub(crate) duration_nanos: u64,
}

#[derive(Clone, Copy)]
struct RawEvent {
    tick: u64,
    order: u32,
    kind: EventKind,
}

struct Header<'a> {
    slice: &'a [u8],
    format: u16,
    tracks: usize,
    division: Division,
    first_chunk: usize,
}

fn parse_header(bytes: &[u8]) -> Option<Header<'_>> {
    if bytes.len() < 14 || &bytes[..4] != b"MThd" {
        return None;
    }
    // Some J2ME toolchains accidentally prepended a truncated 10-byte `MThd` prefix
    // (`MThd\0\0\0\6\0\1`) immediately before the actual SMF header.
    let slice = if bytes.len() >= 24 && &bytes[10..14] == b"MThd" {
        &bytes[10..]
    } else {
        bytes
    };
    let header_len = u32::from_be_bytes([slice[4], slice[5], slice[6], slice[7]]) as usize;
    let header_end = 8usize.checked_add(header_len)?;
    if header_len < 6 || header_end > slice.len() {
        return None;
    }
    let format = u16::from_be_bytes([slice[8], slice[9]]);
    let tracks = u16::from_be_bytes([slice[10], slice[11]]) as usize;
    let raw_division = u16::from_be_bytes([slice[12], slice[13]]);
    // Tolerate multi-track format-0 files exported by some J2ME toolchains as long as
    // all MTrk chunks validate cleanly.
    if format > 1 || tracks == 0 || tracks > MAX_TRACKS || raw_division == 0 {
        return None;
    }
    let division = if raw_division & 0x8000 == 0 {
        Division::Tpqn(raw_division)
    } else {
        let neg_fps = ((raw_division >> 8) as u8) as i8;
        let fps = u16::try_from(-i16::from(neg_fps)).ok()?;
        let subticks = raw_division & 0x00FF;
        if fps == 0 || subticks == 0 {
            return None;
        }
        Division::Smpte { fps, subticks }
    };
    Some(Header {
        slice,
        format,
        tracks,
        division,
        first_chunk: header_end,
    })
}

/// Validates an SMF byte stream and computes its tempo-exact duration without
/// allocating the full timed event list.
pub(crate) fn validate_and_summarize(bytes: &[u8]) -> Option<SmfSummary<'_>> {
    let header = parse_header(bytes)?;
    let mut pos = header.first_chunk;
    let mut parsed_tracks = 0usize;
    let mut max_tick = 0u64;
    let mut tempos: Vec<(u64, u64)> = Vec::new();

    while parsed_tracks < header.tracks {
        let chunk_header = header.slice.get(pos..pos + 8)?;
        let chunk_len = u32::from_be_bytes([
            chunk_header[4],
            chunk_header[5],
            chunk_header[6],
            chunk_header[7],
        ]) as usize;
        let chunk_start = pos + 8;
        let chunk_end = chunk_start.checked_add(chunk_len)?;
        let chunk = header.slice.get(chunk_start..chunk_end)?;
        pos = chunk_end;
        if &chunk_header[..4] != b"MTrk" {
            continue;
        }
        let track_ticks = parse_track(chunk, &mut tempos, None, &mut 0)?;
        max_tick = max_tick.max(track_ticks);
        parsed_tracks += 1;
    }

    let duration_nanos =
        compute_duration_nanos(header.division, max_tick, &mut tempos).max(MIN_DURATION_NANOS);
    Some(SmfSummary {
        normalized_slice: header.slice,
        format: header.format,
        tracks: header.tracks,
        duration_nanos,
    })
}

/// Parses an SMF byte stream into a chronologically ordered timeline of events
/// ready for direct synthesizer playback.
pub(crate) fn parse_timed(bytes: &[u8]) -> Option<ParsedSmf> {
    let header = parse_header(bytes)?;
    let mut pos = header.first_chunk;
    let mut parsed_tracks = 0usize;
    let mut max_tick = 0u64;
    let mut tempos: Vec<(u64, u64)> = Vec::new();
    let mut raw_events: Vec<RawEvent> = Vec::new();
    let mut next_order = 0u32;

    while parsed_tracks < header.tracks {
        let chunk_header = header.slice.get(pos..pos + 8)?;
        let chunk_len = u32::from_be_bytes([
            chunk_header[4],
            chunk_header[5],
            chunk_header[6],
            chunk_header[7],
        ]) as usize;
        let chunk_start = pos + 8;
        let chunk_end = chunk_start.checked_add(chunk_len)?;
        let chunk = header.slice.get(chunk_start..chunk_end)?;
        pos = chunk_end;
        if &chunk_header[..4] != b"MTrk" {
            continue;
        }
        let track_ticks = parse_track(chunk, &mut tempos, Some(&mut raw_events), &mut next_order)?;
        max_tick = max_tick.max(track_ticks);
        parsed_tracks += 1;
    }

    tempos.sort_by_key(|&(tick, _)| tick);
    raw_events.sort_by_key(|ev| (ev.tick, ev.order));

    let mut timed = Vec::with_capacity(raw_events.len());
    match header.division {
        Division::Smpte { fps, subticks } => {
            let ticks_per_sec = u128::from(fps) * u128::from(subticks);
            for ev in raw_events {
                let nanos = u64::try_from(u128::from(ev.tick) * 1_000_000_000u128 / ticks_per_sec)
                    .unwrap_or(u64::MAX / 2);
                timed.push(TimedEvent {
                    time_nanos: nanos,
                    kind: ev.kind,
                });
            }
            let duration = u64::try_from(u128::from(max_tick) * 1_000_000_000u128 / ticks_per_sec)
                .unwrap_or(u64::MAX / 2)
                .max(MIN_DURATION_NANOS);
            Some(ParsedSmf {
                events: timed.into_boxed_slice(),
                duration_nanos: duration,
            })
        }
        Division::Tpqn(tpqn) => {
            let tpqn = u128::from(tpqn);
            let mut tempo_idx = 0usize;
            let mut cur_tick = 0u64;
            let mut cur_tempo = DEFAULT_TEMPO_MICROS;
            let mut cur_nanos = 0u128;

            let advance_to = |target_tick: u64,
                              tempo_idx: &mut usize,
                              cur_tick: &mut u64,
                              cur_tempo: &mut u64,
                              cur_nanos: &mut u128| {
                while *tempo_idx < tempos.len() && tempos[*tempo_idx].0 <= target_tick {
                    let (t_tick, t_micros) = tempos[*tempo_idx];
                    if t_tick > *cur_tick {
                        let delta = u128::from(t_tick - *cur_tick);
                        *cur_nanos = cur_nanos
                            .saturating_add(delta * u128::from(*cur_tempo) * 1_000u128 / tpqn);
                        *cur_tick = t_tick;
                    }
                    *cur_tempo = t_micros;
                    *tempo_idx += 1;
                }
                if target_tick > *cur_tick {
                    let delta = u128::from(target_tick - *cur_tick);
                    *cur_nanos =
                        cur_nanos.saturating_add(delta * u128::from(*cur_tempo) * 1_000u128 / tpqn);
                    *cur_tick = target_tick;
                }
                u64::try_from(*cur_nanos).unwrap_or(u64::MAX / 2)
            };

            for ev in raw_events {
                let time_nanos = advance_to(
                    ev.tick,
                    &mut tempo_idx,
                    &mut cur_tick,
                    &mut cur_tempo,
                    &mut cur_nanos,
                );
                timed.push(TimedEvent {
                    time_nanos,
                    kind: ev.kind,
                });
            }
            let duration = advance_to(
                max_tick,
                &mut tempo_idx,
                &mut cur_tick,
                &mut cur_tempo,
                &mut cur_nanos,
            )
            .max(MIN_DURATION_NANOS);
            Some(ParsedSmf {
                events: timed.into_boxed_slice(),
                duration_nanos: duration,
            })
        }
    }
}

fn read_vlq(data: &[u8], cursor: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for _ in 0..4 {
        let &byte = data.get(*cursor)?;
        *cursor += 1;
        value = (value << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn parse_sysex(payload: &[u8]) -> Option<EventKind> {
    let body = payload.strip_prefix(&[0xF0]).unwrap_or(payload);
    let body = body.strip_suffix(&[0xF7]).unwrap_or(body);
    match body {
        // GM1 System On (01) / GM2 System On (03)
        [0x7E, _, 0x09, 0x01 | 0x03] => Some(EventKind::SystemReset),
        // Roland GS Reset
        [0x41, _, 0x42, 0x12, 0x40, 0x00, 0x7F, 0x00, _] => Some(EventKind::SystemReset),
        // Yamaha XG System On
        [0x43, _, 0x4C, 0x00, 0x00, 0x7E, 0x00] => Some(EventKind::SystemReset),
        // Universal Realtime Master Volume (14-bit: LSB, MSB)
        [0x7F, _, 0x04, 0x01, lsb, msb] if *lsb <= 0x7F && *msb <= 0x7F => Some(
            EventKind::MasterVolume((u16::from(*msb) << 7) | u16::from(*lsb)),
        ),
        _ => None,
    }
}

fn parse_track(
    track: &[u8],
    tempos: &mut Vec<(u64, u64)>,
    mut events: Option<&mut Vec<RawEvent>>,
    next_order: &mut u32,
) -> Option<u64> {
    let mut cursor = 0usize;
    let mut tick = 0u64;
    let mut running_status: Option<u8> = None;

    while cursor < track.len() {
        let delta = read_vlq(track, &mut cursor)?;
        tick = tick.saturating_add(delta);
        let first = *track.get(cursor)?;
        let status = if first & 0x80 != 0 {
            cursor += 1;
            if first < 0xF0 {
                running_status = Some(first);
            } else if first < 0xF8 {
                running_status = None;
            }
            first
        } else {
            running_status?
        };

        match status {
            0x80..=0xBF | 0xE0..=0xEF => {
                let d1 = *track.get(cursor)?;
                let d2 = *track.get(cursor + 1)?;
                cursor += 2;
                if let Some(ev_list) = events.as_deref_mut() {
                    if ev_list.len() < MAX_SMF_EVENTS {
                        let order = *next_order;
                        *next_order = next_order.wrapping_add(1);
                        ev_list.push(RawEvent {
                            tick,
                            order,
                            kind: EventKind::Channel {
                                channel: status & 0x0F,
                                command: status & 0xF0,
                                data1: d1 & 0x7F,
                                data2: d2 & 0x7F,
                            },
                        });
                    }
                }
            }
            0xC0..=0xDF => {
                let d1 = *track.get(cursor)?;
                cursor += 1;
                if let Some(ev_list) = events.as_deref_mut() {
                    if ev_list.len() < MAX_SMF_EVENTS {
                        let order = *next_order;
                        *next_order = next_order.wrapping_add(1);
                        ev_list.push(RawEvent {
                            tick,
                            order,
                            kind: EventKind::Channel {
                                channel: status & 0x0F,
                                command: status & 0xF0,
                                data1: d1 & 0x7F,
                                data2: 0,
                            },
                        });
                    }
                }
            }
            0xF0 | 0xF7 => {
                let len = usize::try_from(read_vlq(track, &mut cursor)?).ok()?;
                let end = cursor.checked_add(len)?;
                let payload = track.get(cursor..end)?;
                cursor = end;
                if let Some(ev_list) = events.as_deref_mut() {
                    if ev_list.len() < MAX_SMF_EVENTS {
                        if let Some(kind) = parse_sysex(payload) {
                            let order = *next_order;
                            *next_order = next_order.wrapping_add(1);
                            ev_list.push(RawEvent { tick, order, kind });
                        }
                    }
                }
            }
            0xFF => {
                let meta_type = *track.get(cursor)?;
                cursor += 1;
                let len = usize::try_from(read_vlq(track, &mut cursor)?).ok()?;
                let end = cursor.checked_add(len)?;
                let payload = track.get(cursor..end)?;
                cursor = end;
                if meta_type == 0x51 && payload.len() == 3 {
                    let micros = (u64::from(payload[0]) << 16)
                        | (u64::from(payload[1]) << 8)
                        | u64::from(payload[2]);
                    if micros > 0 && tempos.len() < MAX_TEMPO_EVENTS {
                        tempos.push((tick, micros));
                    }
                } else if meta_type == 0x2F {
                    return Some(tick);
                }
            }
            _ => return None,
        }
    }
    Some(tick)
}

fn compute_duration_nanos(division: Division, max_tick: u64, tempos: &mut [(u64, u64)]) -> u64 {
    match division {
        Division::Smpte { fps, subticks } => {
            let nanos =
                u128::from(max_tick) * 1_000_000_000u128 / (u128::from(fps) * u128::from(subticks));
            u64::try_from(nanos).unwrap_or(u64::MAX / 2)
        }
        Division::Tpqn(tpqn) => {
            tempos.sort_by_key(|&(tick, _)| tick);
            let tpqn = u128::from(tpqn);
            let mut total_nanos = 0u128;
            let mut current_tick = 0u64;
            let mut current_tempo = DEFAULT_TEMPO_MICROS;
            for &(tick, micros) in tempos.iter() {
                if tick > max_tick {
                    break;
                }
                if tick > current_tick {
                    let delta = u128::from(tick - current_tick);
                    total_nanos = total_nanos
                        .saturating_add(delta * u128::from(current_tempo) * 1_000u128 / tpqn);
                    current_tick = tick;
                }
                current_tempo = micros;
            }
            if max_tick > current_tick {
                let delta = u128::from(max_tick - current_tick);
                total_nanos = total_nanos
                    .saturating_add(delta * u128::from(current_tempo) * 1_000u128 / tpqn);
            }
            u64::try_from(total_nanos).unwrap_or(u64::MAX / 2)
        }
    }
}
