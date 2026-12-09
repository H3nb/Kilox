// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn push_u16(out: &mut Vec<i8>, v: u16) {
    for b in v.to_le_bytes() {
        out.push(b as i8);
    }
}

fn push_mat(out: &mut Vec<i8>, tx: i16) {
    let mat = [4096i16, 0, 0, tx, 0, 4096, 0, 0, 0, 0, 4096, 0];
    for v in mat {
        push_u16(out, v as u16);
    }
}

#[test]
fn parse_rejects_huge_word_expansion_overflow_without_allocating() {
    // 1 action * 65535 frames * 4000 bones * 12 words = 3,145,680,000 > i32::MAX
    let mut data = Vec::new();
    data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
    push_u16(&mut data, 3);
    push_u16(&mut data, 1);
    push_u16(&mut data, 4000);
    push_u16(&mut data, 65535);
    data.resize(data.len() + 4000, 0);
    assert!(Mtra::parse(&data).is_none());
}

#[test]
fn decoded_words_matches_decode_len_across_track_types() {
    let mut data = Vec::new();
    data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
    push_u16(&mut data, 3); // version
    push_u16(&mut data, 2); // 2 actions
    push_u16(&mut data, 2); // 2 bones

    // Action 0: 2 frames, bone 0 track 0 (identity), bone 1 track 1 (constant)
    push_u16(&mut data, 2);
    data.push(0);
    data.push(1);
    push_mat(&mut data, 7);

    // Action 1: 3 frames, bone 0 track 2 (per-frame), bone 1 track 3 (keyed)
    push_u16(&mut data, 3);
    data.push(2);
    push_mat(&mut data, 1);
    push_mat(&mut data, 2);
    push_mat(&mut data, 3);
    data.push(3);
    push_u16(&mut data, 2); // 2 keys
    push_u16(&mut data, 0);
    push_mat(&mut data, 0);
    push_u16(&mut data, 2);
    push_mat(&mut data, 10);

    let parsed = Mtra::parse(&data).expect("valid MTRA");
    let decoded = parsed.decode().expect("decode succeeds");
    assert_eq!(parsed.decoded_words(), decoded.len());
    let mats = evaluate_action_bones(&decoded, 1, 1 << 16).expect("eval frame 1");
    assert_eq!(mats[0][12], 2.0);
    assert_eq!(mats[1][12], 5.0);
}

#[test]
fn parse_rejects_malformed_headers_and_tracks() {
    // Zero actions
    assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 0, 0, 1, 0]).is_none());
    // Zero bones
    assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 0, 0]).is_none());
    // Zero frames
    assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 0, 0, 0]).is_none());
    // Zero key count in track 3
    assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 2, 0, 3, 0, 0]).is_none());
    // Unknown track type 4
    assert!(Mtra::parse(&[b'M' as i8, b'T' as i8, 3, 0, 1, 0, 1, 0, 2, 0, 4]).is_none());
}

fn push_u32(out: &mut Vec<i8>, v: u32) {
    for b in v.to_le_bytes() {
        out.push(b as i8);
    }
}

fn push_i16(out: &mut Vec<i8>, v: i16) {
    push_u16(out, v as u16);
}

