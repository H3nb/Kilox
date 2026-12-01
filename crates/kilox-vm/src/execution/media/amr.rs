// SPDX-License-Identifier: GPL-3.0-only
//! Bounded AMR-NB (RFC 4867 `.amr` storage format) decoder to 8 kHz mono 16-bit PCM.

use amr_nb::{rfc4867, Decoder, L_FRAME};

use super::wave::{Clip, WaveError, MAX_PCM_BYTES, MAX_WAVE_BYTES};

const AMR_NB_MAGIC: &[u8] = b"#!AMR\n";
const AMR_NB_SAMPLE_RATE: u32 = 8_000;

pub(super) fn is_amr_nb(bytes: &[u8]) -> bool {
    bytes.starts_with(AMR_NB_MAGIC)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Clip, WaveError> {
    if bytes.len() > MAX_WAVE_BYTES || !is_amr_nb(bytes) {
        return Err(WaveError::Invalid);
    }
    let reader = rfc4867::read_storage(bytes).map_err(|_| WaveError::Invalid)?;
    let mut decoder = Decoder::new();
    let mut samples: Vec<i16> = Vec::new();
    let mut frame_buf = [0i16; L_FRAME];
    let mut decoded_frames = 0usize;

    for frame_result in reader {
        let frame = match frame_result {
            Ok(frame) => frame,
            Err(_) if decoded_frames > 0 => break,
            Err(_) => return Err(WaveError::Invalid),
        };
        let next_samples = samples
            .len()
            .checked_add(L_FRAME)
            .ok_or(WaveError::Invalid)?;
        if next_samples.saturating_mul(2) > MAX_PCM_BYTES {
            return Err(WaveError::Invalid);
        }
        samples
            .try_reserve(L_FRAME)
            .map_err(|_| WaveError::AllocationFailed)?;
        decoder.decode(frame.frame_type, frame.mode, &frame.bits, &mut frame_buf);
        samples.extend_from_slice(&frame_buf);
        decoded_frames += 1;
    }

    if decoded_frames == 0 {
        return Err(WaveError::Invalid);
    }
    Ok(Clip {
        rate: AMR_NB_SAMPLE_RATE,
        channels: 1,
        samples: samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use amr_nb::{Dtx, Encoder, Mode};

    #[test]
    fn decodes_valid_rfc4867_amr_nb_stream_and_rejects_garbage() {
        let pcm: Vec<i16> = (0..L_FRAME * 5)
            .map(|n| (12_000.0 * (n as f64 * 440.0 * std::f64::consts::TAU / 8_000.0).sin()) as i16)
            .collect();
        let mut enc = Encoder::new(Dtx::Off);
        let frames: Vec<rfc4867::Frame> = pcm
            .as_chunks::<L_FRAME>()
            .0
            .iter()
            .map(|chunk| enc.encode(Mode::MR122, chunk))
            .collect();
        let encoded = rfc4867::write_storage(&frames).expect("encode AMR");

        let clip = decode(&encoded).expect("decode AMR-NB");
        assert_eq!((clip.rate, clip.channels), (8_000, 1));
        assert_eq!(clip.samples.len(), L_FRAME * 5);
        assert_eq!(clip.duration(), 100_000_000);
        let peak = clip
            .samples
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 1_000, "expected audible AMR output, got peak {peak}");

        assert_eq!(decode(b"NOT_AMR"), Err(WaveError::Invalid));
        assert_eq!(decode(b"#!AMR\n"), Err(WaveError::Invalid));
    }
}
