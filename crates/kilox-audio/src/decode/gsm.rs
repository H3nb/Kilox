// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room ETSI GSM 06.10 (RPE-LTP) decoder for Microsoft WAVE GSM 6.10 (`0x0031`).
//!
//! Each 65-byte MS-GSM 6.10 block packs two 260-bit frames (520 bits total, LSB-first)
//! decoding to 320 mono 16-bit PCM samples.

use super::{AudioDecodeError, MAX_DECODED_AUDIO_BYTES};

pub(super) const MS_GSM_BLOCK_BYTES: usize = 65;
const SAMPLES_PER_FRAME: usize = 160;
const SAMPLES_PER_BLOCK: usize = SAMPLES_PER_FRAME * 2;

const FAC: [i16; 8] = [18431, 20479, 22527, 24575, 26623, 28671, 30719, 32767];
const QLB: [i16; 4] = [3277, 11469, 21299, 32767];
const MIC: [i16; 8] = [-32, -32, -16, -16, -8, -8, -4, -4];
const INVA: [i16; 8] = [13107, 13107, 13107, 13107, 19223, 17476, 31454, 29708];
const B_OFFSET: [i16; 8] = [0, 0, 2048, -2560, 94, -1792, -341, -1144];
const LAR_BITS: [u8; 8] = [6, 6, 5, 5, 4, 4, 3, 3];

#[inline]
fn gsm_add(a: i16, b: i16) -> i16 {
    (i32::from(a) + i32::from(b)).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

#[inline]
fn gsm_sub(a: i16, b: i16) -> i16 {
    (i32::from(a) - i32::from(b)).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

#[inline]
fn gsm_mult_r(a: i16, b: i16) -> i16 {
    if a == i16::MIN && b == i16::MIN {
        i16::MAX
    } else {
        ((i32::from(a) * i32::from(b) + 16_384) >> 15) as i16
    }
}

#[inline]
fn gsm_asr(a: i16, n: i32) -> i16 {
    if n >= 16 {
        if a < 0 {
            -1
        } else {
            0
        }
    } else if n <= -16 {
        0
    } else if n < 0 {
        a.wrapping_shl((-n) as u32)
    } else {
        a >> n
    }
}

#[inline]
fn gsm_asl(a: i16, n: i32) -> i16 {
    if n >= 16 {
        0
    } else if n <= -16 {
        if a < 0 {
            -1
        } else {
            0
        }
    } else if n < 0 {
        gsm_asr(a, -n)
    } else {
        a.wrapping_shl(n as u32)
    }
}

struct LsbBitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
}

impl<'a> LsbBitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, bit_pos: 0 }
    }

    fn read(&mut self, count: u8) -> u16 {
        let mut out = 0u16;
        for shift in 0..count {
            let byte = self.bytes[self.bit_pos / 8];
            let bit = (byte >> (self.bit_pos % 8)) & 1;
            out |= u16::from(bit) << shift;
            self.bit_pos += 1;
        }
        out
    }
}

struct SubframeParams {
    nc: u16,
    bc: u16,
    mc: u16,
    xmaxc: u16,
    xmc: [u16; 13],
}

struct FrameParams {
    larc: [u16; 8],
    subframes: [SubframeParams; 4],
}

impl FrameParams {
    fn read(reader: &mut LsbBitReader<'_>) -> Self {
        let mut larc = [0u16; 8];
        for (dst, &bits) in larc.iter_mut().zip(&LAR_BITS) {
            *dst = reader.read(bits);
        }
        let mut subframes = core::array::from_fn(|_| SubframeParams {
            nc: 0,
            bc: 0,
            mc: 0,
            xmaxc: 0,
            xmc: [0; 13],
        });
        for sf in &mut subframes {
            sf.nc = reader.read(7);
            sf.bc = reader.read(2);
            sf.mc = reader.read(2);
            sf.xmaxc = reader.read(6);
            for pulse in &mut sf.xmc {
                *pulse = reader.read(3);
            }
        }
        Self { larc, subframes }
    }
}

struct GsmDecoder {
    dp0: [i16; 160],
    larpp_prev: [i16; 8],
    v: [i16; 9],
    nrp: i16,
    msr: i16,
}

impl GsmDecoder {
    fn new() -> Self {
        Self {
            dp0: [0; 160],
            larpp_prev: [0; 8],
            v: [0; 9],
            nrp: 40,
            msr: 0,
        }
    }

