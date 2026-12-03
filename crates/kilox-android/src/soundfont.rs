// SPDX-License-Identifier: GPL-3.0-only
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use kilox_audio::{AudioError, SoundBank};

pub(crate) const MAX_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn load(path: &Path) -> Result<SoundBank, AudioError> {
    let file = File::open(path).map_err(AudioError::Io)?;
    let length = file.metadata().map_err(AudioError::Io)?.len();
    let mut reader = BufReader::new(file);
    validate(&mut reader, length).map_err(AudioError::Io)?;
    reader.rewind().map_err(AudioError::Io)?;
    SoundBank::from_reader(&mut reader)
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid SoundFont RIFF chunk bounds",
    )
}

fn header(reader: &mut (impl Read + Seek), limit: u64) -> io::Result<([u8; 4], u64, u64)> {
    if limit.saturating_sub(reader.stream_position()?) < 8 {
        return Err(invalid());
    }
    let mut header = [0; 8];
    reader.read_exact(&mut header)?;
    let [a, b, c, d, s0, s1, s2, s3] = header;
    let size = u64::from(u32::from_le_bytes([s0, s1, s2, s3]));
    let end = reader
        .stream_position()?
        .checked_add(size)
        .ok_or_else(invalid)?;
    if end > limit {
        return Err(invalid());
    }
    Ok(([a, b, c, d], size, end))
}

fn validate(reader: &mut (impl Read + Seek), length: u64) -> io::Result<()> {
    if length > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SoundFont exceeds 256 MiB",
        ));
    }
    // Bound each declared allocation to the actual file before rustysynth reads it.
    let (riff, size, riff_end) = header(reader, length)?;
    let mut form = [0; 4];
    if &riff != b"RIFF" || size < 4 {
        return Err(invalid());
    }
    reader.read_exact(&mut form)?;
    if &form != b"sfbk" {
        return Err(invalid());
    }
    for expected in [b"INFO", b"sdta", b"pdta"] {
        let (list, size, list_end) = header(reader, riff_end)?;
        if &list != b"LIST" || size < 4 {
            return Err(invalid());
        }
        reader.read_exact(&mut form)?;
        if &form != expected {
            return Err(invalid());
        }
        while reader.stream_position()? < list_end {
            let (id, size, end) = header(reader, list_end)?;
            if expected == b"INFO" && matches!(&id, b"ifil" | b"iver") && size != 4 {
                return Err(invalid());
            }
            reader.seek(SeekFrom::Start(end))?;
        }
    }
    if reader.stream_position()? != riff_end {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn soundfont_admits_the_fixture_and_rejects_oversized_nested_chunks() {
        let mut data = include_bytes!("../../../tests/fixtures/embedding-sine.sf2").to_vec();
        validate(&mut Cursor::new(&data), data.len() as u64).unwrap();
        let samples = data.windows(4).position(|bytes| bytes == b"smpl").unwrap();
        data[samples + 4..samples + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        let error = validate(&mut Cursor::new(&data), data.len() as u64).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
