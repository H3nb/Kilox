// SPDX-License-Identifier: MPL-2.0
use super::{AudioError, SoundBank, SoundFont, SoundFontError};
use std::io::{self, Cursor};
use std::sync::Arc;

impl SoundBank {
    pub(super) fn validate_and_parse(bytes: &[u8]) -> Result<Self, AudioError> {
        let bank =
            validate(bytes).map_err(|err| AudioError::SoundFont(SoundFontError::IoError(err)))?;
        std::panic::catch_unwind(|| Self::parse_validated(bank)).map_err(|_| {
            AudioError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "SoundFont parser rejected malformed data",
            ))
        })?
    }

    fn parse_validated(bytes: &[u8]) -> Result<Self, AudioError> {
        let font = SoundFont::new(&mut Cursor::new(bytes)).map_err(AudioError::SoundFont)?;
        Ok(Self {
            font: Arc::new(font),
        })
    }
}

const MAX_BYTES: usize = 256 * 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid SoundFont structure or limit",
    )
}

fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}

// Offsets below are fixed fields of records checked for exact width.
fn word(data: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([data[at], data[at + 1]]))
}

fn dword(data: &[u8], at: usize) -> usize {
    word(data, at) | (word(data, at + 2) << 16)
}

pub(super) fn bank_size(data: &[u8]) -> io::Result<usize> {
    check(data.len() >= 8 && &data[..4] == b"RIFF")?;
    let size = dword(data, 4);
    check((4..=MAX_BYTES - 8).contains(&size))?;
    Ok(size + 8)
}

fn chunk<'a>(src: &mut &'a [u8], tag: &[u8; 4]) -> io::Result<&'a [u8]> {
    check(src.len() >= 8 && &src[..4] == tag)?;
    let size = dword(src, 4);
    check(size.is_multiple_of(2) && size <= src.len() - 8)?;
    let (body, rest) = src[8..].split_at(size);
    *src = rest;
    Ok(body)
}

fn list<'a>(src: &mut &'a [u8], tag: &[u8; 4]) -> io::Result<&'a [u8]> {
    chunk(src, b"LIST")?.strip_prefix(tag).ok_or_else(invalid)
}

pub(super) fn validate(bytes: &[u8]) -> io::Result<&[u8]> {
    let bank = bytes.get(..bank_size(bytes)?).ok_or_else(invalid)?;
    let mut src = bank[8..].strip_prefix(b"sfbk").ok_or_else(invalid)?;
    let mut info = list(&mut src, b"INFO")?;
    check(info.len() <= 1024 * 1024)?;
    while !info.is_empty() {
        let id = info.first_chunk::<4>().copied().ok_or_else(invalid)?;
        let field = chunk(&mut info, &id)?;
        if matches!(&id, b"ifil" | b"iver") {
            check(field.len() == 4)?;
        }
    }
    let mut samples = list(&mut src, b"sdta")?;
    let count = chunk(&mut samples, b"smpl")?.len() / 2;
    if !samples.is_empty() {
        check(chunk(&mut samples, b"sm24")?.len() == count.next_multiple_of(2))?;
    }
    check(samples.is_empty())?;
    let mut tables = list(&mut src, b"pdta")?;
    check(src.is_empty())?;
    let presets = Zones::read(&mut tables, true)?;
    let instruments = Zones::read(&mut tables, false)?;
    let headers = table(&mut tables, b"shdr", 46)?;
    check(tables.is_empty() && headers.len() >= 92)?;
    presets.validate(41, instruments.headers.len() / 22 - 1)?;
    instruments.validate(53, headers.len() / 46 - 1)?;
    for sample in headers[..headers.len() - 46].as_chunks::<46>().0 {
        let start = dword(sample, 20);
        let end = dword(sample, 24);
        let lo = dword(sample, 28);
        let hi = dword(sample, 32);
        check(start < end && end <= count && dword(sample, 36) > 0)?;
        check((lo == 0 && hi == 0) || (start <= lo && lo <= hi && hi <= end))?;
        if matches!(word(sample, 44) & 0x7fff, 2 | 4 | 8) {
            check(word(sample, 42) < headers.len() / 46 - 1)?;
        }
    }
    Ok(bank)
}

fn table<'a>(src: &mut &'a [u8], tag: &[u8; 4], width: usize) -> io::Result<&'a [u8]> {
    let data = chunk(src, tag)?;
    check(data.len().is_multiple_of(width) && (1..=65536).contains(&(data.len() / width)))?;
    Ok(data)
}

struct Zones<'a> {
    headers: &'a [u8],
    width: usize,
    bags: &'a [u8],
    mods: usize,
    gens: &'a [u8],
}

impl<'a> Zones<'a> {
    fn read(src: &mut &'a [u8], preset: bool) -> io::Result<Self> {
        let (tags, width) = if preset {
            ([b"phdr", b"pbag", b"pmod", b"pgen"], 38)
        } else {
            ([b"inst", b"ibag", b"imod", b"igen"], 22)
        };
        let headers = table(src, tags[0], width)?;
        check(headers.len() >= 2 * width)?;
        Ok(Self {
            headers,
            width,
            bags: table(src, tags[1], 4)?,
            mods: table(src, tags[2], 10)?.len() / 10,
            gens: table(src, tags[3], 4)?,
        })
    }

