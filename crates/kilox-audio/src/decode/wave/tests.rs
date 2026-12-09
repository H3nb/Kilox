// SPDX-License-Identifier: GPL-3.0-only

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
    assert_eq!(
        decode(&bytes[..bytes.len() - 1]),
        Err(AudioDecodeError::Invalid)
    );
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
