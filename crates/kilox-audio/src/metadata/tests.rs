// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn extracts_wav_riff_info_metadata() {
    let mut wav = Vec::new();
    let mut info = Vec::new();
    info.extend_from_slice(b"INFO");
    for (tag, val) in [
        (b"INAM", b"Boss Theme\0".as_slice()),
        (b"IART", b"Kilox Composer\0".as_slice()),
        (b"ICOP", b"2026 Kilox\0".as_slice()),
        (b"ICRD", b"2026\0".as_slice()),
    ] {
        info.extend_from_slice(tag);
        info.extend_from_slice(&(val.len() as u32).to_le_bytes());
        info.extend_from_slice(val);
        if val.len() & 1 != 0 {
            info.push(0);
        }
    }
    let riff_size = 4 + 8 + info.len();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(riff_size as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"LIST");
    wav.extend_from_slice(&(info.len() as u32).to_le_bytes());
    wav.extend_from_slice(&info);

    let tags = extract(&wav, AudioFormat::Wave);
    assert_eq!(
        tags,
        vec![
            ("author".to_owned(), "Kilox Composer".to_owned()),
            ("copyright".to_owned(), "2026 Kilox".to_owned()),
            ("date".to_owned(), "2026".to_owned()),
            ("title".to_owned(), "Boss Theme".to_owned()),
        ]
    );
}

#[test]
fn extracts_mp3_id3v2_and_falls_back_to_id3v1() {
    let mut mp3 = Vec::new();
    // ID3v2.3 header with TIT2 (UTF-8) and TCOP (Latin-1).
    let mut frames = Vec::new();
    for (id, enc, text) in [
        (b"TIT2", 3u8, b"Title V2".as_slice()),
        (b"TCOP", 0u8, b"(c) 2026".as_slice()),
    ] {
        frames.extend_from_slice(id);
        frames.extend_from_slice(&((text.len() + 1) as u32).to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.push(enc);
        frames.extend_from_slice(text);
    }
    let sz = frames.len() as u32;
    mp3.extend_from_slice(b"ID3");
    mp3.extend_from_slice(&[3, 0, 0]);
    mp3.extend_from_slice(&[
        ((sz >> 21) & 0x7F) as u8,
        ((sz >> 14) & 0x7F) as u8,
        ((sz >> 7) & 0x7F) as u8,
        (sz & 0x7F) as u8,
    ]);
    mp3.extend_from_slice(&frames);
    // Append ID3v1 block supplying author and date (title V2 must take precedence).
    let mut v1 = [0u8; 128];
    v1[0..3].copy_from_slice(b"TAG");
    v1[3..11].copy_from_slice(b"Title V1");
    v1[33..42].copy_from_slice(b"Artist V1");
    v1[93..97].copy_from_slice(b"2004");
    mp3.extend_from_slice(&v1);

    let tags = extract(&mp3, AudioFormat::Mp3);
    assert_eq!(
        tags,
        vec![
            ("author".to_owned(), "Artist V1".to_owned()),
            ("copyright".to_owned(), "(c) 2026".to_owned()),
            ("date".to_owned(), "2004".to_owned()),
            ("title".to_owned(), "Title V2".to_owned()),
        ]
    );
}

#[test]
fn extracts_smf_midi_title_and_copyright_meta_events() {
    let mut track = Vec::new();
    // Delta 0, Copyright meta 0xFF 0x02
    track.extend_from_slice(&[0x00, 0xFF, 0x02, 0x06]);
    track.extend_from_slice(b"AcmeCo");
    // Delta 0, Track Name meta 0xFF 0x03
    track.extend_from_slice(&[0x00, 0xFF, 0x03, 0x07]);
    track.extend_from_slice(b"Stage 1");
    // End of track
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

    let mut midi = Vec::new();
    midi.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60");
    midi.extend_from_slice(b"MTrk");
    midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
    midi.extend_from_slice(&track);

    let tags = extract(&midi, AudioFormat::Midi);
    assert_eq!(
        tags,
        vec![
            ("copyright".to_owned(), "AcmeCo".to_owned()),
            ("title".to_owned(), "Stage 1".to_owned()),
        ]
    );
}

#[test]
fn extracts_imelody_and_isobmff_and_tolerates_corrupt_inputs() {
    let imy = b"BEGIN:IMELODY\r\nVERSION:1.2\r\nNAME:Ring1\r\nCOMPOSER:Dev\r\nMELODY:c1\r\nEND:IMELODY\r\n";
    assert_eq!(
        extract(imy, AudioFormat::Imelody),
        vec![
            ("author".to_owned(), "Dev".to_owned()),
            ("title".to_owned(), "Ring1".to_owned()),
        ]
    );

    // Minimal ISO-BMFF moov -> udta -> meta -> ilst -> ©nam -> data
    fn box_bytes(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
        b.extend_from_slice(fourcc);
        b.extend_from_slice(payload);
        b
    }
    let mut data_payload = vec![0, 0, 0, 1, 0, 0, 0, 0];
    data_payload.extend_from_slice(b"M4A Song");
    let nam = box_bytes(b"\xA9nam", &box_bytes(b"data", &data_payload));
    let ilst = box_bytes(b"ilst", &nam);
    let mut meta_payload = vec![0, 0, 0, 0];
    meta_payload.extend_from_slice(&ilst);
    let moov = box_bytes(
        b"moov",
        &box_bytes(b"udta", &box_bytes(b"meta", &meta_payload)),
    );
    assert_eq!(
        extract(&moov, AudioFormat::AacOrContainer),
        vec![("title".to_owned(), "M4A Song".to_owned())]
    );

    // Truncated/garbage inputs must never panic.
    for fmt in [
        AudioFormat::Wave,
        AudioFormat::Mp3,
        AudioFormat::Midi,
        AudioFormat::Imelody,
        AudioFormat::NokiaOta,
        AudioFormat::AacOrContainer,
    ] {
        assert!(extract(b"RIFF\xff\xff\xff\xff", fmt).is_empty());
        assert!(extract(b"ID3\x03\x00\x00\x00\x00\x00\x7f", fmt).is_empty());
    }
}