    fn validate(&self, link: usize, targets: usize) -> io::Result<()> {
        // Terminal records point one past the live entries in each child table.
        let at = if self.width == 38 { 24 } else { 20 };
        let mut first = 0;
        let mut gen_start = 0;
        let mut mod_start = 0;
        check(word(self.headers, at) == 0 && dword(self.bags, 0) == 0)?;
        for header in self.headers.chunks_exact(self.width).skip(1) {
            let end = word(header, at);
            check(first < end && end < self.bags.len() / 4)?;
            for zone in first..end {
                let next = (zone + 1) * 4;
                let gen_end = word(self.bags, next);
                let mod_end = word(self.bags, next + 2);
                check(gen_start <= gen_end && gen_end < self.gens.len() / 4)?;
                check(mod_start <= mod_end && mod_end < self.mods)?;
                let mut linked = false;
                for generator in self.gens[gen_start * 4..gen_end * 4].as_chunks::<4>().0 {
                    check(!linked)?;
                    if matches!(word(generator, 0), 41 | 53) {
                        check(word(generator, 0) == link && word(generator, 2) < targets)?;
                        linked = true;
                    }
                }
                // Only the first zone may be global.
                check(linked || (zone == first && zone + 1 < end))?;
                gen_start = gen_end;
                mod_start = mod_end;
            }
            first = end;
        }
        check(
            first + 1 == self.bags.len() / 4
                && gen_start + 1 == self.gens.len() / 4
                && mod_start + 1 == self.mods,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn soundfont_admits_the_fixture_and_rejects_oversized_nested_chunks() {
        let mut data = include_bytes!("../../../tests/fixtures/embedding-sine.sf2").to_vec();
        validate(&data).unwrap();
        let samples = data.windows(4).position(|bytes| bytes == b"smpl").unwrap();
        data[samples + 4..samples + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        let error = validate(&data).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    use crate::SoundBank;
    const SINE: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");

    fn exercise(bytes: &[u8], valid: bool) {
        assert_eq!(SoundBank::from_bytes(bytes).is_ok(), valid);
        let mut stream = bytes;
        assert_eq!(SoundBank::from_reader(&mut stream).is_ok(), valid);
        let mut cursor = Cursor::new([b"prefix".as_slice(), bytes].concat());
        cursor.set_position(6);
        assert_eq!(SoundBank::from_seekable_reader(&mut cursor).is_ok(), valid);
        #[cfg(feature = "std-fs")]
        {
            let path = std::env::temp_dir().join(format!("kilox-sdk1a-{}.sf2", std::process::id()));
            let mut file = std::fs::File::create_new(&path).unwrap();
            std::io::Write::write_all(&mut file, bytes).unwrap();
            drop(file);
            let result = SoundBank::from_file(&path);
            std::fs::remove_file(path).unwrap();
            assert_eq!(result.is_ok(), valid);
        }
    }

    #[test]
    fn soundfont_entry_points_agree() {
        exercise(SINE, true);
        exercise(&SINE[..SINE.len() - 1], false);
        exercise(&SINE[..7], false);
        for (tag, offset, value) in [
            (b"RIFF", 4, 4),
            (b"RIFF", 4, MAX_BYTES as u32),
            (b"smpl", 4, u32::MAX),
            (b"phdr", 4, 74),
            (b"phdr", 8 + 38 + 24, 2),
            (b"inst", 8 + 22 + 20, 0),
            (b"pbag", 12, 2),
            (b"ibag", 12, 65538),
            (b"pgen", 8, 41 + 65536),
            (b"igen", 12, 53 + 65536),
            (b"shdr", 8 + 24, u32::MAX),
            (b"shdr", 8 + 28, 350),
        ] {
            let mut data = SINE.to_vec();
            let at = data.windows(4).position(|w| w == tag).unwrap() + offset;
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(validate(&data).is_err());
            exercise(&data, false);
        }
    }

    #[test]
    fn soundfont_stream_consumes_only_one_bank() {
        let mut oversized = SINE.to_vec();
        oversized[4..8].copy_from_slice(&(MAX_BYTES as u32).to_le_bytes());
        let mut reader = oversized.as_slice();
        assert!(SoundBank::from_reader(&mut reader).is_err());
        assert_eq!(reader, &SINE[8..]);
        let data = [SINE, SINE].concat();
        let mut stream = data.as_slice();
        SoundBank::from_reader(&mut stream).unwrap();
        assert_eq!(stream, SINE);
        let mut cursor = Cursor::new(data);
        cursor.set_position(SINE.len() as u64);
        SoundBank::from_seekable_reader(&mut cursor).unwrap();
        assert_eq!(cursor.position(), 2 * SINE.len() as u64);
    }
}
