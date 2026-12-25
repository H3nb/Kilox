// SPDX-License-Identifier: MPL-2.0
//! Bounded, panic-free JSR-135 `MetaDataControl` tag extraction for supported audio formats.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::collections::BTreeMap;

use kilox_host::audio::{
    AudioFormat, MAX_ENCODED_AUDIO_BYTES, MAX_METADATA_ENTRIES, MAX_METADATA_KEY_BYTES,
    MAX_METADATA_VALUE_BYTES,
};

const MAX_SCAN_STEPS: usize = 256;

/// Extracts bounded, deterministically sorted `(key, value)` metadata pairs.
pub(crate) fn extract(bytes: &[u8], format: AudioFormat) -> Vec<(String, String)> {
    if bytes.is_empty() || bytes.len() > MAX_ENCODED_AUDIO_BYTES {
        return Vec::new();
    }
    let mut map = BTreeMap::new();
    match format {
        AudioFormat::Wave => parse_riff_info(bytes, &mut map),
        AudioFormat::Mp3 => {
            parse_id3v2(bytes, &mut map);
            parse_id3v1(bytes, &mut map);
        }
        AudioFormat::Midi => parse_smf_meta(bytes, &mut map),
        AudioFormat::Imelody => parse_imelody(bytes, &mut map),
        AudioFormat::NokiaOta => parse_nokia_ota_title(bytes, &mut map),
        AudioFormat::AacOrContainer => parse_isobmff_ilst(bytes, &mut map),
        _ => {}
    }
    map.into_iter().take(MAX_METADATA_ENTRIES).collect()
}

fn insert_tag(map: &mut BTreeMap<String, String>, key: &str, raw_value: String) {
    if map.len() >= MAX_METADATA_ENTRIES || key.is_empty() || key.len() > MAX_METADATA_KEY_BYTES {
        return;
    }
    if map.contains_key(key) {
        return;
    }
    let trimmed = raw_value.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return;
    }
    let bounded = truncate_utf8(trimmed, MAX_METADATA_VALUE_BYTES);
    if !bounded.is_empty() {
        map.insert(key.to_owned(), bounded.to_owned());
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn decode_latin1(bytes: &[u8]) -> String {
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(pos) => &bytes[..pos],
        None => bytes,
    };
    trimmed
        .iter()
        .take(MAX_METADATA_VALUE_BYTES)
        .map(|&b| char::from(b))
        .collect()
}

fn decode_utf8_or_latin1(bytes: &[u8]) -> String {
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(pos) => &bytes[..pos],
        None => bytes,
    };
    match std::str::from_utf8(trimmed) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_latin1(trimmed),
    }
}

fn decode_utf16_bytes(bytes: &[u8], big_endian: bool) -> String {
    let mut units = Vec::new();
    let mut idx = 0;
    while idx + 1 < bytes.len() && units.len() < MAX_METADATA_VALUE_BYTES {
        let unit = if big_endian {
            u16::from_be_bytes([bytes[idx], bytes[idx + 1]])
        } else {
            u16::from_le_bytes([bytes[idx], bytes[idx + 1]])
        };
        if unit == 0 {
            break;
        }
        units.push(unit);
        idx += 2;
    }
    String::from_utf16_lossy(&units)
}

fn decode_id3_text(payload: &[u8]) -> String {
    let Some((&encoding, body)) = payload.split_first() else {
        return String::new();
    };
    match encoding {
        0 => decode_latin1(body),
        1 => {
            if body.len() >= 2 && body[0] == 0xFE && body[1] == 0xFF {
                decode_utf16_bytes(&body[2..], true)
            } else if body.len() >= 2 && body[0] == 0xFF && body[1] == 0xFE {
                decode_utf16_bytes(&body[2..], false)
            } else {
                decode_utf16_bytes(body, true)
            }
        }
        2 => decode_utf16_bytes(body, true),
        3 => decode_utf8_or_latin1(body),
        _ => String::new(),
    }
}