    fn decode_frame(&mut self, params: &FrameParams, out: &mut [i16; SAMPLES_PER_FRAME]) {
        let mut wt = [0i16; SAMPLES_PER_FRAME];
        for (sf_idx, sf) in params.subframes.iter().enumerate() {
            let erp = rpe_decode(sf.mc, sf.xmaxc, &sf.xmc);
            self.long_term_synthesis(sf.nc, sf.bc, &erp);
            wt[sf_idx * 40..(sf_idx + 1) * 40].copy_from_slice(&self.dp0[120..160]);
        }

        let mut larpp_curr = [0i16; 8];
        for i in 0..8 {
            let mut temp1 = (params.larc[i] as i16 + MIC[i]).wrapping_shl(10);
            let temp2 = gsm_asl(B_OFFSET[i], 1);
            temp1 = gsm_sub(temp1, temp2);
            temp1 = gsm_mult_r(INVA[i], temp1);
            larpp_curr[i] = gsm_add(temp1, temp1);
        }

        // Four piecewise-interpolated LAR segments across the 160-sample frame (ETSI 4.2.9).
        let mut larp = [0i16; 8];
        let mut rp = [0i16; 8];

        // Segment 0: samples 0..13
        for i in 0..8 {
            let sum = gsm_add(self.larpp_prev[i] >> 2, larpp_curr[i] >> 2);
            larp[i] = gsm_add(sum, self.larpp_prev[i] >> 1);
        }
        larp_to_rp(&larp, &mut rp);
        self.short_term_synthesis(&rp, &wt[0..13], &mut out[0..13]);

        // Segment 1: samples 13..27
        for i in 0..8 {
            larp[i] = gsm_add(self.larpp_prev[i] >> 1, larpp_curr[i] >> 1);
        }
        larp_to_rp(&larp, &mut rp);
        self.short_term_synthesis(&rp, &wt[13..27], &mut out[13..27]);

        // Segment 2: samples 27..40
        for i in 0..8 {
            let sum = gsm_add(self.larpp_prev[i] >> 2, larpp_curr[i] >> 2);
            larp[i] = gsm_add(sum, larpp_curr[i] >> 1);
        }
        larp_to_rp(&larp, &mut rp);
        self.short_term_synthesis(&rp, &wt[27..40], &mut out[27..40]);

        // Segment 3: samples 40..160
        larp_to_rp(&larpp_curr, &mut rp);
        self.short_term_synthesis(&rp, &wt[40..160], &mut out[40..160]);

        self.larpp_prev = larpp_curr;

        // Postprocessing de-emphasis filter (ETSI 4.3.5).
        for sample in out.iter_mut() {
            let tmp = gsm_mult_r(28_180, self.msr);
            self.msr = gsm_add(*sample, tmp);
            *sample = gsm_add(self.msr, self.msr) & !7;
        }
    }

    fn long_term_synthesis(&mut self, nc: u16, bc: u16, erp: &[i16; 40]) {
        // Shift previous 120 samples down to make room for 40 new samples at [120..160].
        self.dp0.copy_within(40..160, 0);

        let nr = if (40..=120).contains(&nc) {
            nc as i16
        } else {
            self.nrp
        };
        self.nrp = nr;
        let brp = QLB[usize::from(bc & 3)];
        let lag = nr as usize;

        for (k, &erp_k) in erp.iter().enumerate() {
            let drpp = gsm_mult_r(brp, self.dp0[120 + k - lag]);
            self.dp0[120 + k] = gsm_add(erp_k, drpp);
        }
    }

    fn short_term_synthesis(&mut self, rp: &[i16; 8], wt: &[i16], out: &mut [i16]) {
        for (&wt_k, dst) in wt.iter().zip(out.iter_mut()) {
            let mut sri = wt_k;
            for i in (0..8).rev() {
                let rpi = rp[i];
                let v_i = self.v[i];
                sri = gsm_sub(sri, gsm_mult_r(rpi, v_i));
                self.v[i + 1] = gsm_add(v_i, gsm_mult_r(rpi, sri));
            }
            self.v[0] = sri;
            *dst = sri;
        }
    }
}

