// SPDX-License-Identifier: GPL-3.0-only
//! Pure-Rust ISO-BMFF (MP4/M4A/3GPP) and ADTS AAC metadata parser + 3GPP `samr` extractor.
//!
//! Keeps `kilox-vm` free of heavy codec crates:
//! - 3GPP `samr` (AMR-NB) tracks are demuxed directly into `amr::decode`.
//! - MP4/M4A/3GPP `mp4a` (AAC) and raw ADTS streams stay compact in the VM heap (`AacClip`)
//!   and stream-decode in `kilox-audio`.

use super::amr;
use super::midi::fnv64;
use super::wave::{Clip, WaveError, MAX_WAVE_BYTES};

const MIN_DURATION_NANOS: u64 = 1_000_000;
const ADTS_SAMPLE_RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct AacClip {
    pub bytes: Box<[u8]>,
    pub fnv64: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub duration_nanos: u64,
    pub is_isobmff: bool,
}

impl AacClip {
    pub fn duration(&self) -> u64 {
        self.duration_nanos
    }

    pub fn valid(&self) -> bool {
        !self.bytes.is_empty()
            && self.bytes.len() <= MAX_WAVE_BYTES
            && (1..=2).contains(&self.channels)
            && (1..=192_000).contains(&self.sample_rate_hz)
            && self.duration_nanos > 0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DecodedContainer {
    Aac(AacClip),
    Amr(Clip),
}

pub(super) fn looks_like_isobmff(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[4..8] == b"ftyp"
}

fn parse_adts_frame(bytes: &[u8], offset: usize) -> Option<(usize, u32, u16)> {
    let hdr = bytes.get(offset..offset + 7)?;
    // Syncword 0xFFF, layer == 0b00
    if hdr[0] != 0xFF || (hdr[1] & 0xF6) != 0xF0 {
        return None;
    }
    let sr_idx = usize::from((hdr[2] >> 2) & 0x0F);
    let sample_rate = *ADTS_SAMPLE_RATES.get(sr_idx)?;
    let ch_cfg = ((hdr[2] & 0x01) << 2) | ((hdr[3] >> 6) & 0x03);
    if ch_cfg == 0 || ch_cfg > 2 {
        return None;
    }
    let frame_len = ((usize::from(hdr[3] & 0x03)) << 11)
        | (usize::from(hdr[4]) << 3)
        | usize::from((hdr[5] >> 5) & 0x07);
    if frame_len < 7 || offset.checked_add(frame_len)? > bytes.len() {
        return None;
    }
    Some((frame_len, sample_rate, u16::from(ch_cfg)))
}

pub(super) fn looks_like_adts(bytes: &[u8]) -> bool {
    let Some((len0, sr0, ch0)) = parse_adts_frame(bytes, 0) else {
        return false;
    };
    let Some((_, sr1, ch1)) = parse_adts_frame(bytes, len0) else {
        return false;
    };
    sr0 == sr1 && ch0 == ch1
}

fn decode_adts(bytes: &[u8]) -> Result<AacClip, WaveError> {
    let (len0, sample_rate_hz, channels) = parse_adts_frame(bytes, 0).ok_or(WaveError::Invalid)?;
    let mut offset = len0;
    let mut frames = 1u64;
    while offset < bytes.len() {
        let Some((flen, sr, ch)) = parse_adts_frame(bytes, offset) else {
            break;
        };
        if sr != sample_rate_hz || ch != channels {
            break;
        }
        offset += flen;
        frames += 1;
    }
    if frames < 2 {
        return Err(WaveError::Invalid);
    }
    let total_samples = u128::from(frames) * 1024;
    let duration_nanos =
        u64::try_from((total_samples * 1_000_000_000u128).div_ceil(u128::from(sample_rate_hz)))
            .unwrap_or(u64::MAX / 2)
            .max(MIN_DURATION_NANOS);
    let mut owned = Vec::new();
    owned
        .try_reserve_exact(bytes.len())
        .map_err(|_| WaveError::AllocationFailed)?;
    owned.extend_from_slice(bytes);
    let hash = fnv64(&owned);
    Ok(AacClip {
        bytes: owned.into_boxed_slice(),
        fnv64: hash,
        sample_rate_hz,
        channels,
        duration_nanos,
        is_isobmff: false,
    })
}

fn u16_be(bytes: &[u8], at: usize) -> Option<u16> {
    let s = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn u32_be(bytes: &[u8], at: usize) -> Option<u32> {
    let s = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64_be(bytes: &[u8], at: usize) -> Option<u64> {
    let s = bytes.get(at..at + 8)?;
    Some(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

struct BoxIter<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BoxIter<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
}

impl<'a> Iterator for BoxIter<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos + 8 > self.data.len() {
            return None;
        }
        let raw_size = u32_be(self.data, self.pos)? as u64;
        let tag = [
            self.data[self.pos + 4],
            self.data[self.pos + 5],
            self.data[self.pos + 6],
            self.data[self.pos + 7],
        ];
        let (hdr, size) = if raw_size == 1 {
            let ext = u64_be(self.data, self.pos + 8)?;
            (16usize, usize::try_from(ext).ok()?)
        } else if raw_size == 0 {
            (8usize, self.data.len() - self.pos)
        } else {
            (8usize, usize::try_from(raw_size).ok()?)
        };
        if size < hdr || self.pos.checked_add(size)? > self.data.len() {
            return None;
        }
        let payload = &self.data[self.pos + hdr..self.pos + size];
        self.pos += size;
        Some((tag, payload))
    }
}

fn parse_duration_nanos(timescale: u32, duration: u64) -> Option<u64> {
    if timescale == 0 || duration == 0 {
        return None;
    }
    let nanos = (u128::from(duration) * 1_000_000_000u128).div_ceil(u128::from(timescale));
    Some(
        u64::try_from(nanos)
            .unwrap_or(u64::MAX / 2)
            .max(MIN_DURATION_NANOS),
    )
}

fn parse_mvhd_or_mdhd_duration(payload: &[u8]) -> Option<(u32, u64)> {
    let version = *payload.first()?;
    if version == 0 {
        let ts = u32_be(payload, 12)?;
        let dur = u64::from(u32_be(payload, 16)?);
        Some((ts, dur))
    } else if version == 1 {
        let ts = u32_be(payload, 20)?;
        let dur = u64_be(payload, 24)?;
        Some((ts, dur))
    } else {
        None
    }
}

#[derive(Clone, Copy)]
enum TrackCodec {
    Mp4a { sample_rate_hz: u32, channels: u16 },
    Samr,
}

fn parse_stsd(payload: &[u8]) -> Option<TrackCodec> {
    // FullBox: 4 bytes version/flags + 4 bytes entry_count
    let entry_count = u32_be(payload, 4)?;
    if entry_count == 0 {
        return None;
    }
    let entry_size = u32_be(payload, 8)? as usize;
    let entry_tag = payload.get(12..16)?;
    let entry = payload.get(8..8usize.checked_add(entry_size)?)?;
    match entry_tag {
        b"mp4a" => {
            // AudioSampleEntry: [size:4][tag:4][reserved:6][data_ref:2][reserved:8][ch:2][bits:2][predef:2][res:2][sr_hi:2][sr_lo:2]
            let channels = u16_be(entry, 24).unwrap_or(2).clamp(1, 2);
            let sample_rate_hz = u32::from(u16_be(entry, 32).unwrap_or(0));
            Some(TrackCodec::Mp4a {
                sample_rate_hz,
                channels,
            })
        }
        b"samr" => Some(TrackCodec::Samr),
        _ => None,
    }
}

/// Extracts raw AMR-NB frames from a 3GPP `samr` track (`stsz` + `stsc` + `stco`/`co64`)
/// and decodes them through `amr::decode`.
fn extract_samr_track(file: &[u8], stbl: &[u8]) -> Result<Clip, WaveError> {
    let mut sample_sizes: Vec<usize> = Vec::new();
    let mut uniform_size = 0usize;
    let mut sample_count = 0usize;
    let mut stsc_entries: Vec<(usize, usize)> = Vec::new(); // (first_chunk_1based, samples_per_chunk)
    let mut chunk_offsets: Vec<usize> = Vec::new();

    for (tag, body) in BoxIter::new(stbl) {
        match &tag {
            b"stsz" => {
                let sz = u32_be(body, 4).ok_or(WaveError::Invalid)? as usize;
                let count = u32_be(body, 8).ok_or(WaveError::Invalid)? as usize;
                if count == 0 || count > 200_000 {
                    return Err(WaveError::Invalid);
                }
                uniform_size = sz;
                sample_count = count;
                if sz == 0 {
                    sample_sizes
                        .try_reserve_exact(count)
                        .map_err(|_| WaveError::AllocationFailed)?;
                    for i in 0..count {
                        let s = u32_be(body, 12 + i * 4).ok_or(WaveError::Invalid)? as usize;
                        sample_sizes.push(s);
                    }
                }
            }
            b"stsc" => {
                let count = u32_be(body, 4).ok_or(WaveError::Invalid)? as usize;
                if count > 100_000 {
                    return Err(WaveError::Invalid);
                }
                stsc_entries
                    .try_reserve_exact(count)
                    .map_err(|_| WaveError::AllocationFailed)?;
                for i in 0..count {
                    let base = 8 + i * 12;
                    let first_chunk = u32_be(body, base).ok_or(WaveError::Invalid)? as usize;
                    let spc = u32_be(body, base + 4).ok_or(WaveError::Invalid)? as usize;
                    stsc_entries.push((first_chunk, spc));
                }
            }
            b"stco" => {
                let count = u32_be(body, 4).ok_or(WaveError::Invalid)? as usize;
                if count > 100_000 {
                    return Err(WaveError::Invalid);
                }
                chunk_offsets
                    .try_reserve_exact(count)
                    .map_err(|_| WaveError::AllocationFailed)?;
                for i in 0..count {
                    let off = u32_be(body, 8 + i * 4).ok_or(WaveError::Invalid)? as usize;
                    chunk_offsets.push(off);
                }
            }
            b"co64" => {
                let count = u32_be(body, 4).ok_or(WaveError::Invalid)? as usize;
                if count > 100_000 {
                    return Err(WaveError::Invalid);
                }
                chunk_offsets
                    .try_reserve_exact(count)
                    .map_err(|_| WaveError::AllocationFailed)?;
                for i in 0..count {
                    let off = usize::try_from(u64_be(body, 8 + i * 8).ok_or(WaveError::Invalid)?)
                        .map_err(|_| WaveError::Invalid)?;
                    chunk_offsets.push(off);
                }
            }
            _ => {}
        }
    }

    if sample_count == 0 || chunk_offsets.is_empty() || stsc_entries.is_empty() {
        return Err(WaveError::Invalid);
    }

    let mut amr_storage = Vec::new();
    amr_storage.extend_from_slice(b"#!AMR\n");
    let mut sample_idx = 0usize;
    let mut stsc_idx = 0usize;

    for (chunk_zero_idx, &chunk_off) in chunk_offsets.iter().enumerate() {
        let chunk_num = chunk_zero_idx + 1;
        while stsc_idx + 1 < stsc_entries.len() && stsc_entries[stsc_idx + 1].0 <= chunk_num {
            stsc_idx += 1;
        }
        let spc = stsc_entries[stsc_idx].1;
        let mut cursor = chunk_off;
        for _ in 0..spc {
            if sample_idx >= sample_count {
                break;
            }
            let sz = if uniform_size > 0 {
                uniform_size
            } else {
                *sample_sizes.get(sample_idx).ok_or(WaveError::Invalid)?
            };
            let end = cursor.checked_add(sz).ok_or(WaveError::Invalid)?;
            let slice = file.get(cursor..end).ok_or(WaveError::Invalid)?;
            if amr_storage.len().saturating_add(slice.len()) > MAX_WAVE_BYTES {
                return Err(WaveError::Invalid);
            }
            amr_storage
                .try_reserve(slice.len())
                .map_err(|_| WaveError::AllocationFailed)?;
            amr_storage.extend_from_slice(slice);
            cursor = end;
            sample_idx += 1;
        }
    }

    amr::decode(&amr_storage)
}

fn decode_isobmff(bytes: &[u8]) -> Result<DecodedContainer, WaveError> {
    let mut moov_payload = None;
    for (tag, payload) in BoxIter::new(bytes) {
        if &tag == b"moov" {
            moov_payload = Some(payload);
            break;
        }
    }
    let moov = moov_payload.ok_or(WaveError::Invalid)?;

    let mut movie_duration_nanos = None;
    let mut found_aac: Option<(u32, u16, u64)> = None;
    let mut found_samr_stbl: Option<&[u8]> = None;

    for (tag, payload) in BoxIter::new(moov) {
        if &tag == b"mvhd" {
            if let Some((ts, dur)) = parse_mvhd_or_mdhd_duration(payload) {
                movie_duration_nanos = parse_duration_nanos(ts, dur);
            }
        } else if &tag == b"trak" {
            let mut mdia_payload = None;
            for (ttag, tpay) in BoxIter::new(payload) {
                if &ttag == b"mdia" {
                    mdia_payload = Some(tpay);
                    break;
                }
            }
            let Some(mdia) = mdia_payload else {
                continue;
            };
            let mut track_ts = 0u32;
            let mut track_dur_nanos = None;
            let mut minf_payload = None;
            for (mtag, mpay) in BoxIter::new(mdia) {
                if &mtag == b"mdhd" {
                    if let Some((ts, dur)) = parse_mvhd_or_mdhd_duration(mpay) {
                        track_ts = ts;
                        track_dur_nanos = parse_duration_nanos(ts, dur);
                    }
                } else if &mtag == b"minf" {
                    minf_payload = Some(mpay);
                }
            }
            let Some(minf) = minf_payload else {
                continue;
            };
            let mut stbl_payload = None;
            for (ntag, npay) in BoxIter::new(minf) {
                if &ntag == b"stbl" {
                    stbl_payload = Some(npay);
                    break;
                }
            }
            let Some(stbl) = stbl_payload else {
                continue;
            };
            for (stag, spay) in BoxIter::new(stbl) {
                if &stag == b"stsd" {
                    match parse_stsd(spay) {
                        Some(TrackCodec::Mp4a {
                            sample_rate_hz,
                            channels,
                        }) => {
                            let sr = if (1..=192_000).contains(&sample_rate_hz) {
                                sample_rate_hz
                            } else if (1..=192_000).contains(&track_ts) {
                                track_ts
                            } else {
                                44_100
                            };
                            let dur = track_dur_nanos
                                .or(movie_duration_nanos)
                                .unwrap_or(MIN_DURATION_NANOS);
                            found_aac = Some((sr, channels, dur));
                        }
                        Some(TrackCodec::Samr) => {
                            found_samr_stbl = Some(stbl);
                        }
                        None => {}
                    }
                }
            }
        }
    }

    if let Some((sample_rate_hz, channels, duration_nanos)) = found_aac {
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(bytes.len())
            .map_err(|_| WaveError::AllocationFailed)?;
        owned.extend_from_slice(bytes);
        let hash = fnv64(&owned);
        return Ok(DecodedContainer::Aac(AacClip {
            bytes: owned.into_boxed_slice(),
            fnv64: hash,
            sample_rate_hz,
            channels,
            duration_nanos,
            is_isobmff: true,
        }));
    }

    if let Some(stbl) = found_samr_stbl {
        let clip = extract_samr_track(bytes, stbl)?;
        return Ok(DecodedContainer::Amr(clip));
    }

    Err(WaveError::Invalid)
}

pub(super) fn decode(bytes: &[u8]) -> Result<DecodedContainer, WaveError> {
    if bytes.is_empty() || bytes.len() > MAX_WAVE_BYTES {
        return Err(WaveError::Invalid);
    }
    if looks_like_isobmff(bytes) {
        decode_isobmff(bytes)
    } else if looks_like_adts(bytes) {
        Ok(DecodedContainer::Aac(decode_adts(bytes)?))
    } else {
        Err(WaveError::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_box(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parses_isobmff_mp4a_metadata_and_rejects_fake_adts_bitmap() {
        // Minimal synthetic M4A box tree: ftyp + moov(trak(mdia(mdhd + minf(stbl(stsd(mp4a))))))
        let ftyp = mp4_box(b"ftyp", b"M4A \x00\x00\x02\x00isom");
        let mut mdhd_body = vec![0u8; 24];
        mdhd_body[12..16].copy_from_slice(&44_100u32.to_be_bytes());
        mdhd_body[16..20].copy_from_slice(&88_200u32.to_be_bytes()); // 2.0s
        let mdhd = mp4_box(b"mdhd", &mdhd_body);

        let mut mp4a_entry = vec![0u8; 36];
        mp4a_entry[0..4].copy_from_slice(&36u32.to_be_bytes());
        mp4a_entry[4..8].copy_from_slice(b"mp4a");
        mp4a_entry[24..26].copy_from_slice(&2u16.to_be_bytes()); // stereo
        mp4a_entry[32..34].copy_from_slice(&44_100u16.to_be_bytes());
        let mut stsd_body = vec![0u8; 8];
        stsd_body[4..8].copy_from_slice(&1u32.to_be_bytes());
        stsd_body.extend_from_slice(&mp4a_entry);
        let stsd = mp4_box(b"stsd", &stsd_body);

        let stbl = mp4_box(b"stbl", &stsd);
        let minf = mp4_box(b"minf", &stbl);
        let mut mdia_body = Vec::new();
        mdia_body.extend_from_slice(&mdhd);
        mdia_body.extend_from_slice(&minf);
        let mdia = mp4_box(b"mdia", &mdia_body);
        let trak = mp4_box(b"trak", &mdia);
        let moov = mp4_box(b"moov", &trak);
        let mut m4a = Vec::new();
        m4a.extend_from_slice(&ftyp);
        m4a.extend_from_slice(&moov);

        assert!(looks_like_isobmff(&m4a));
        let DecodedContainer::Aac(clip) = decode(&m4a).expect("decode synthetic M4A") else {
            panic!("expected AacClip");
        };
        assert_eq!((clip.sample_rate_hz, clip.channels), (44_100, 2));
        assert_eq!(clip.duration_nanos, 2_000_000_000);
        assert!(clip.is_isobmff);

        // False-positive ADTS bitmap (`fff88008...`) must be rejected.
        let fake_adts = [
            0xff, 0xf8, 0x80, 0x08, 0x89, 0xc8, 0x89, 0x48, 0x89, 0x48, 0x89, 0x48, 0x89, 0xc8,
            0x80, 0x08, 0xff, 0xf8,
        ];
        assert!(!looks_like_adts(&fake_adts));
        assert_eq!(decode(&fake_adts), Err(WaveError::Invalid));
    }
}