#[test]
fn mtra_v5_decodes_all_seven_track_types_and_dynamic_polygons() {
    // 1 action, 7 bones (one of each track type 0..=6), 3 frames
    let mut data = Vec::new();
    data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
    push_u16(&mut data, 5); // version 5
    push_u16(&mut data, 1); // num_actions
    push_u16(&mut data, 7); // num_bones
    for count in [1u16, 1, 1, 1, 1, 1, 1, 0] {
        push_u16(&mut data, count);
    }
    push_u32(&mut data, 0); // keyframe hint

    // Action 0: 3 frames
    push_u16(&mut data, 3);
    // Bone 0: type 0 (static 3x4 matrix with tx=5)
    data.push(0);
    push_mat(&mut data, 5);
    // Bone 1: type 1 (identity)
    data.push(1);
    // Bone 2: type 2 (T, S, R, Roll) -> translate (0->20), scale 2.0, aim +Z, roll 0
    data.push(2);
    push_u16(&mut data, 2);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 0] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 2);
    for v in [20i16, 0, 0] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [8192i16, 4096, 4096] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 4096] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    push_i16(&mut data, 0);
    // Bone 3: type 3 (static T=(3,4,5), keyed R=(0,0,4096), static roll=1024 (+90 deg Z))
    data.push(3);
    for v in [3i16, 4, 5] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 4096] {
        push_i16(&mut data, v);
    }
    push_i16(&mut data, 1024);
    // Bone 4: type 4 (keyed R + keyed Roll 0 -> 2048 (+180 deg Z))
    data.push(4);
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 4096] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 2);
    push_u16(&mut data, 0);
    push_i16(&mut data, 0);
    push_u16(&mut data, 2);
    push_i16(&mut data, 2048);
    // Bone 5: type 5 (keyed R: aim +X = (4096, 0, 0))
    data.push(5);
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [4096i16, 0, 0] {
        push_i16(&mut data, v);
    }
    // Bone 6: type 6 (keyed T=(0,9,0), keyed R=(0,0,4096), keyed Roll=0)
    data.push(6);
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 9, 0] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 4096] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    push_i16(&mut data, 0);

    // Dynamic polygon keyframes: frame 0 -> 0x2, frame 2 -> 0x4
    push_u16(&mut data, 2);
    push_u16(&mut data, 0);
    push_u32(&mut data, 0x2);
    push_u16(&mut data, 2);
    push_u32(&mut data, 0x4);
    // 20-byte trailer
    data.resize(data.len() + MTRA_V45_TRAILER, 0);

    let parsed = Mtra::parse(&data).expect("valid MTRA v5");
    let decoded = parsed.decode().expect("decode succeeds");
    assert_eq!(parsed.decoded_words(), decoded.len());

    let (mats0, dyn0) = evaluate_action_posture(&decoded, 0, 0).expect("frame 0");
    assert_eq!(dyn0, Some(0x2));
    assert_eq!(mats0[0][12], 5.0);
    assert_eq!(mats0[1][0], 1.0);
    assert_eq!(mats0[2][0], 2.0); // scale X = 2.0
    assert_eq!(mats0[2][12], 0.0); // translate X = 0 at frame 0
    assert_eq!(mats0[3][12], 3.0);
    assert_eq!(mats0[3][13], 4.0);
    assert_eq!(mats0[3][14], 5.0);
    assert!((mats0[3][1] - 1.0).abs() < 1e-3); // +90 deg Z roll: col0 = (0, 1, 0)
    assert!((mats0[5][8] - 1.0).abs() < 1e-3); // aim +X: col2 = (1, 0, 0)
    assert_eq!(mats0[6][13], 9.0);

    let (mats1, dyn1) = evaluate_action_posture(&decoded, 0, 1 << 16).expect("frame 1");
    assert_eq!(dyn1, Some(0x2));
    assert_eq!(mats1[2][12], 10.0); // midpoint of 0..20
    assert!((mats1[4][1] - 1.0).abs() < 1e-3); // midpoint of 0..180 = +90 deg Z

    let (mats2, dyn2) = evaluate_action_posture(&decoded, 0, 2 << 16).expect("frame 2");
    assert_eq!(dyn2, Some(0x4));
    assert_eq!(mats2[2][12], 20.0);
    assert!((mats2[4][0] + 1.0).abs() < 1e-3); // +180 deg Z: col0 = (-1, 0, 0)
}

#[test]
fn mtra_v4_decodes_without_dynamic_polygon_section() {
    let mut data = Vec::new();
    data.extend_from_slice(&[b'M' as i8, b'T' as i8]);
    push_u16(&mut data, 4); // version 4
    push_u16(&mut data, 1); // num_actions
    push_u16(&mut data, 1); // num_bones
    for count in [0u16, 0, 0, 0, 0, 0, 1, 0] {
        push_u16(&mut data, count);
    }
    push_u32(&mut data, 0);
    push_u16(&mut data, 2); // 2 frames
    data.push(6); // type 6: T + R + Roll
    push_u16(&mut data, 2);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 0] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    for v in [6i16, 0, 0] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    for v in [0i16, 0, 4096] {
        push_i16(&mut data, v);
    }
    push_u16(&mut data, 1);
    push_u16(&mut data, 0);
    push_i16(&mut data, 0);
    data.resize(data.len() + MTRA_V45_TRAILER, 0);

    let parsed = Mtra::parse(&data).expect("valid MTRA v4");
    let decoded = parsed.decode().expect("decode succeeds");
    assert_eq!(parsed.decoded_words(), decoded.len());
    let (mats, dyn_mask) = evaluate_action_posture(&decoded, 0, 1 << 16).expect("frame 1");
    assert_eq!(dyn_mask, None);
    assert_eq!(mats[0][12], 6.0);
}
