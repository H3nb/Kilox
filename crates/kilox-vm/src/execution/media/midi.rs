// SPDX-License-Identifier: GPL-3.0-only
//! Bounded Standard MIDI File (SMF) validation and tempo-exact duration calculation.

use super::wave::MAX_WAVE_BYTES;

const MAX_TRACKS: usize = 128;
const MAX_TEMPO_EVENTS: usize = 4_096;
const DEFAULT_TEMPO_MICROS: u64 = 500_000;
const MIN_DURATION_NANOS: u64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MidiClip {
    pub bytes: Box<[u8]>,
    pub fnv64: u64,
    pub duration_nanos: u64,
}

pub(super) fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MidiError {
    Invalid,
    AllocationFailed,
}

impl MidiClip {
    pub fn duration(&self) -> u64 {
        self.duration_nanos
    }

    #[cfg(test)]
    pub fn valid(&self) -> bool {
        !self.bytes.is_empty() && self.bytes.len() <= MAX_WAVE_BYTES && self.duration_nanos > 0
    }
}

#[derive(Clone, Copy)]
enum Division {
    Tpqn(u16),
    Smpte { fps: u16, subticks: u16 },
}

pub(super) fn decode(bytes: &[u8]) -> Result<MidiClip, MidiError> {
    if bytes.len() > MAX_WAVE_BYTES || bytes.len() < 14 || &bytes[..4] != b"MThd" {
        return Err(MidiError::Invalid);
    }
    // Some J2ME toolchains accidentally prepended a truncated 10-byte `MThd` prefix
    // (`MThd\0\0\0\6\0\1`) immediately before the actual SMF header.
    let bytes = if bytes.len() >= 24 && &bytes[10..14] == b"MThd" {
        &bytes[10..]
    } else {
        bytes
    };
    let header_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let header_end = 8usize.checked_add(header_len).ok_or(MidiError::Invalid)?;
    if header_len < 6 || header_end > bytes.len() {
        return Err(MidiError::Invalid);
    }
    let format = u16::from_be_bytes([bytes[8], bytes[9]]);
    let tracks = u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
    let raw_division = u16::from_be_bytes([bytes[12], bytes[13]]);
    if format > 1 || tracks == 0 || tracks > MAX_TRACKS || raw_division == 0 {
        return Err(MidiError::Invalid);
    }
    // Note: several real-world J2ME SMF exporters write format=0 with tracks>1;
    // tolerate multi-track format-0 files as long as all MTrk chunks validate cleanly.
    let division = if raw_division & 0x8000 == 0 {
        Division::Tpqn(raw_division)
    } else {
        let neg_fps = ((raw_division >> 8) as u8) as i8;
        let fps = u16::try_from(-i16::from(neg_fps)).map_err(|_| MidiError::Invalid)?;
        let subticks = raw_division & 0x00FF;
        if fps == 0 || subticks == 0 {
            return Err(MidiError::Invalid);
        }
        Division::Smpte { fps, subticks }
    };

    let mut pos = header_end;
    let mut max_tick = 0u64;
    let mut tempos: Vec<(u64, u64)> = Vec::new();
    let mut parsed_tracks = 0usize;
    while parsed_tracks < tracks {
        let chunk_header = bytes.get(pos..pos + 8).ok_or(MidiError::Invalid)?;
        let chunk_len = u32::from_be_bytes([
            chunk_header[4],
            chunk_header[5],
            chunk_header[6],
            chunk_header[7],
        ]) as usize;
        let chunk_start = pos + 8;
        let chunk_end = chunk_start
            .checked_add(chunk_len)
            .ok_or(MidiError::Invalid)?;
        let chunk = bytes
            .get(chunk_start..chunk_end)
            .ok_or(MidiError::Invalid)?;
        pos = chunk_end;
        if &chunk_header[..4] != b"MTrk" {
            continue;
        }
        let track_ticks = parse_track(chunk, &mut tempos)?;
        max_tick = max_tick.max(track_ticks);
        parsed_tracks += 1;
    }

    let duration_nanos =
        compute_duration_nanos(division, max_tick, &mut tempos).max(MIN_DURATION_NANOS);
    let mut owned = Vec::new();
    owned
        .try_reserve_exact(bytes.len())
        .map_err(|_| MidiError::AllocationFailed)?;
    owned.extend_from_slice(bytes);
    if format == 0 && tracks > 1 {
        // Normalize malformed multi-track format-0 header to format-1 so strict SF2 sequencers accept it.
        owned[9] = 1;
    }
    let hash = fnv64(&owned);
    Ok(MidiClip {
        bytes: owned.into_boxed_slice(),
        fnv64: hash,
        duration_nanos,
    })
}

