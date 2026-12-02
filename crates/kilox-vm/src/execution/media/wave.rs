// SPDX-License-Identifier: GPL-3.0-only
//! Bounded RIFF/WAVE decoding (PCM 8/16-bit, IMA ADPCM, A-law, µ-law, IEEE float).
//! Decoded samples are interleaved signed 16-bit PCM.

use super::mp3::{self, Mp3Clip, Mp3Error};

pub(super) const MAX_WAVE_BYTES: usize = 4 * 1_048_576;
pub(super) const MAX_PCM_BYTES: usize = 16 * 1_048_576;
pub(super) const NANOS_PER_SECOND: u64 = 1_000_000_000;

const FORMAT_PCM: u16 = 0x0001;
const FORMAT_IEEE_FLOAT: u16 = 0x0003;
const FORMAT_ALAW: u16 = 0x0006;
const FORMAT_MULAW: u16 = 0x0007;
const FORMAT_IMA_ADPCM: u16 = 0x0011;
const FORMAT_GSM610: u16 = 0x0031;
const FORMAT_MPEGLAYER3: u16 = 0x0055;

const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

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
            && self.samples.len().saturating_mul(2) <= MAX_PCM_BYTES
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

fn decode_alaw_sample(byte: u8) -> i16 {
    let value = byte ^ 0x55;
    let mut t = i32::from(value & 0x0F) << 4;
    let seg = (value & 0x70) >> 4;
    match seg {
        0 => t += 8,
        1 => t += 0x108,
        _ => {
            t += 0x108;
            t <<= seg - 1;
        }
    }
    if value & 0x80 != 0 {
        t as i16
    } else {
        (-t) as i16
    }
}

fn decode_mulaw_sample(byte: u8) -> i16 {
    let value = !byte;
    let mut t = (i32::from(value & 0x0F) << 3) + 0x84;
    t <<= (value & 0x70) >> 4;
    if value & 0x80 != 0 {
        (0x84 - t) as i16
    } else {
        (t - 0x84) as i16
    }
}

#[derive(Clone, Copy)]
struct ImaState {
    predictor: i32,
    index: usize,
}

impl ImaState {
    fn from_header(header: &[u8]) -> Self {
        let predictor = i32::from(i16::from_le_bytes([header[0], header[1]]));
        let index = usize::from(header[2]).min(IMA_STEP_TABLE.len() - 1);
        Self { predictor, index }
    }

    fn step(&mut self, nibble: u8) -> i16 {
        let code = usize::from(nibble & 0x0F);
        let step = IMA_STEP_TABLE[self.index];
        let mut diff = step >> 3;
        if code & 4 != 0 {
            diff += step;
        }
        if code & 2 != 0 {
            diff += step >> 1;
        }
        if code & 1 != 0 {
            diff += step >> 2;
        }
        if code & 8 != 0 {
            self.predictor -= diff;
        } else {
            self.predictor += diff;
        }
        self.predictor = self
            .predictor
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        let next_index = (self.index as i32 + IMA_INDEX_TABLE[code]).clamp(0, 88);
        self.index = next_index as usize;
        self.predictor as i16
    }
}

