// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, deterministic HTTP header storage and RFC 2616 header/date parsing.

use super::{MAX_HEADER_BLOCK_BYTES, MAX_REQUEST_HEADERS, MAX_RESPONSE_HEADERS};

const MAX_HEADER_KEY_BYTES: usize = 4_096;
const MAX_HEADER_VALUE_BYTES: usize = 8_192;

pub(super) fn valid_header_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_HEADER_KEY_BYTES
        && !key
            .bytes()
            .any(|b| matches!(b, b'\r' | b'\n' | b'\0' | b':'))
}

pub(super) fn valid_header_value(value: &str) -> bool {
    value.len() <= MAX_HEADER_VALUE_BYTES
        && !value.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0'))
}

pub(super) fn encode_headers(headers: &[(String, String)], max_count: usize) -> Option<Vec<i8>> {
    if headers.len() > max_count {
        return None;
    }
    let mut total = 0usize;
    for (k, v) in headers {
        if !valid_header_key(k) || !valid_header_value(v) {
            return None;
        }
        total = total
            .checked_add(4)?
            .checked_add(k.len())?
            .checked_add(v.len())?;
        if total > MAX_HEADER_BLOCK_BYTES {
            return None;
        }
    }
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    for (k, v) in headers {
        let k_len = u16::try_from(k.len()).ok()?.to_be_bytes();
        let v_len = u16::try_from(v.len()).ok()?.to_be_bytes();
        out.extend(k_len.into_iter().map(|b| b as i8));
        out.extend(k.as_bytes().iter().map(|&b| b as i8));
        out.extend(v_len.into_iter().map(|b| b as i8));
        out.extend(v.as_bytes().iter().map(|&b| b as i8));
    }
    Some(out)
}

pub(super) fn encode_response_headers(headers: &[(String, String)]) -> Option<Vec<i8>> {
    encode_headers(headers, MAX_RESPONSE_HEADERS)
}

pub(super) fn decode_headers(raw: &[i8]) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let k_len = read_u16(raw, &mut pos)?;
        let key = read_str(raw, &mut pos, k_len)?;
        let v_len = read_u16(raw, &mut pos)?;
        let val = read_str(raw, &mut pos, v_len)?;
        out.try_reserve(1).ok()?;
        out.push((key, val));
    }
    Some(out)
}

pub(super) fn update_request_property(
    raw: Option<&[i8]>,
    key: &str,
    value: Option<&str>,
) -> Option<Vec<i8>> {
    if !valid_header_key(key) {
        return None;
    }
    if let Some(v) = value {
        if !valid_header_value(v) {
            return None;
        }
    }
    let mut headers = match raw {
        Some(bytes) => decode_headers(bytes)?,
        None => Vec::new(),
    };
    if let Some(pos) = headers
        .iter()
        .position(|(existing, _)| existing.eq_ignore_ascii_case(key))
    {
        match value {
            Some(v) => {
                headers[pos].1.clear();
                headers[pos].1.try_reserve_exact(v.len()).ok()?;
                headers[pos].1.push_str(v);
            }
            None => {
                headers.remove(pos);
            }
        }
    } else if let Some(v) = value {
        let mut owned_k = String::new();
        owned_k.try_reserve_exact(key.len()).ok()?;
        owned_k.push_str(key);
        let mut owned_v = String::new();
        owned_v.try_reserve_exact(v.len()).ok()?;
        owned_v.push_str(v);
        headers.try_reserve(1).ok()?;
        headers.push((owned_k, owned_v));
    }
    encode_headers(&headers, MAX_REQUEST_HEADERS)
}

pub(super) fn find_header_last(raw: &[i8], name: &str) -> Option<String> {
    let mut pos = 0usize;
    let mut matched: Option<String> = None;
    while pos < raw.len() {
        let k_len = read_u16(raw, &mut pos)?;
        let k_start = pos;
        let k_end = pos.checked_add(k_len)?;
        if k_end > raw.len() {
            return None;
        }
        pos = k_end;
        let v_len = read_u16(raw, &mut pos)?;
        let v_start = pos;
        let v_end = pos.checked_add(v_len)?;
        if v_end > raw.len() {
            return None;
        }
        pos = v_end;
        if slice_eq_ascii_ignore_case(&raw[k_start..k_end], name.as_bytes()) {
            let value = bytes_to_string(&raw[v_start..v_end])?;
            matched = Some(value);
        }
    }
    matched
}

pub(super) fn header_at(raw: &[i8], target_index: usize) -> Option<(String, String)> {
    let mut pos = 0usize;
    let mut index = 0usize;
    while pos < raw.len() {
        let k_len = read_u16(raw, &mut pos)?;
        let k_start = pos;
        let k_end = pos.checked_add(k_len)?;
        if k_end > raw.len() {
            return None;
        }
        pos = k_end;
        let v_len = read_u16(raw, &mut pos)?;
        let v_start = pos;
        let v_end = pos.checked_add(v_len)?;
        if v_end > raw.len() {
            return None;
        }
        pos = v_end;
        if index == target_index {
            let key = bytes_to_string(&raw[k_start..k_end])?;
            let val = bytes_to_string(&raw[v_start..v_end])?;
            return Some((key, val));
        }
        index += 1;
    }
    None
}