fn read_vlq(data: &[u8], cursor: &mut usize) -> Result<u64, MidiError> {
    let mut value = 0u64;
    for _ in 0..4 {
        let &byte = data.get(*cursor).ok_or(MidiError::Invalid)?;
        *cursor += 1;
        value = (value << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(MidiError::Invalid)
}

fn parse_track(track: &[u8], tempos: &mut Vec<(u64, u64)>) -> Result<u64, MidiError> {
    let mut cursor = 0usize;
    let mut tick = 0u64;
    let mut running_status: Option<u8> = None;

    while cursor < track.len() {
        let delta = read_vlq(track, &mut cursor)?;
        tick = tick.saturating_add(delta);
        let first = *track.get(cursor).ok_or(MidiError::Invalid)?;
        let status = if first & 0x80 != 0 {
            cursor += 1;
            if first < 0xF0 {
                running_status = Some(first);
            } else if first < 0xF8 {
                running_status = None;
            }
            first
        } else {
            running_status.ok_or(MidiError::Invalid)?
        };

        match status {
            0x80..=0xBF | 0xE0..=0xEF => {
                if cursor.checked_add(2).is_none_or(|end| end > track.len()) {
                    return Err(MidiError::Invalid);
                }
                cursor += 2;
            }
            0xC0..=0xDF => {
                if cursor.checked_add(1).is_none_or(|end| end > track.len()) {
                    return Err(MidiError::Invalid);
                }
                cursor += 1;
            }
            0xF0 | 0xF7 => {
                let len = usize::try_from(read_vlq(track, &mut cursor)?)
                    .map_err(|_| MidiError::Invalid)?;
                let end = cursor.checked_add(len).ok_or(MidiError::Invalid)?;
                if end > track.len() {
                    return Err(MidiError::Invalid);
                }
                cursor = end;
            }
            0xFF => {
                let meta_type = *track.get(cursor).ok_or(MidiError::Invalid)?;
                cursor += 1;
                let len = usize::try_from(read_vlq(track, &mut cursor)?)
                    .map_err(|_| MidiError::Invalid)?;
                let end = cursor.checked_add(len).ok_or(MidiError::Invalid)?;
                let payload = track.get(cursor..end).ok_or(MidiError::Invalid)?;
                cursor = end;
                if meta_type == 0x51 && payload.len() == 3 {
                    let micros = (u64::from(payload[0]) << 16)
                        | (u64::from(payload[1]) << 8)
                        | u64::from(payload[2]);
                    if micros > 0 && tempos.len() < MAX_TEMPO_EVENTS {
                        tempos.push((tick, micros));
                    }
                } else if meta_type == 0x2F {
                    return Ok(tick);
                }
            }
            _ => return Err(MidiError::Invalid),
        }
    }
    Ok(tick)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_format_0_midi_and_computes_tempo_duration() {
        // 480 TPQN, tempo 500_000 us/qn (120 BPM), note lasting 960 ticks = 1.0s
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        let track = [
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // SetTempo 500_000
            0x00, 0x90, 0x3C, 0x40, // Note On C4
            0x87, 0x40, 0x80, 0x3C, 0x00, // delta 960, Note Off C4
            0x00, 0xFF, 0x2F, 0x00, // End of track
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration(), 1_000_000_000);
        assert!(clip.valid());
    }

    #[test]
    fn parses_tempo_change_in_smf() {
        // 480 TPQN: first 480 ticks at 120 BPM (500ms), next 480 ticks at 60 BPM (1000ms) -> 1.5s
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        let track = [
            0x00, 0x90, 0x3C, 0x40, // tick 0
            0x83, 0x60, 0xFF, 0x51, 0x03, 0x0F, 0x42, 0x40, // tick 480: tempo 1_000_000
            0x83, 0x60, 0x80, 0x3C, 0x00, // tick 960
            0x00, 0xFF, 0x2F, 0x00,
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration(), 1_500_000_000);
    }

    #[test]
    fn skips_extended_header_and_unknown_chunks() {
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&8u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes());
        smf.extend_from_slice(&1u16.to_be_bytes());
        smf.extend_from_slice(&480u16.to_be_bytes());
        smf.extend_from_slice(&[0xAA, 0xBB]);
        smf.extend_from_slice(b"XTRA");
        smf.extend_from_slice(&2u32.to_be_bytes());
        smf.extend_from_slice(&[0x01, 0x02]);
        let track = [
            0x00, 0x90, 0x3C, 0x40, 0x83, 0x60, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let clip = decode(&smf).unwrap();
        assert_eq!(clip.duration(), 500_000_000);
    }

    #[test]
    fn rejects_invalid_or_truncated_midi() {
        assert_eq!(decode(b"RIFF\x00\x00\x00\x00WAVE"), Err(MidiError::Invalid));
        assert_eq!(
            decode(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x10\x00"),
            Err(MidiError::Invalid)
        );
    }
}
