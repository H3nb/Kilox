// SPDX-License-Identifier: GPL-3.0-only
//! Bounded RIFF/WAVE PCM decoding. Samples are interleaved signed 16-bit PCM.

pub(super) const MAX_WAVE_BYTES: usize = 1_048_576;
pub(super) const MAX_PCM_BYTES: usize = 4 * 1_048_576;
pub(super) const NANOS_PER_SECOND: u64 = 1_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Clip {
    pub rate: u32,
    pub channels: u16,
    pub samples: Box<[i16]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaveError {
    Invalid,
    AllocationFailed,
}

impl Clip {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    pub fn duration(&self) -> u64 {
        (self.frames() as u64 * NANOS_PER_SECOND).div_ceil(u64::from(self.rate))
    }

    pub fn frame_at(&self, nanos: u64) -> usize {
        (nanos.min(self.duration()) * u64::from(self.rate) / NANOS_PER_SECOND) as usize
    }

    pub fn valid(&self) -> bool {
        supported_format(self.channels, self.rate)
            && self.samples.len() <= MAX_WAVE_BYTES
            && self
                .samples
                .len()
                .is_multiple_of(usize::from(self.channels))
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, WaveError> {
    let data = bytes.get(at..at + 2).ok_or(WaveError::Invalid)?;
    Ok(u16::from_le_bytes([data[0], data[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, WaveError> {
    let data = bytes.get(at..at + 4).ok_or(WaveError::Invalid)?;
    Ok(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
}

fn supported_format(channels: u16, rate: u32) -> bool {
    (1..=2).contains(&channels) && (1..=192_000).contains(&rate)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Clip, WaveError> {
    if bytes.len() > MAX_WAVE_BYTES
        || !bytes.starts_with(b"RIFF")
        || bytes.get(8..12) != Some(b"WAVE")
    {
        return Err(WaveError::Invalid);
    }
    let end = (u32_at(bytes, 4)? as usize)
        .checked_add(8)
        .ok_or(WaveError::Invalid)?;
    if !(12..=bytes.len()).contains(&end) {
        return Err(WaveError::Invalid);
    }
    let mut chunks = &bytes[12..end];
    let mut format = None;
    let mut data = None;
    while !chunks.is_empty() {
        let size = u32_at(chunks, 4)? as usize;
        let end = 8usize.checked_add(size).ok_or(WaveError::Invalid)?;
        let payload = chunks.get(8..end).ok_or(WaveError::Invalid)?;
        match &chunks[..4] {
            b"fmt " if format.is_none() && data.is_none() => format = Some(payload),
            b"data" if data.is_none() && format.is_some() => data = Some(payload),
            b"fmt " | b"data" => return Err(WaveError::Invalid),
            _ => {}
        }
        let padded = end.checked_add(size % 2).ok_or(WaveError::Invalid)?;
        chunks = chunks.get(padded..).ok_or(WaveError::Invalid)?;
    }

    let (Some(format), Some(data)) = (format, data) else {
        return Err(WaveError::Invalid);
    };
    let encoding = u16_at(format, 0)?;
    let channels = u16_at(format, 2)?;
    let rate = u32_at(format, 4)?;
    let byte_rate = u32_at(format, 8)?;
    let align = u16_at(format, 12)?;
    let bits = u16_at(format, 14)?;
    if encoding != 1
        || !supported_format(channels, rate)
        || !matches!(bits, 8 | 16)
        || align != channels * (bits / 8)
        || byte_rate != rate * u32::from(align)
        || !data.len().is_multiple_of(usize::from(align))
    {
        return Err(WaveError::Invalid);
    }

    let mut samples = Vec::new();
    samples
        .try_reserve_exact(data.len() / usize::from(bits / 8))
        .map_err(|_| WaveError::AllocationFailed)?;
    if bits == 8 {
        samples.extend(data.iter().map(|&sample| (i16::from(sample) - 128) * 256));
    } else {
        samples.extend(
            data.as_chunks::<2>()
                .0
                .iter()
                .map(|&sample| i16::from_le_bytes(sample)),
        );
    }
    Ok(Clip {
        rate,
        channels,
        samples: samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_pcm_preserves_signed_interleaved_samples_and_rejects_truncation() {
        let bytes = b"RIFF\x28\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00\x40\x1f\x00\x00\x00\x7d\x00\x00\x04\x00\x10\x00data\x04\x00\x00\x00\x00\x80\xff\x7f";
        let clip = decode(bytes).unwrap();
        assert_eq!(
            (clip.rate, clip.channels, clip.duration()),
            (8_000, 2, 125_000)
        );
        assert_eq!(&*clip.samples, &[i16::MIN, i16::MAX]);
        assert_eq!(decode(&bytes[..bytes.len() - 1]), Err(WaveError::Invalid));
    }
}
