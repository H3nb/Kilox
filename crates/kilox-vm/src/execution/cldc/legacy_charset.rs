// SPDX-License-Identifier: GPL-3.0-only
//! WHATWG legacy charset mappings shared by strings and character streams.

use encoding_rs::{
    DecoderResult, EncoderResult, Encoding, GBK, SHIFT_JIS, UTF_8, WINDOWS_1251, WINDOWS_1252,
};

pub(super) const FIRST: i32 = 5;
pub(super) const NEED_BYTE: i32 = -2;
const EMPTY: i32 = -1;
const LOW_SURROGATE: i32 = 1 << 25;

const ENC_ISO8859_1: i32 = 0;
const ENC_UTF8: i32 = 1;
const ENC_US_ASCII: i32 = 2;
const ENC_UTF16BE: i32 = 3;
const ENC_UTF16LE: i32 = 4;

pub(in crate::execution) fn reader_encoding_code(units: &[u16]) -> i32 {
    if let Some(code) = code(units) {
        return code;
    }
    let matches_ascii = |expected: &[u8]| {
        units.len() == expected.len()
            && units
                .iter()
                .zip(expected)
                .all(|(&u, &b)| u <= 0x7f && (u as u8).eq_ignore_ascii_case(&b))
    };
    if matches_ascii(b"ISO-8859-1")
        || matches_ascii(b"ISO8859-1")
        || matches_ascii(b"ISO8859_1")
        || matches_ascii(b"ISO_8859_1")
        || matches_ascii(b"8859_1")
        || matches_ascii(b"8859-1")
        || matches_ascii(b"LATIN1")
        || matches_ascii(b"ISO-LATIN-1")
        || matches_ascii(b"CP819")
        || matches_ascii(b"IBM819")
    {
        ENC_ISO8859_1
    } else if matches_ascii(b"UTF-8") || matches_ascii(b"UTF8") || matches_ascii(b"UTF_8") {
        ENC_UTF8
    } else if matches_ascii(b"US-ASCII")
        || matches_ascii(b"ASCII")
        || matches_ascii(b"ASCII7")
        || matches_ascii(b"ANSI_X3.4-1968")
        || matches_ascii(b"ISO646-US")
        || matches_ascii(b"CP367")
        || matches_ascii(b"IBM367")
    {
        ENC_US_ASCII
    } else if matches_ascii(b"UTF-16BE")
        || matches_ascii(b"UTF-16")
        || matches_ascii(b"UTF16")
        || matches_ascii(b"UTF_16")
        || matches_ascii(b"UNICODEBIGUNMARKED")
        || matches_ascii(b"ISO-10646-UCS-2")
        || matches_ascii(b"UCS-2")
    {
        ENC_UTF16BE
    } else if matches_ascii(b"UTF-16LE") || matches_ascii(b"UNICODELITTLEUNMARKED") {
        ENC_UTF16LE
    } else {
        -1
    }
}

pub(in crate::execution) fn code(name: &[u16]) -> Option<i32> {
    let matches = |label: &[u8]| {
        let mut units = name
            .iter()
            .copied()
            .filter(|&unit| !u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_whitespace()));
        label.iter().all(|&byte| {
            units
                .next()
                .and_then(|unit| u8::try_from(unit).ok())
                .is_some_and(|unit| unit.eq_ignore_ascii_case(&byte))
        }) && units.next().is_none()
    };
    if [b"CP1252".as_slice(), b"WINDOWS-1252"]
        .into_iter()
        .any(matches)
    {
        Some(FIRST)
    } else if [b"CP1251".as_slice(), b"WINDOWS-1251"]
        .into_iter()
        .any(matches)
    {
        Some(FIRST + 1)
    } else if [b"SHIFT_JIS".as_slice(), b"SHIFT-JIS", b"SJIS", b"MS932"]
        .into_iter()
        .any(matches)
    {
        Some(FIRST + 2)
    } else if [b"GBK".as_slice(), b"GB2312"].into_iter().any(matches) {
        Some(FIRST + 3)
    } else {
        None
    }
}

pub(in crate::execution) fn encoding(code: i32) -> Option<&'static Encoding> {
    [WINDOWS_1252, WINDOWS_1251, SHIFT_JIS, GBK]
        .get(usize::try_from(code.checked_sub(FIRST)?).ok()?)
        .copied()
}