fn parse_riff_info(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return;
    }
    let mut offset = 12usize;
    let mut steps = 0usize;
    while offset + 8 <= bytes.len() && steps < MAX_SCAN_STEPS {
        steps += 1;
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let data_start = offset + 8;
        let Some(data_end) = data_start.checked_add(size) else {
            break;
        };
        if data_end > bytes.len() {
            break;
        }
        if id == b"LIST" && size >= 4 && &bytes[data_start..data_start + 4] == b"INFO" {
            let mut sub = data_start + 4;
            let mut sub_steps = 0usize;
            while sub + 8 <= data_end && sub_steps < MAX_SCAN_STEPS {
                sub_steps += 1;
                let tag = &bytes[sub..sub + 4];
                let sub_size = u32::from_le_bytes([
                    bytes[sub + 4],
                    bytes[sub + 5],
                    bytes[sub + 6],
                    bytes[sub + 7],
                ]) as usize;
                let val_start = sub + 8;
                let Some(val_end) = val_start.checked_add(sub_size) else {
                    break;
                };
                if val_end > data_end {
                    break;
                }
                let key = match tag {
                    b"INAM" => Some("title"),
                    b"IART" => Some("author"),
                    b"ICOP" => Some("copyright"),
                    b"ICRD" => Some("date"),
                    b"IPRD" => Some("album"),
                    b"ICMT" => Some("comment"),
                    _ => None,
                };
                if let Some(key) = key {
                    insert_tag(map, key, decode_utf8_or_latin1(&bytes[val_start..val_end]));
                }
                let padded = sub_size.saturating_add(sub_size & 1);
                sub = match val_start.checked_add(padded) {
                    Some(next) => next,
                    None => break,
                };
            }
        }
        let padded = size.saturating_add(size & 1);
        offset = match data_start.checked_add(padded) {
            Some(next) => next,
            None => break,
        };
    }
}

fn synchsafe_u32(bytes: [u8; 4]) -> Option<usize> {
    if bytes.iter().any(|&b| b & 0x80 != 0) {
        return None;
    }
    let v = (u32::from(bytes[0]) << 21)
        | (u32::from(bytes[1]) << 14)
        | (u32::from(bytes[2]) << 7)
        | u32::from(bytes[3]);
    Some(v as usize)
}

fn parse_id3v2(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" {
        return;
    }
    let version = bytes[3];
    if !matches!(version, 2..=4) {
        return;
    }
    let flags = bytes[5];
    let Some(tag_size) = synchsafe_u32([bytes[6], bytes[7], bytes[8], bytes[9]]) else {
        return;
    };
    let tag_end = 10usize.saturating_add(tag_size).min(bytes.len());
    let mut pos = 10usize;
    // Skip optional extended header in ID3v2.3 / v2.4.
    if version >= 3 && (flags & 0x40) != 0 && pos + 4 <= tag_end {
        let ext_size = if version == 4 {
            synchsafe_u32([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]).unwrap_or(0)
        } else {
            (u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize)
                .saturating_add(4)
        };
        pos = pos.saturating_add(ext_size).min(tag_end);
    }

    let mut steps = 0usize;
    while steps < MAX_SCAN_STEPS {
        steps += 1;
        if version == 2 {
            if pos + 6 > tag_end || bytes[pos] == 0 {
                break;
            }
            let frame_id = &bytes[pos..pos + 3];
            let frame_size = ((bytes[pos + 3] as usize) << 16)
                | ((bytes[pos + 4] as usize) << 8)
                | (bytes[pos + 5] as usize);
            let data_start = pos + 6;
            let Some(data_end) = data_start.checked_add(frame_size) else {
                break;
            };
            if frame_size == 0 || data_end > tag_end {
                break;
            }
            let key = match frame_id {
                b"TT2" => Some("title"),
                b"TP1" => Some("author"),
                b"TCR" => Some("copyright"),
                b"TYE" => Some("date"),
                b"TAL" => Some("album"),
                _ => None,
            };
            if let Some(key) = key {
                insert_tag(map, key, decode_id3_text(&bytes[data_start..data_end]));
            }
            pos = data_end;
        } else {
            if pos + 10 > tag_end || bytes[pos] == 0 {
                break;
            }
            let frame_id = &bytes[pos..pos + 4];
            let frame_size = if version == 4 {
                match synchsafe_u32([
                    bytes[pos + 4],
                    bytes[pos + 5],
                    bytes[pos + 6],
                    bytes[pos + 7],
                ]) {
                    Some(s) => s,
                    None => break,
                }
            } else {
                u32::from_be_bytes([
                    bytes[pos + 4],
                    bytes[pos + 5],
                    bytes[pos + 6],
                    bytes[pos + 7],
                ]) as usize
            };
            let data_start = pos + 10;
            let Some(data_end) = data_start.checked_add(frame_size) else {
                break;
            };
            if frame_size == 0 || data_end > tag_end {
                break;
            }
            let key = match frame_id {
                b"TIT2" => Some("title"),
                b"TPE1" => Some("author"),
                b"TCOP" => Some("copyright"),
                b"TYER" | b"TDRC" => Some("date"),
                b"TALB" => Some("album"),
                _ => None,
            };
            if let Some(key) = key {
                insert_tag(map, key, decode_id3_text(&bytes[data_start..data_end]));
            }
            pos = data_end;
        }
    }
}

