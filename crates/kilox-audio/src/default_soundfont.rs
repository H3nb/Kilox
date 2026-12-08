// SPDX-License-Identifier: GPL-3.0-only
//! Compact lossless built-in General MIDI SoundBank derived from AOSP
//! `platform/external/sonivox` (`wt_22khz.c`, Apache-2.0).

use std::io::{self, Cursor};

use miniz_oxide::inflate::core::{
    decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF, DecompressorOxide,
};
use miniz_oxide::inflate::TINFLStatus;

use crate::{AudioError, SoundBank};

const BUILTIN_KXSF: &[u8] =
    include_bytes!("../../../assets/soundfonts/aosp-sonivox-eas-22k/bank.bin");

const KXSF_MAGIC: &[u8; 4] = b"KXSF";
const KXSF_VERSION: u8 = 1;
const MAX_DECOMPRESSED_BYTES: usize = 1024 * 1024;
const SF2_PAD_SAMPLES: usize = 46;
const MAX_NOISE_SAMPLES: usize = 48_000;

fn invalid(msg: &'static str) -> AudioError {
    AudioError::Io(io::Error::new(io::ErrorKind::InvalidData, msg))
}

fn inflate_raw(input: &[u8]) -> Result<Vec<u8>, AudioError> {
    let mut decompressor = Box::new(DecompressorOxide::new());
    let mut output = vec![0u8; 320 * 1024];
    let mut in_pos = 0usize;
    let mut out_pos = 0usize;

    loop {
        let (status, consumed, produced) = decompress(
            &mut decompressor,
            &input[in_pos..],
            &mut output,
            out_pos,
            TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        in_pos += consumed;
        out_pos += produced;

        match status {
            TINFLStatus::Done => {
                output.truncate(out_pos);
                return Ok(output);
            }
            TINFLStatus::HasMoreOutput => {
                if output.len() >= MAX_DECOMPRESSED_BYTES {
                    return Err(invalid("built-in SoundBank exceeds decompression budget"));
                }
                let next_len = output.len().saturating_mul(2).min(MAX_DECOMPRESSED_BYTES);
                output.resize(next_len, 0);
            }
            _ => return Err(invalid("corrupt built-in SoundBank deflate stream")),
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], AudioError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| invalid("built-in SoundBank length overflow"))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| invalid("truncated built-in SoundBank payload"))?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, AudioError> {
        Ok(self.take(1)?[0])
    }

    fn u16_le(&mut self) -> Result<u16, AudioError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32_le(&mut self) -> Result<u32, AudioError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

fn expand_kxsf_to_sf2(compressed: &[u8]) -> Result<Vec<u8>, AudioError> {
    let payload = inflate_raw(compressed)?;
    let mut reader = Reader::new(&payload);

    if reader.take(4)? != KXSF_MAGIC {
        return Err(invalid("invalid built-in SoundBank magic"));
    }
    if reader.u8()? != KXSF_VERSION {
        return Err(invalid("unsupported built-in SoundBank version"));
    }

    let info_len = reader.u32_le()? as usize;
    let info_list = reader.take(info_len)?;
    let pdta_len = reader.u32_le()? as usize;
    let pdta_list = reader.take(pdta_len)?;

    let wave_count = usize::from(reader.u16_le()?);
    let noise_samples = reader.u32_le()? as usize;
    if noise_samples > MAX_NOISE_SAMPLES {
        return Err(invalid("built-in SoundBank noise sample budget exceeded"));
    }

    // Reconstruct the SF2 `smpl` 16-bit PCM pool from lossless 8-bit delta waves.
    let mut smpl = Vec::with_capacity(512 * 1024);
    for _ in 0..wave_count {
        let wave_len = reader.u32_le()? as usize;
        let deltas = reader.take(wave_len)?;
        let mut prev: i8 = 0;
        for &delta in deltas {
            prev = prev.wrapping_add(delta as i8);
            let sample16 = i16::from(prev) << 8;
            smpl.extend_from_slice(&sample16.to_le_bytes());
        }
        smpl.resize(smpl.len() + SF2_PAD_SAMPLES * 2, 0);
    }

    // Deterministic white-noise waveform for EAS wave-generator SFX regions (Seashore/Applause/Helicopter).
    let mut state: u32 = 0x1234_5678;
    for _ in 0..noise_samples {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let centered = ((state >> 16) as i32) - 32_768;
        let sample16 = ((centered * 7) / 10) as i16;
        smpl.extend_from_slice(&sample16.to_le_bytes());
    }
    smpl.resize(smpl.len() + SF2_PAD_SAMPLES * 2, 0);

    if reader.pos != payload.len() {
        return Err(invalid("unexpected trailing bytes in built-in SoundBank"));
    }

    // Assemble standard RIFF sfbk container: RIFF('sfbk', INFO, LIST('sdta', 'smpl'), pdta)
    let smpl_len =
        u32::try_from(smpl.len()).map_err(|_| invalid("reconstructed smpl exceeds RIFF limit"))?;
    let sdta_body_len = 4u32
        .checked_add(8)
        .and_then(|v| v.checked_add(smpl_len))
        .ok_or_else(|| invalid("sdta chunk overflow"))?;
    let sdta_total_len = 8u32
        .checked_add(sdta_body_len)
        .ok_or_else(|| invalid("sdta chunk overflow"))?;
    let riff_body_len = 4u32
        .checked_add(
            u32::try_from(info_list.len()).map_err(|_| invalid("INFO exceeds RIFF limit"))?,
        )
        .and_then(|v| v.checked_add(sdta_total_len))
        .and_then(|v| {
            v.checked_add(
                u32::try_from(pdta_list.len())
                    .map_err(|_| invalid("pdta exceeds RIFF limit"))
                    .ok()?,
            )
        })
        .ok_or_else(|| invalid("RIFF container overflow"))?;

    let mut sf2 = Vec::with_capacity(8 + riff_body_len as usize);
    sf2.extend_from_slice(b"RIFF");
    sf2.extend_from_slice(&riff_body_len.to_le_bytes());
    sf2.extend_from_slice(b"sfbk");
    sf2.extend_from_slice(info_list);
    sf2.extend_from_slice(b"LIST");
    sf2.extend_from_slice(&sdta_body_len.to_le_bytes());
    sf2.extend_from_slice(b"sdta");
    sf2.extend_from_slice(b"smpl");
    sf2.extend_from_slice(&smpl_len.to_le_bytes());
    sf2.extend_from_slice(&smpl);
    sf2.extend_from_slice(pdta_list);
    Ok(sf2)
}

impl SoundBank {
    /// Loads the compact lossless built-in General MIDI SoundBank
    /// (AOSP SONiVOX EAS 22 kHz, Apache-2.0).
    pub fn builtin() -> Result<Self, AudioError> {
        let sf2 = expand_kxsf_to_sf2(BUILTIN_KXSF)?;
        Self::from_seekable_reader(&mut Cursor::new(sf2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioMixer, MidiVoiceInput};

    #[test]
    fn builtin_soundbank_loads_and_synthesizes_melody_and_drums() {
        let bank = SoundBank::builtin().expect("load built-in SoundBank");
        assert_eq!(bank.bank_name(), "AOSP SONiVOX EAS 22kHz GM");

        // Short SMF playing Acoustic Grand (ch 0, prog 0) + Acoustic Bass Drum (ch 9, note 36).
        let track = [
            0x00, 0xC0, 0x00, // Program 0 on ch 0
            0x00, 0x90, 0x3C, 0x70, // Note On C4
            0x00, 0x99, 0x24, 0x70, // Note On Bass Drum (ch 10)
            0x83, 0x60, 0x80, 0x3C, 0x00, // delta 480, Note Off C4
            0x00, 0x89, 0x24, 0x00, // Note Off Bass Drum
            0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk");
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(&track);

        let mixer = AudioMixer::new(44_100, Some(bank));
        let renderer = mixer.renderer();
        let voice = MidiVoiceInput {
            handle: 1,
            smf_bytes: &smf,
            content_hash: 1,
            position_nanos: 0,
            duration_nanos: 500_000_000,
            remaining_passes: 1,
            volume: 100,
            speed_milli: 100_000,
            pitch_milli: 0,
            live_events: &[],
        };
        mixer.sync_voices(&[], &[voice]);

        let mut pcm = vec![0.0f32; 4_410 * 2];
        renderer.render_interleaved_f32(&mut pcm, 2);
        let peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak > 0.01,
            "expected audible synthesis from built-in SoundBank, got peak {peak}"
        );
    }

    #[test]
    fn corrupt_kxsf_stream_returns_typed_error() {
        assert!(expand_kxsf_to_sf2(b"NOT_DEFLATE").is_err());
    }
}