pub(super) fn encode(units: &[u16], encoding: &'static Encoding) -> Vec<u8> {
    let mut input = units;
    let mut encoder = encoding.new_encoder();
    let mut out = Vec::with_capacity(units.len());
    let mut buffer = [0; 256];
    loop {
        let (result, read, written) =
            encoder.encode_from_utf16_without_replacement(input, &mut buffer, true);
        out.extend_from_slice(&buffer[..written]);
        input = &input[read..];
        match result {
            EncoderResult::InputEmpty => return out,
            EncoderResult::OutputFull => (),
            EncoderResult::Unmappable(_) => out.push(b'?'),
        }
    }
}

pub(in crate::execution) fn encode_char(unit: u16, encoding: &'static Encoding) -> i32 {
    let mut out = [0; 8];
    let (result, _, written) = encoding
        .new_encoder()
        .encode_from_utf16_without_replacement(&[unit], &mut out, true);
    match (result, written) {
        (EncoderResult::InputEmpty, 1) => i32::from(out[0]),
        (EncoderResult::InputEmpty, 2) => i32::from(u16::from_be_bytes([out[0], out[1]])),
        _ => i32::from(b'?'),
    }
}

/// Reads at most one UTF-16 unit. The high word holds up to three buffered
/// bytes or a low surrogate. The low word is the unit, EOF, or NEED_BYTE.
fn pack(state: i32, unit: i32) -> i64 {
    (i64::from(state) << 32) | i64::from(unit as u32)
}

pub(in crate::execution) fn reader_step(code: i32, state: i32, next: i32) -> Option<i64> {
    Some(match code {
        ENC_ISO8859_1 => pack(EMPTY, next),
        ENC_UTF8 => stream_step(UTF_8, state, next),
        ENC_US_ASCII => pack(EMPTY, if next >= 128 { 0xfffd } else { next }),
        ENC_UTF16BE | ENC_UTF16LE => {
            if next == NEED_BYTE {
                pack(state, NEED_BYTE)
            } else if next == EMPTY {
                pack(EMPTY, if state == EMPTY { EMPTY } else { 0xfffd })
            } else if state == EMPTY {
                pack(next, NEED_BYTE)
            } else {
                let unit = if code == ENC_UTF16LE {
                    (next << 8) | state
                } else {
                    (state << 8) | next
                };
                pack(EMPTY, unit)
            }
        }
        _ => stream_step(encoding(code)?, state, next),
    })
}

fn stream_step(encoding: &'static Encoding, state: i32, next: i32) -> i64 {
    if state >= LOW_SURROGATE {
        return pack(EMPTY, state - LOW_SURROGATE);
    }
    let raw = if state > 0 { state as u32 } else { 1 };
    let mut len = ((31 - raw.leading_zeros()) / 8) as usize;
    let mut bytes = raw.to_le_bytes();
    if let Ok(byte) = u8::try_from(next) {
        bytes[len] = byte;
        len += 1;
    }

    let buffer = |rest: &[u8]| -> i32 {
        if rest.is_empty() {
            return EMPTY;
        }
        let mut value = 1u32 << (rest.len() * 8);
        for (index, &byte) in rest.iter().enumerate() {
            value |= u32::from(byte) << (index * 8);
        }
        value as i32
    };
    for size in 1..=len {
        let mut units = [0; 8];
        let last = next == EMPTY && size == len;
        let (result, read, written) = encoding
            .new_decoder_without_bom_handling()
            .decode_to_utf16_without_replacement(&bytes[..size], &mut units, last);
        if written != 0 {
            let pending = if written == 2 {
                LOW_SURROGATE + i32::from(units[1])
            } else {
                buffer(&bytes[read..len])
            };
            return pack(pending, i32::from(units[0]));
        }
        if let DecoderResult::Malformed(_, consumed_after) = result {
            return pack(
                buffer(&bytes[read - usize::from(consumed_after)..len]),
                0xfffd,
            );
        }
    }
    if len == 4 {
        return pack(EMPTY, 0xfffd);
    }
    pack(
        buffer(&bytes[..len]),
        if next == EMPTY { EMPTY } else { NEED_BYTE },
    )
}