fn parse_id3v1(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    if bytes.len() < 128 {
        return;
    }
    let tag = &bytes[bytes.len() - 128..];
    if &tag[0..3] != b"TAG" {
        return;
    }
    insert_tag(map, "title", decode_latin1(&tag[3..33]));
    insert_tag(map, "author", decode_latin1(&tag[33..63]));
    insert_tag(map, "album", decode_latin1(&tag[63..93]));
    insert_tag(map, "date", decode_latin1(&tag[93..97]));
    let comment_end = if tag[125] == 0 && tag[126] != 0 {
        125
    } else {
        127
    };
    insert_tag(map, "comment", decode_latin1(&tag[97..comment_end]));
}

fn read_vlq(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..4 {
        let &byte = bytes.get(*pos)?;
        *pos += 1;
        value = (value << 7) | u32::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn parse_smf_meta(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
        return;
    }
    let header_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let mut offset = 8usize.saturating_add(header_len);
    let mut tracks_scanned = 0usize;
    while offset + 8 <= bytes.len() && tracks_scanned < 32 {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_len = u32::from_be_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let track_start = offset + 8;
        let Some(track_end) = track_start.checked_add(chunk_len) else {
            break;
        };
        if track_end > bytes.len() {
            break;
        }
        if chunk_id == b"MTrk" {
            tracks_scanned += 1;
            let mut pos = track_start;
            let mut running_status = 0u8;
            let mut events = 0usize;
            while pos < track_end && events < 2_048 {
                events += 1;
                if read_vlq(&bytes[..track_end], &mut pos).is_none() {
                    break;
                }
                let Some(&first) = bytes.get(pos) else {
                    break;
                };
                if first == 0xFF {
                    pos += 1;
                    let Some(&meta_type) = bytes.get(pos) else {
                        break;
                    };
                    pos += 1;
                    let Some(len) = read_vlq(&bytes[..track_end], &mut pos) else {
                        break;
                    };
                    let Some(end) = pos.checked_add(len as usize) else {
                        break;
                    };
                    if end > track_end {
                        break;
                    }
                    match meta_type {
                        0x02 => {
                            insert_tag(map, "copyright", decode_utf8_or_latin1(&bytes[pos..end]))
                        }
                        0x03 => insert_tag(map, "title", decode_utf8_or_latin1(&bytes[pos..end])),
                        0x2F => break,
                        _ => {}
                    }
                    pos = end;
                    running_status = 0;
                } else if first == 0xF0 || first == 0xF7 {
                    pos += 1;
                    let Some(len) = read_vlq(&bytes[..track_end], &mut pos) else {
                        break;
                    };
                    let Some(end) = pos.checked_add(len as usize) else {
                        break;
                    };
                    if end > track_end {
                        break;
                    }
                    pos = end;
                    running_status = 0;
                } else {
                    let status = if first & 0x80 != 0 {
                        pos += 1;
                        running_status = first;
                        first
                    } else if running_status != 0 {
                        running_status
                    } else {
                        break;
                    };
                    let data_len = match status & 0xF0 {
                        0xC0 | 0xD0 => 1usize,
                        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 2usize,
                        _ => break,
                    };
                    pos = match pos.checked_add(data_len) {
                        Some(next) if next <= track_end => next,
                        _ => break,
                    };
                }
            }
        }
        offset = track_end;
    }
}

fn parse_imelody(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => return,
    };
    for line in text.lines().take(32) {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("END:IMELODY")
            || trimmed
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case("MELODY:"))
        {
            break;
        }
        if let Some(rest) = trimmed.get(5..).filter(|_| {
            trimmed
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("NAME:"))
        }) {
            insert_tag(map, "title", rest.to_owned());
        } else if let Some(rest) = trimmed.get(9..).filter(|_| {
            trimmed
                .get(..9)
                .is_some_and(|p| p.eq_ignore_ascii_case("COMPOSER:"))
        }) {
            insert_tag(map, "author", rest.to_owned());
        }
    }
}

