// SPDX-License-Identifier: GPL-3.0-only
use super::super::legacy_charset;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Charset {
    Utf8,
    Iso88591,
    Ascii,
    Utf16,
    Utf16Be,
    Utf16Le,
    Legacy(&'static encoding_rs::Encoding),
}

pub(super) fn parse_charset(units: &[u16]) -> Option<Charset> {
    if let Some(codec) = legacy_charset::code(units).and_then(legacy_charset::encoding) {
        return Some(Charset::Legacy(codec));
    }
    let mut normalized = Vec::with_capacity(units.len());
    for &unit in units {
        if unit > 0x7f {
            return None;
        }
        let b = (unit as u8).to_ascii_uppercase();
        if !b.is_ascii_whitespace() {
            normalized.push(b);
        }
    }
    match normalized.as_slice() {
        b"UTF-8" | b"UTF8" => Some(Charset::Utf8),
        b"ISO-8859-1" | b"ISO8859_1" | b"ISO8859-1" | b"ISO_8859-1" | b"8859_1" | b"LATIN1" => {
            Some(Charset::Iso88591)
        }
        b"US-ASCII" | b"ASCII" => Some(Charset::Ascii),
        b"UTF-16" | b"UTF16" | b"UNICODE" => Some(Charset::Utf16),
        b"UTF-16BE" | b"UTF16BE" | b"UNICODEBIGUNMARKED" | b"UNICODEBIG" => Some(Charset::Utf16Be),
        b"UTF-16LE" | b"UTF16LE" | b"UNICODELITTLEUNMARKED" | b"UNICODELITTLE" => {
            Some(Charset::Utf16Le)
        }
        _ => None,
    }
}

pub(super) fn decode_bytes_with_charset(bytes: &[i8], charset: Charset) -> Vec<u16> {
    let raw: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
    match charset {
        Charset::Legacy(codec) => codec
            .decode_without_bom_handling(&raw)
            .0
            .encode_utf16()
            .collect(),
        Charset::Utf8 => String::from_utf8_lossy(&raw).encode_utf16().collect(),
        Charset::Iso88591 => raw.into_iter().map(u16::from).collect(),
        Charset::Ascii => raw
            .into_iter()
            .map(|b| if b <= 0x7f { u16::from(b) } else { 0xfffd })
            .collect(),
        Charset::Utf16Be => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_be_bytes(pair))
            .collect(),
        Charset::Utf16Le => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect(),
        Charset::Utf16 => {
            let (le, slice) = if raw.starts_with(&[0xff, 0xfe]) {
                (true, &raw[2..])
            } else if raw.starts_with(&[0xfe, 0xff]) {
                (false, &raw[2..])
            } else {
                (false, raw.as_slice())
            };
            slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| {
                    if le {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                })
                .collect()
        }
    }
}

pub(super) fn encode_units_with_charset(units: &[u16], charset: Charset) -> Vec<u8> {
    match charset {
        Charset::Legacy(codec) => legacy_charset::encode(units, codec),
        Charset::Utf8 => String::from_utf16_lossy(units).into_bytes(),
        Charset::Iso88591 => units
            .iter()
            .map(|&u| if u <= 0xff { u as u8 } else { b'?' })
            .collect(),
        Charset::Ascii => units
            .iter()
            .map(|&u| if u <= 0x7f { u as u8 } else { b'?' })
            .collect(),
        Charset::Utf16Be => {
            let mut out = Vec::with_capacity(units.len() * 2);
            for &u in units {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
        Charset::Utf16Le => {
            let mut out = Vec::with_capacity(units.len() * 2);
            for &u in units {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out
        }
        Charset::Utf16 => {
            let mut out = Vec::with_capacity(2 + units.len() * 2);
            out.extend_from_slice(&[0xfe, 0xff]);
            for &u in units {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
    }
}