fn decode_ima_adpcm(
    data: &[u8],
    channels: u16,
    block_align: u16,
    samples_per_block_hint: Option<usize>,
    fact_frames: Option<usize>,
) -> Result<Box<[i16]>, WaveError> {
    let ch = usize::from(channels);
    let align = usize::from(block_align);
    let header_bytes = ch * 4;
    if align < header_bytes {
        return Err(WaveError::Invalid);
    }
    if ch == 2 && !(align - header_bytes).is_multiple_of(8) {
        return Err(WaveError::Invalid);
    }
    let full_block_frames = ((align - header_bytes) * 2 / ch) + 1;
    let block_frames = samples_per_block_hint
        .filter(|&n| n > 0 && n <= full_block_frames)
        .unwrap_or(full_block_frames);
    let block_count = data.len().div_ceil(align);
    let max_samples = block_count
        .checked_mul(block_frames)
        .and_then(|frames| frames.checked_mul(ch))
        .ok_or(WaveError::Invalid)?;
    if max_samples.saturating_mul(2) > MAX_PCM_BYTES {
        return Err(WaveError::Invalid);
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(max_samples)
        .map_err(|_| WaveError::AllocationFailed)?;

    for block in data.chunks(align) {
        if block.len() < header_bytes {
            break;
        }
        if ch == 1 {
            let mut state = ImaState::from_header(&block[..4]);
            let mut produced = 1usize;
            samples.push(state.predictor as i16);
            for &byte in &block[4..] {
                if produced >= block_frames {
                    break;
                }
                samples.push(state.step(byte & 0x0F));
                produced += 1;
                if produced >= block_frames {
                    break;
                }
                samples.push(state.step(byte >> 4));
                produced += 1;
            }
        } else {
            let mut left = ImaState::from_header(&block[..4]);
            let mut right = ImaState::from_header(&block[4..8]);
            let mut produced = 1usize;
            samples.push(left.predictor as i16);
            samples.push(right.predictor as i16);
            for pair in block[8..].as_chunks::<8>().0 {
                if produced >= block_frames {
                    break;
                }
                let mut l_buf = [0i16; 8];
                let mut r_buf = [0i16; 8];
                for i in 0..4 {
                    l_buf[i * 2] = left.step(pair[i] & 0x0F);
                    l_buf[i * 2 + 1] = left.step(pair[i] >> 4);
                    r_buf[i * 2] = right.step(pair[4 + i] & 0x0F);
                    r_buf[i * 2 + 1] = right.step(pair[4 + i] >> 4);
                }
                for i in 0..8 {
                    if produced >= block_frames {
                        break;
                    }
                    samples.push(l_buf[i]);
                    samples.push(r_buf[i]);
                    produced += 1;
                }
            }
        }
    }

    if let Some(target_frames) = fact_frames {
        let target_samples = target_frames.saturating_mul(ch);
        if target_samples > 0 && target_samples < samples.len() {
            samples.truncate(target_samples);
        }
    }
    Ok(samples.into_boxed_slice())
}

pub(super) enum DecodedWave {
    Pcm(Clip),
    Mp3(Mp3Clip),
}

#[cfg(test)]
pub(super) fn decode(bytes: &[u8]) -> Result<Clip, WaveError> {
    match decode_media(bytes)? {
        DecodedWave::Pcm(clip) => Ok(clip),
        DecodedWave::Mp3(_) => Err(WaveError::Invalid),
    }
}

pub(super) fn decode_media(bytes: &[u8]) -> Result<DecodedWave, WaveError> {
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
    let mut fact_frames = None;
    while !chunks.is_empty() {
        if chunks.len() < 8 {
            return Err(WaveError::Invalid);
        }
        let size = u32_at(chunks, 4)? as usize;
        let chunk_end = 8usize.checked_add(size).ok_or(WaveError::Invalid)?;
        let payload = chunks.get(8..chunk_end).ok_or(WaveError::Invalid)?;
        match &chunks[..4] {
            b"fmt " if format.is_none() && data.is_none() => format = Some(payload),
            b"data" if data.is_none() && format.is_some() => data = Some(payload),
            b"fact" if fact_frames.is_none() && payload.len() >= 4 => {
                fact_frames = Some(u32_at(payload, 0)? as usize);
            }
            b"fmt " | b"data" => return Err(WaveError::Invalid),
            _ => {}
        }
        let padded = chunk_end.checked_add(size % 2).ok_or(WaveError::Invalid)?;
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
    if !supported_format(channels, rate) {
        return Err(WaveError::Invalid);
    }

    if encoding == FORMAT_MPEGLAYER3 {
        let clip = mp3::decode(data).map_err(|err| match err {
            Mp3Error::Invalid => WaveError::Invalid,
            Mp3Error::AllocationFailed => WaveError::AllocationFailed,
        })?;
        return Ok(DecodedWave::Mp3(clip));
    }

    let samples: Box<[i16]> = match encoding {
        FORMAT_PCM => {
            if !matches!(bits, 8 | 16)
                || align != channels * (bits / 8)
                || (byte_rate != 0 && byte_rate != rate * u32::from(align))
                || !data.len().is_multiple_of(usize::from(align))
            {
                return Err(WaveError::Invalid);
            }
            let sample_count = data.len() / usize::from(bits / 8);
            if sample_count.saturating_mul(2) > MAX_PCM_BYTES {
                return Err(WaveError::Invalid);
            }
            let mut out = Vec::new();
            out.try_reserve_exact(sample_count)
                .map_err(|_| WaveError::AllocationFailed)?;
            if bits == 8 {
                out.extend(data.iter().map(|&sample| (i16::from(sample) - 128) * 256));
            } else {
                out.extend(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&sample| i16::from_le_bytes(sample)),
                );
            }
            out.into_boxed_slice()
        }
        FORMAT_IMA_ADPCM => {
            if !matches!(bits, 4 | 0) {
                return Err(WaveError::Invalid);
            }
            let samples_per_block = if format.len() >= 20 && u16_at(format, 16)? >= 2 {
                Some(usize::from(u16_at(format, 18)?))
            } else {
                None
            };
            decode_ima_adpcm(data, channels, align, samples_per_block, fact_frames)?
        }
        FORMAT_GSM610 => {
            if channels != 1 || usize::from(align) != super::gsm::MS_GSM_BLOCK_BYTES {
                return Err(WaveError::Invalid);
            }
            super::gsm::decode_ms_gsm(data, fact_frames)?
        }
        FORMAT_ALAW | FORMAT_MULAW => {
            if bits != 8
                || align != channels
                || !data.len().is_multiple_of(usize::from(channels))
                || data.len().saturating_mul(2) > MAX_PCM_BYTES
            {
                return Err(WaveError::Invalid);
            }
            let mut out = Vec::new();
            out.try_reserve_exact(data.len())
                .map_err(|_| WaveError::AllocationFailed)?;
            if encoding == FORMAT_ALAW {
                out.extend(data.iter().map(|&b| decode_alaw_sample(b)));
            } else {
                out.extend(data.iter().map(|&b| decode_mulaw_sample(b)));
            }
            out.into_boxed_slice()
        }
        FORMAT_IEEE_FLOAT => {
            if bits != 32 || align != channels * 4 || !data.len().is_multiple_of(usize::from(align))
            {
                return Err(WaveError::Invalid);
            }
            let sample_count = data.len() / 4;
            if sample_count.saturating_mul(2) > MAX_PCM_BYTES {
                return Err(WaveError::Invalid);
            }
            let mut out = Vec::new();
            out.try_reserve_exact(sample_count)
                .map_err(|_| WaveError::AllocationFailed)?;
            out.extend(data.as_chunks::<4>().0.iter().map(|&raw| {
                let sample = f32::from_le_bytes(raw);
                if sample.is_finite() {
                    (sample.clamp(-1.0, 1.0) * 32_767.0) as i16
                } else {
                    0
                }
            }));
            out.into_boxed_slice()
        }
        _ => return Err(WaveError::Invalid),
    };

    Ok(DecodedWave::Pcm(Clip {
        rate,
        channels,
        samples,
    }))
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

    #[test]
    fn decodes_mono_and_stereo_ima_adpcm() {
        // Mono IMA ADPCM: block_align=8 -> 1 header sample + 8 nibble samples = 9 samples.
        let mut mono = Vec::new();
        mono.extend_from_slice(b"RIFF");
        mono.extend_from_slice(&0u32.to_le_bytes()); // patched below
        mono.extend_from_slice(b"WAVEfmt ");
        mono.extend_from_slice(&20u32.to_le_bytes());
        mono.extend_from_slice(&FORMAT_IMA_ADPCM.to_le_bytes());
        mono.extend_from_slice(&1u16.to_le_bytes()); // 1 ch
        mono.extend_from_slice(&8_000u32.to_le_bytes());
        mono.extend_from_slice(&4_000u32.to_le_bytes());
        mono.extend_from_slice(&8u16.to_le_bytes()); // block align
        mono.extend_from_slice(&4u16.to_le_bytes()); // bits
        mono.extend_from_slice(&2u16.to_le_bytes()); // cbSize
        mono.extend_from_slice(&9u16.to_le_bytes()); // samples/block
        mono.extend_from_slice(b"fact");
        mono.extend_from_slice(&4u32.to_le_bytes());
        mono.extend_from_slice(&7u32.to_le_bytes()); // trim to 7 frames
        mono.extend_from_slice(b"data");
        mono.extend_from_slice(&8u32.to_le_bytes());
        // Header: predictor=1000, index=20, reserved=0; 4 bytes of nibbles
        mono.extend_from_slice(&1000i16.to_le_bytes());
        mono.push(20);
        mono.push(0);
        mono.extend_from_slice(&[0x73, 0x8F, 0x12, 0x9A]);
        let size = (mono.len() - 8) as u32;
        mono[4..8].copy_from_slice(&size.to_le_bytes());

        let clip = decode(&mono).unwrap();
        assert_eq!(
            (clip.rate, clip.channels, clip.samples.len()),
            (8_000, 1, 7)
        );
        assert_eq!(clip.samples[0], 1000);
        assert_ne!(clip.samples[1], 1000);

        // Stereo IMA ADPCM: block_align=16 -> 8-byte header + 8-byte pair -> 9 stereo frames.
        let mut stereo = Vec::new();
        stereo.extend_from_slice(b"RIFF");
        stereo.extend_from_slice(&0u32.to_le_bytes());
        stereo.extend_from_slice(b"WAVEfmt ");
        stereo.extend_from_slice(&20u32.to_le_bytes());
        stereo.extend_from_slice(&FORMAT_IMA_ADPCM.to_le_bytes());
        stereo.extend_from_slice(&2u16.to_le_bytes());
        stereo.extend_from_slice(&11_025u32.to_le_bytes());
        stereo.extend_from_slice(&11_025u32.to_le_bytes());
        stereo.extend_from_slice(&16u16.to_le_bytes());
        stereo.extend_from_slice(&4u16.to_le_bytes());
        stereo.extend_from_slice(&2u16.to_le_bytes());
        stereo.extend_from_slice(&9u16.to_le_bytes());
        stereo.extend_from_slice(b"data");
        stereo.extend_from_slice(&16u32.to_le_bytes());
        stereo.extend_from_slice(&500i16.to_le_bytes());
        stereo.extend_from_slice(&[10, 0]);
        stereo.extend_from_slice(&(-500i16).to_le_bytes());
        stereo.extend_from_slice(&[10, 0]);
        stereo.extend_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x88, 0x99, 0xAA, 0xBB]);
        let size = (stereo.len() - 8) as u32;
        stereo[4..8].copy_from_slice(&size.to_le_bytes());

        let sclip = decode(&stereo).unwrap();
        assert_eq!((sclip.rate, sclip.channels, sclip.frames()), (11_025, 2, 9));
        assert_eq!((sclip.samples[0], sclip.samples[1]), (500, -500));
    }

    #[test]
    fn decodes_alaw_mulaw_and_ieee_float() {
        for encoding in [FORMAT_ALAW, FORMAT_MULAW] {
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&38u32.to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16u32.to_le_bytes());
            wav.extend_from_slice(&encoding.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&8_000u32.to_le_bytes());
            wav.extend_from_slice(&8_000u32.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&8u16.to_le_bytes());
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&2u32.to_le_bytes());
            wav.extend_from_slice(&[0x00, 0xFF]);
            let clip = decode(&wav).unwrap();
            assert_eq!(clip.samples.len(), 2);
        }

        let mut flt = Vec::new();
        flt.extend_from_slice(b"RIFF");
        flt.extend_from_slice(&44u32.to_le_bytes());
        flt.extend_from_slice(b"WAVEfmt ");
        flt.extend_from_slice(&16u32.to_le_bytes());
        flt.extend_from_slice(&FORMAT_IEEE_FLOAT.to_le_bytes());
        flt.extend_from_slice(&1u16.to_le_bytes());
        flt.extend_from_slice(&16_000u32.to_le_bytes());
        flt.extend_from_slice(&64_000u32.to_le_bytes());
        flt.extend_from_slice(&4u16.to_le_bytes());
        flt.extend_from_slice(&32u16.to_le_bytes());
        flt.extend_from_slice(b"data");
        flt.extend_from_slice(&8u32.to_le_bytes());
        flt.extend_from_slice(&0.5f32.to_le_bytes());
        flt.extend_from_slice(&f32::NAN.to_le_bytes());
        let clip = decode(&flt).unwrap();
        assert_eq!(clip.samples[1], 0);
        assert!((clip.samples[0] - 16_383).abs() <= 1);
    }

    #[test]
    fn decodes_gsm_610_and_routes_mp3_in_wav_to_streaming_mp3() {
        // GSM 6.10 (0x0031): 1 block = 65 bytes -> 320 mono samples
        let mut gsm = Vec::new();
        gsm.extend_from_slice(b"RIFF");
        gsm.extend_from_slice(&0u32.to_le_bytes());
        gsm.extend_from_slice(b"WAVEfmt ");
        gsm.extend_from_slice(&20u32.to_le_bytes());
        gsm.extend_from_slice(&FORMAT_GSM610.to_le_bytes());
        gsm.extend_from_slice(&1u16.to_le_bytes());
        gsm.extend_from_slice(&8_000u32.to_le_bytes());
        gsm.extend_from_slice(&1_625u32.to_le_bytes());
        gsm.extend_from_slice(&65u16.to_le_bytes());
        gsm.extend_from_slice(&0u16.to_le_bytes());
        gsm.extend_from_slice(&2u16.to_le_bytes());
        gsm.extend_from_slice(&320u16.to_le_bytes());
        gsm.extend_from_slice(b"data");
        gsm.extend_from_slice(&65u32.to_le_bytes());
        gsm.extend((0..65u8).map(|i| i.wrapping_mul(29).wrapping_add(7)));
        gsm.push(0); // odd-size chunk pad byte
        let riff_len = (gsm.len() - 8) as u32;
        gsm[4..8].copy_from_slice(&riff_len.to_le_bytes());

        let DecodedWave::Pcm(gclip) = decode_media(&gsm).expect("decode GSM 6.10 WAV") else {
            panic!("expected PCM clip from GSM 6.10");
        };
        assert_eq!(
            (gclip.rate, gclip.channels, gclip.samples.len()),
            (8_000, 1, 320)
        );

        // WAVE 0x0055 (MP3 inside WAV): routes directly to streaming Mp3Clip
        let mut mp3_payload = Vec::new();
        for _ in 0..3 {
            let mut frame = vec![0u8; 104];
            frame[0] = 0xFF;
            frame[1] = 0xFB;
            frame[2] = 0x10;
            frame[3] = 0xC0;
            mp3_payload.extend_from_slice(&frame);
        }
        let mut wmp3 = Vec::new();
        wmp3.extend_from_slice(b"RIFF");
        wmp3.extend_from_slice(&0u32.to_le_bytes());
        wmp3.extend_from_slice(b"WAVEfmt ");
        wmp3.extend_from_slice(&16u32.to_le_bytes());
        wmp3.extend_from_slice(&FORMAT_MPEGLAYER3.to_le_bytes());
        wmp3.extend_from_slice(&1u16.to_le_bytes());
        wmp3.extend_from_slice(&44_100u32.to_le_bytes());
        wmp3.extend_from_slice(&4_000u32.to_le_bytes());
        wmp3.extend_from_slice(&1u16.to_le_bytes());
        wmp3.extend_from_slice(&0u16.to_le_bytes());
        wmp3.extend_from_slice(b"data");
        wmp3.extend_from_slice(&(mp3_payload.len() as u32).to_le_bytes());
        wmp3.extend_from_slice(&mp3_payload);
        let riff_len = (wmp3.len() - 8) as u32;
        wmp3[4..8].copy_from_slice(&riff_len.to_le_bytes());

        let DecodedWave::Mp3(mclip) = decode_media(&wmp3).expect("decode 0x0055 WAV") else {
            panic!("expected streaming Mp3Clip from WAVE 0x0055");
        };
        assert_eq!((mclip.sample_rate_hz, mclip.channels), (44_100, 1));
    }
}