fn parse_nokia_ota_title(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    // Parse Smart Messaging OTA bit-stream command header for BasicSongType title.
    struct Bits<'a> {
        bytes: &'a [u8],
        bit_pos: usize,
    }
    impl<'a> Bits<'a> {
        fn read(&mut self, count: usize) -> Option<u32> {
            let mut out = 0u32;
            for _ in 0..count {
                let byte = *self.bytes.get(self.bit_pos / 8)?;
                let shift = 7 - (self.bit_pos % 8);
                out = (out << 1) | u32::from((byte >> shift) & 1);
                self.bit_pos += 1;
            }
            Some(out)
        }
    }

    let mut bits = Bits { bytes, bit_pos: 0 };
    let Some(cmd_len) = bits.read(8) else {
        return;
    };
    let mut unicode = false;
    let mut song_type = None;
    for _ in 0..cmd_len.min(16) {
        let Some(cmd_part) = bits.read(7) else {
            return;
        };
        let Some(filler_or_more) = bits.read(1) else {
            return;
        };
        if cmd_part == 0x25 {
            // Ringing tone programming; next 3 bits are song type if not extended.
            let Some(st) = bits.read(3) else {
                return;
            };
            song_type = Some(st);
            break;
        } else if cmd_part == 0x22 {
            unicode = true;
        } else if filler_or_more == 0 {
            break;
        }
    }
    // Song type 1 = BasicSongType, which encodes a 4-bit title length followed by title chars.
    if song_type != Some(1) {
        return;
    }
    let Some(title_len) = bits.read(4) else {
        return;
    };
    if title_len == 0 {
        return;
    }
    let mut title = String::new();
    for _ in 0..title_len {
        let ch = if unicode {
            bits.read(16).and_then(char::from_u32)
        } else {
            bits.read(8).map(|v| char::from(v as u8))
        };
        let Some(c) = ch else {
            return;
        };
        title.push(c);
    }
    insert_tag(map, "title", title);
}

fn find_box<'a>(bytes: &'a [u8], fourcc: &[u8; 4]) -> Option<&'a [u8]> {
    let mut pos = 0usize;
    let mut steps = 0usize;
    while pos + 8 <= bytes.len() && steps < MAX_SCAN_STEPS {
        steps += 1;
        let raw_size =
            u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let (header_len, total_size) = if raw_size == 0 {
            (8usize, bytes.len() - pos)
        } else if raw_size == 1 {
            if pos + 16 > bytes.len() {
                break;
            }
            let ext = u64::from_be_bytes([
                bytes[pos + 8],
                bytes[pos + 9],
                bytes[pos + 10],
                bytes[pos + 11],
                bytes[pos + 12],
                bytes[pos + 13],
                bytes[pos + 14],
                bytes[pos + 15],
            ]);
            let Ok(sz) = usize::try_from(ext) else {
                break;
            };
            (16usize, sz)
        } else {
            (8usize, raw_size)
        };
        if total_size < header_len {
            break;
        }
        let Some(end) = pos.checked_add(total_size) else {
            break;
        };
        if end > bytes.len() {
            break;
        }
        if kind == fourcc {
            return Some(&bytes[pos + header_len..end]);
        }
        pos = end;
    }
    None
}

fn parse_isobmff_ilst(bytes: &[u8], map: &mut BTreeMap<String, String>) {
    let Some(moov) = find_box(bytes, b"moov") else {
        return;
    };
    let Some(udta) = find_box(moov, b"udta") else {
        return;
    };
    let Some(meta) = find_box(udta, b"meta") else {
        return;
    };
    // FullBox `meta` starts with 4-byte version/flags.
    let Some(meta_children) = meta.get(4..) else {
        return;
    };
    let Some(ilst) = find_box(meta_children, b"ilst") else {
        return;
    };

    let mut pos = 0usize;
    let mut steps = 0usize;
    while pos + 8 <= ilst.len() && steps < MAX_SCAN_STEPS {
        steps += 1;
        let size =
            u32::from_be_bytes([ilst[pos], ilst[pos + 1], ilst[pos + 2], ilst[pos + 3]]) as usize;
        if size < 8 {
            break;
        }
        let Some(end) = pos.checked_add(size) else {
            break;
        };
        if end > ilst.len() {
            break;
        }
        let atom = &ilst[pos + 4..pos + 8];
        let key = match atom {
            b"\xA9nam" => Some("title"),
            b"\xA9ART" => Some("author"),
            b"cprt" => Some("copyright"),
            b"\xA9day" => Some("date"),
            b"\xA9alb" => Some("album"),
            _ => None,
        };
        if let Some(key) = key {
            if let Some(data_box) = find_box(&ilst[pos + 8..end], b"data") {
                if data_box.len() > 8 {
                    let data_type =
                        u32::from_be_bytes([data_box[0], data_box[1], data_box[2], data_box[3]]);
                    let payload = &data_box[8..];
                    let text = match data_type {
                        1 => decode_utf8_or_latin1(payload),
                        2 => decode_utf16_bytes(payload, true),
                        _ => String::new(),
                    };
                    insert_tag(map, key, text);
                }
            }
        }
        pos = end;
    }
}

#[cfg(test)]
mod tests;