pub(super) fn parse_header_int(raw: &str) -> Option<i32> {
    raw.trim().parse::<i32>().ok()
}

pub(super) fn parse_content_length(raw: &str) -> Option<i64> {
    let parsed = raw.trim().parse::<i64>().ok()?;
    (parsed >= 0).then_some(parsed)
}

/// Parses RFC 1123, RFC 850, and ANSI C `asctime()` HTTP dates into Unix epoch milliseconds.
pub(super) fn parse_http_date(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((_, rest)) = trimmed.split_once(',') {
        let parts: Vec<&str> = rest.split_ascii_whitespace().collect();
        // RFC 1123: "06 Nov 1994 08:49:37 GMT"
        if parts.len() == 5
            && (parts[4].eq_ignore_ascii_case("GMT") || parts[4].eq_ignore_ascii_case("UTC"))
        {
            let day = parts[0].parse::<u32>().ok()?;
            let month = parse_month(parts[1])?;
            let year = parts[2].parse::<i32>().ok()?;
            let (hour, min, sec) = parse_hms(parts[3])?;
            return to_epoch_millis(year, month, day, hour, min, sec);
        }
        // RFC 850: "06-Nov-94 08:49:37 GMT"
        if parts.len() == 3
            && (parts[2].eq_ignore_ascii_case("GMT") || parts[2].eq_ignore_ascii_case("UTC"))
        {
            let mut dmy = parts[0].split('-');
            let day = dmy.next()?.parse::<u32>().ok()?;
            let month = parse_month(dmy.next()?)?;
            let year_raw = dmy.next()?.parse::<i32>().ok()?;
            if dmy.next().is_some() {
                return None;
            }
            let year = if (0..100).contains(&year_raw) {
                if year_raw >= 70 {
                    1900 + year_raw
                } else {
                    2000 + year_raw
                }
            } else {
                year_raw
            };
            let (hour, min, sec) = parse_hms(parts[1])?;
            return to_epoch_millis(year, month, day, hour, min, sec);
        }
        return None;
    }
    let parts: Vec<&str> = trimmed.split_ascii_whitespace().collect();
    // ANSI C asctime(): "Sun Nov  6 08:49:37 1994"
    if parts.len() == 5 {
        if let Some(month) = parse_month(parts[1]) {
            let day = parts[2].parse::<u32>().ok()?;
            let (hour, min, sec) = parse_hms(parts[3])?;
            let year = parts[4].parse::<i32>().ok()?;
            return to_epoch_millis(year, month, day, hour, min, sec);
        }
        // RFC 1123 without weekday: "06 Nov 1994 08:49:37 GMT"
        if parts[4].eq_ignore_ascii_case("GMT") || parts[4].eq_ignore_ascii_case("UTC") {
            let day = parts[0].parse::<u32>().ok()?;
            let month = parse_month(parts[1])?;
            let year = parts[2].parse::<i32>().ok()?;
            let (hour, min, sec) = parse_hms(parts[3])?;
            return to_epoch_millis(year, month, day, hour, min, sec);
        }
    }
    None
}

fn parse_month(token: &str) -> Option<u32> {
    match token.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_hms(token: &str) -> Option<(u32, u32, u32)> {
    let mut parts = token.split(':');
    let hour = parts.next()?.parse::<u32>().ok()?;
    let min = parts.next()?.parse::<u32>().ok()?;
    let sec = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    Some((hour, min, sec.min(59)))
}

fn to_epoch_millis(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    let secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(min) * 60 + i64::from(sec))?;
    secs.checked_mul(1_000)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn read_u16(raw: &[i8], pos: &mut usize) -> Option<usize> {
    let end = pos.checked_add(2)?;
    if end > raw.len() {
        return None;
    }
    let val = u16::from_be_bytes([raw[*pos] as u8, raw[*pos + 1] as u8]);
    *pos = end;
    Some(usize::from(val))
}

fn read_str(raw: &[i8], pos: &mut usize, len: usize) -> Option<String> {
    let end = pos.checked_add(len)?;
    if end > raw.len() {
        return None;
    }
    let s = bytes_to_string(&raw[*pos..end])?;
    *pos = end;
    Some(s)
}

fn bytes_to_string(raw: &[i8]) -> Option<String> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(raw.len()).ok()?;
    buf.extend(raw.iter().map(|&b| b as u8));
    String::from_utf8(buf).ok()
}

fn slice_eq_ascii_ignore_case(raw: &[i8], expected: &[u8]) -> bool {
    raw.len() == expected.len()
        && raw
            .iter()
            .zip(expected.iter())
            .all(|(&a, &b)| (a as u8).eq_ignore_ascii_case(&b))
}