fn larp_to_rp(larp: &[i16; 8], rp: &mut [i16; 8]) {
    for i in 0..8 {
        let mut temp = if larp[i] == i16::MIN {
            i16::MAX
        } else {
            larp[i].abs()
        };
        if temp < 11_059 {
            temp = temp.wrapping_shl(1);
        } else if temp < 20_070 {
            temp = temp.wrapping_add(11_059);
        } else {
            temp = gsm_add(temp >> 2, 26_112);
        }
        rp[i] = if larp[i] < 0 { -temp } else { temp };
    }
}

fn rpe_decode(mc: u16, xmaxc: u16, xmc: &[u16; 13]) -> [i16; 40] {
    let mut exp: i16 = if xmaxc > 15 {
        ((xmaxc >> 3) - 1) as i16
    } else {
        0
    };
    let mut mant: i16 = (xmaxc as i16) - (exp << 3);
    if mant == 0 {
        exp = -4;
        mant = 7;
    } else {
        while mant <= 7 {
            mant = (mant << 1) | 1;
            exp -= 1;
        }
        mant -= 8;
    }

    let temp1 = FAC[(mant as usize).min(7)];
    let temp2 = gsm_sub(6, exp);
    let temp3 = gsm_asl(1, i32::from(gsm_sub(temp2, 1)));

    let mut erp = [0i16; 40];
    let grid = usize::from(mc & 3);
    for (i, &pulse) in xmc.iter().enumerate() {
        let centered = (((pulse as i16) << 1) - 7).wrapping_shl(12);
        let scaled = gsm_mult_r(temp1, centered);
        let rounded = gsm_add(scaled, temp3);
        let pos = grid + i * 3;
        if pos < 40 {
            erp[pos] = gsm_asr(rounded, i32::from(temp2));
        }
    }
    erp
}

/// Decodes Microsoft WAVE GSM 6.10 (`0x0031`) data blocks into mono 16-bit PCM.
pub(super) fn decode_ms_gsm(
    data: &[u8],
    fact_frames: Option<usize>,
) -> Result<Box<[i16]>, AudioDecodeError> {
    let block_count = data.len() / MS_GSM_BLOCK_BYTES;
    if block_count == 0 {
        return Err(AudioDecodeError::Invalid);
    }
    let total_samples = block_count
        .checked_mul(SAMPLES_PER_BLOCK)
        .ok_or(AudioDecodeError::Invalid)?;
    if total_samples.saturating_mul(2) > MAX_DECODED_AUDIO_BYTES {
        return Err(AudioDecodeError::Invalid);
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(total_samples)
        .map_err(|_| AudioDecodeError::AllocationFailed)?;

    let mut decoder = GsmDecoder::new();
    let mut frame_pcm = [0i16; SAMPLES_PER_FRAME];
    for block in data.as_chunks::<MS_GSM_BLOCK_BYTES>().0 {
        let mut reader = LsbBitReader::new(block);
        let frame0 = FrameParams::read(&mut reader);
        decoder.decode_frame(&frame0, &mut frame_pcm);
        samples.extend_from_slice(&frame_pcm);
        let frame1 = FrameParams::read(&mut reader);
        decoder.decode_frame(&frame1, &mut frame_pcm);
        samples.extend_from_slice(&frame_pcm);
    }

    if let Some(target_frames) = fact_frames {
        if target_frames > 0 && target_frames < samples.len() {
            samples.truncate(target_frames);
        }
    }
    Ok(samples.into_boxed_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ms_gsm_610_block_deterministically() {
        // Non-zero synthetic 65-byte MS-GSM block produces 320 finite mono samples.
        let mut block = [0u8; MS_GSM_BLOCK_BYTES];
        for (i, slot) in block.iter_mut().enumerate() {
            *slot = ((i * 37 + 19) & 0xFF) as u8;
        }
        let pcm = decode_ms_gsm(&block, None).expect("decode 1 MS-GSM block");
        assert_eq!(pcm.len(), 320);
        assert!(pcm.iter().any(|&s| s != 0));

        // Fact chunk trims output cleanly.
        let trimmed = decode_ms_gsm(&block, Some(200)).expect("decode trimmed");
        assert_eq!(trimmed.len(), 200);

        // Short data (< 65 bytes) is rejected cleanly.
        assert_eq!(
            decode_ms_gsm(&block[..64], None),
            Err(AudioDecodeError::Invalid)
        );
    }
}
