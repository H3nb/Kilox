// SPDX-License-Identifier: GPL-3.0-only

use super::bits::{compute_decoded_words, Bits};
use super::*;

#[test]
fn bits_reader_handles_widths_offsets_and_truncation() {
    let raw = [0x9Bu8, 0xA5, 0x5A, 0xF0, 0x0F, 0x80].map(|b| b as i8);
    for offset in 0..8 {
        for width in [0usize, 1, 7, 8, 10, 13, 16, 25, 31, 32] {
            let mut reader = Bits::new(&raw);
            assert!(reader.read(offset).is_some());
            let before = reader.at;
            let got = reader.read(width);
            if offset + width <= raw.len() * 8 {
                let expected_bits = {
                    let full = u64::from_le_bytes([
                        raw[0] as u8,
                        raw[1] as u8,
                        raw[2] as u8,
                        raw[3] as u8,
                        raw[4] as u8,
                        raw[5] as u8,
                        0,
                        0,
                    ]);
                    let mask = if width == 32 {
                        u64::from(u32::MAX)
                    } else {
                        (1u64 << width) - 1
                    };
                    ((full >> offset) & mask) as u32
                };
                assert_eq!(got, Some(expected_bits), "offset={offset} width={width}");
                assert_eq!(reader.at, before + width);
            } else {
                assert!(got.is_none());
                assert_eq!(reader.at, before);
            }
        }
    }

    let mut reader = Bits::new(&raw);
    assert_eq!(reader.read(33), None);
    assert_eq!(reader.signed(0), None);
    assert_eq!(reader.signed(33), None);
    assert_eq!(reader.at, 0);

    let neg_one = [-1i8; 4];
    let mut neg_reader = Bits::new(&neg_one);
    assert_eq!(neg_reader.signed(32), Some(-1));
    assert_eq!(neg_reader.at, 32);

    let mut short = Bits::new(&[1i8]);
    assert_eq!(short.read(9), None);
    assert_eq!(short.at, 0);
}

#[test]
fn mbac_decoded_words_matches_decode_and_rejects_overflow() {
    assert!(compute_decoded_words(usize::MAX, 1, 0, 0, 0, 0, false).is_none());
    assert!(compute_decoded_words(i32::MAX as usize / 6, 1, 0, 0, 0, 0, false).is_none());

    // Minimal valid uncompressed v4 model: 3 vertices, 1 flat tri, 1 bone rotated 90 deg around Z.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&[b'M' as i8, b'B' as i8, 4, 0, 1, 0, 3, 1]);
    for w in [3u16, 0, 0, 1, 1, 0, 1] {
        for b in w.to_le_bytes() {
            bytes.push(b as i8);
        }
    }
    // 3 local vertices: (0,0,0), (0,4,0), (-4,0,0) -> after +90 deg Z rotation: (0,0,0), (-4,0,0), (0,-4,0)
    for v in [0i16, 0, 0, 0, 4, 0, -4, 0, 0] {
        for b in v.to_le_bytes() {
            bytes.push(b as i8);
        }
    }
    // 1 flat tri: color + (0, 1, 2)
    for b in 0x00ff_0000u32.to_le_bytes() {
        bytes.push(b as i8);
    }
    for idx in [0u16, 1, 2] {
        for b in idx.to_le_bytes() {
            bytes.push(b as i8);
        }
    }
    // 1 bone: count=3, parent=-1, +90 deg Z rotation matrix
    for w in [
        3i16, -1, //
        0, -4096, 0, 0, //
        4096, 0, 0, 0, //
        0, 0, 4096, 0, //
    ] {
        for b in w.to_le_bytes() {
            bytes.push(b as i8);
        }
    }

    let mbac = Mbac::parse(&bytes).expect("valid uncompressed v4");
    let decoded = mbac.decode().expect("decode succeeds");
    assert_eq!(mbac.decoded_words(), decoded.len());
}

fn write_bits(out: &mut Vec<u8>, bit_pos: &mut usize, width: usize, value: u32) {
    for i in 0..width {
        let bit = *bit_pos + i;
        if bit / 8 >= out.len() {
            out.resize(bit / 8 + 1, 0);
        }
        out[bit / 8] |= (((value >> i) & 1) as u8) << (bit & 7);
    }
    *bit_pos += width;
}

#[test]
fn packed_v5_supports_variable_material_bit_width() {
    // 4 vertices (ib=2), 1 quad, 1 bone, [material_bits=10, index_bits=2, uv_bits=8, 0]
    let mut bytes = vec![b'M', b'B', 5, 0, 2, 0, 3, 1];
    for w in [
        4u16, // vertices
        0,    // tex_tris
        1,    // tex_quads
        1,    // bones
        0, 0, // flat
        1, 1, // patterns, textures
        0, 0, 0, 0, 1, // counts
    ] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    assert_eq!(bytes.len(), V5_BASE_HEADER + 8);
    // Vertices: 1 run of 4 vertices at 8-bit width (run = 3)
    bytes.push(3);
    bytes.extend_from_slice(&[
        0, 0, 0, // v0
        4, 0, 0, // v1
        0, 4, 0, // v2
        4, 4, 0, // v3
    ]);
    // Polygon header: [material_bits=10, index_bits=2, uv_bits=8, 0]
    bytes.extend_from_slice(&[10, 2, 8, 0]);
    // 1 quad: 10 material bits + 4 * (2 index + 16 uv) = 82 bits = 11 bytes
    let mut poly = Vec::new();
    let mut pat = 0usize;
    write_bits(&mut poly, &mut pat, 10, 545);
    for vi in [0u32, 1, 2, 3] {
        write_bits(&mut poly, &mut pat, 2, vi);
    }
    for (u, v) in [(0u32, 0u32), (8, 0), (0, 8), (8, 8)] {
        write_bits(&mut poly, &mut pat, 8, u);
        write_bits(&mut poly, &mut pat, 8, v);
    }
    assert_eq!(poly.len(), 11);
    bytes.extend_from_slice(&poly);
    // 1 bone (count=4, parent=-1, identity 3x4)
    for w in [4i16, -1, 4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    // 20-byte trailer
    bytes.extend_from_slice(&[0u8; TRAILER]);

    let i8_bytes: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
    let mbac = Mbac::parse(&i8_bytes).expect("valid 10-bit material packed v5");
    let decoded = mbac.decode().expect("decode succeeds");
    assert_eq!(mbac.decoded_words(), decoded.len());
    assert_eq!(
        decoded[7] & MODEL_FLAG_POLY_MATERIALS,
        MODEL_FLAG_POLY_MATERIALS
    );
    // Preceding 4 words are the quad corners: (idx<<16) | (u<<8) | v, followed by 1 material word (545).
    let corners = &decoded[decoded.len() - 5..decoded.len() - 1];
    assert_eq!(corners[0], 0x0000_0000);
    assert_eq!(corners[1], 0x0001_0800);
    assert_eq!(corners[2], 0x0002_0008);
    assert_eq!(corners[3], 0x0003_0808);
    assert_eq!(decoded[decoded.len() - 1], 545);

    // Corrupt polygon header (index_bits mismatch -> must fail)
    let mut bad = i8_bytes;
    let hdr_at = V5_BASE_HEADER + 8 + 13;
    bad[hdr_at + 1] = 3;
    assert!(Mbac::parse(&bad).is_none());
}

#[test]
fn packed_v5_decodes_authored_compressed_normals() {
    // 8 vertices (ib=3), 1 tex_tri, 1 bone, normal_encoding=2
    let mut bytes = vec![b'M', b'B', 5, 0, 2, 2, 3, 1];
    for w in [
        8u16, // vertices
        1,    // tex_tris
        0,    // tex_quads
        1,    // bones
        0, 0, // flat
        1, 1, // patterns, textures
        0, 0, 0, 1, 0, // counts
    ] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    assert_eq!(bytes.len(), V5_BASE_HEADER + 8);

    // Vertices: 1 run of 8 vertices at 8-bit width (run = 7)
    bytes.push(7);
    for i in 0..8u8 {
        bytes.extend_from_slice(&[i, 0, 0]);
    }

    // Compressed normals bitstream (byte-aligned right after vertex stream):
    // 6 special axis normals (x == -64, 3-bit dir 0..=5) + 2 general normals
    let mut norm_bits = Vec::new();
    let mut nat = 0usize;
    for dir in 0..6u32 {
        write_bits(&mut norm_bits, &mut nat, 7, (-64i32 as u32) & 0x7f);
        write_bits(&mut norm_bits, &mut nat, 3, dir);
    }
    // Normal 6: x = 32, y = 0, z_neg = 0 -> [2048, 0, 3547]
    write_bits(&mut norm_bits, &mut nat, 7, 32);
    write_bits(&mut norm_bits, &mut nat, 7, 0);
    write_bits(&mut norm_bits, &mut nat, 1, 0);
    // Normal 7: x = -32, y = 16, z_neg = 1 -> [-2048, 1024, -3396]
    write_bits(&mut norm_bits, &mut nat, 7, (-32i32 as u32) & 0x7f);
    write_bits(&mut norm_bits, &mut nat, 7, 16);
    write_bits(&mut norm_bits, &mut nat, 1, 1);
    bytes.extend_from_slice(&norm_bits);

    // Polygon header: [material_bits=7, index_bits=3, uv_bits=8, 0]
    let poly_hdr_at = bytes.len();
    bytes.extend_from_slice(&[7, 3, 8, 0]);

    // 1 tri: 7 mat bits + 3 * (3 idx + 16 uv) = 64 bits = 8 bytes
    let mut poly = Vec::new();
    let mut pat = 0usize;
    write_bits(&mut poly, &mut pat, 7, 0x20);
    for vi in [0u32, 1, 2] {
        write_bits(&mut poly, &mut pat, 3, vi);
    }
    for _ in 0..6 {
        write_bits(&mut poly, &mut pat, 8, 0);
    }
    assert_eq!(poly.len(), 8);
    bytes.extend_from_slice(&poly);

    // 1 bone (count=8, parent=-1, rotated 90 deg around Y to prove authored normals stay local)
    for w in [8i16, -1, 0, 0, 4096, 0, 0, 4096, 0, 0, -4096, 0, 0, 0] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    bytes.extend_from_slice(&[0u8; TRAILER]);

    let i8_bytes: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
    let mbac = Mbac::parse(&i8_bytes).expect("valid packed v5 with normal_encoding=2");
    let decoded = mbac.decode().expect("decode succeeds");
    assert_eq!(mbac.decoded_words(), decoded.len());

    let normals_start = MODEL_HEADER_WORDS + 8 * 3;
    let normals = &decoded[normals_start..normals_start + 8 * 3];
    let z6 = ((4096.0f32 * 4096.0 - 2048.0 * 2048.0).sqrt()).round() as i32;
    let z7 = -(((4096.0f32 * 4096.0 - 2048.0 * 2048.0 - 1024.0 * 1024.0).sqrt()).round() as i32);
    let expected: [[i32; 3]; 8] = [
        [4096, 0, 0],
        [0, 4096, 0],
        [0, 0, 4096],
        [-4096, 0, 0],
        [0, -4096, 0],
        [0, 0, -4096],
        [2048, 0, z6],
        [-2048, 1024, z7],
    ];
    for (i, exp) in expected.iter().enumerate() {
        assert_eq!(&normals[i * 3..i * 3 + 3], exp, "vertex {i}");
    }

    // Trailing extra byte in normal stream or truncated normal stream must be rejected.
    let mut truncated = i8_bytes.clone();
    truncated.remove(poly_hdr_at - 1);
    assert!(Mbac::parse(&truncated).is_none());

    let mut padded = i8_bytes;
    padded.insert(poly_hdr_at, 0);
    assert!(Mbac::parse(&padded).is_none());
}

#[test]
fn packed_v5_decodes_mixed_flat_textured_multi_pattern_and_multi_texture() {
    // 4 vertices (ib=2), 2 tex_tris (1 per texture), 1 flat_tri, 2 patterns, 2 textures, 2 colors, 1 bone.
    // Pattern 0: flat_tris=1, flat_quads=0, tex0=(1,0), tex1=(0,0)
    // Pattern 1: flat_tris=0, flat_quads=0, tex0=(0,0), tex1=(1,0)
    let mut bytes = vec![b'M', b'B', 5, 0, 2, 0, 3, 1];
    for w in [
        4u16, // vertices
        2,    // tex_tris
        0,    // tex_quads
        1,    // bones
        1,    // flat_tris
        0,    // flat_quads
        2,    // num_textures
        2,    // num_patterns
        2,    // num_colors
        // Pattern 0: flat(1,0), tex0(1,0), tex1(0,0)
        1, 0, 1, 0, 0, 0, // Pattern 1: flat(0,0), tex0(0,0), tex1(1,0)
        0, 0, 0, 0, 1, 0,
    ] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    // Vertices: 1 run of 4 vertices at 8-bit width
    bytes.push(3);
    bytes.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 4, 0, 4, 4, 0]);

    // Continuous polygon bitstream: flat header + RGB24 palette + flat tri + tex header + 2 tex tris
    let mut poly = Vec::new();
    let mut pbit = 0usize;
    // Flat header: [mat_f_bits=6, idx_bits=2, col_bits=8, col_id_bits=8, extra=0]
    for b in [6u32, 2, 8, 8, 0] {
        write_bits(&mut poly, &mut pbit, 8, b);
    }
    // Palette: color 0 = red (0xff, 0x00, 0x00), color 1 = blue (0x00, 0x10, 0xff)
    for b in [0xffu32, 0x00, 0x00, 0x00, 0x10, 0xff] {
        write_bits(&mut poly, &mut pbit, 8, b);
    }
    // Flat tri 0 (pattern 0): mat=0x11 (lit + double-sided), verts=(0,1,2), col_idx=1 (blue)
    write_bits(&mut poly, &mut pbit, 6, 0x11);
    for vi in [0u32, 1, 2] {
        write_bits(&mut poly, &mut pbit, 2, vi);
    }
    write_bits(&mut poly, &mut pbit, 8, 1);

    // Textured header (unaligned directly after flat tri): [mat_t_bits=7, idx_bits=2, uv_bits=8, 0]
    for b in [7u32, 2, 8, 0] {
        write_bits(&mut poly, &mut pbit, 8, b);
    }
    // Tex tri 0 (pattern 0, tex 0): mat=0x21 (lit + double-sided)
    write_bits(&mut poly, &mut pbit, 7, 0x21);
    for vi in [0u32, 1, 2] {
        write_bits(&mut poly, &mut pbit, 2, vi);
    }
    for (u, v) in [(0u32, 0u32), (8, 0), (0, 8)] {
        write_bits(&mut poly, &mut pbit, 8, u);
        write_bits(&mut poly, &mut pbit, 8, v);
    }
    // Tex tri 1 (pattern 1, tex 1): mat=0x35 (lit + colorkey + add + double-sided)
    write_bits(&mut poly, &mut pbit, 7, 0x35);
    for vi in [1u32, 3, 2] {
        write_bits(&mut poly, &mut pbit, 2, vi);
    }
    for (u, v) in [(8u32, 0u32), (8, 8), (0, 8)] {
        write_bits(&mut poly, &mut pbit, 8, u);
        write_bits(&mut poly, &mut pbit, 8, v);
    }
    bytes.extend_from_slice(&poly);

    // 1 bone (count=4, parent=-1, identity)
    for w in [4i16, -1, 4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0] {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    bytes.extend_from_slice(&[0u8; TRAILER]);

    let i8_bytes: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
    let mbac = Mbac::parse(&i8_bytes).expect("valid mixed multi-pattern/texture packed v5");
    let decoded = mbac.decode().expect("decode succeeds");
    assert_eq!(mbac.decoded_words(), decoded.len());
    assert_eq!(decoded[5], 2); // num_patterns
    assert_eq!(
        decoded[7],
        MODEL_FLAG_POLY_MATERIALS | MODEL_FLAG_FLAT_MATERIALS
    );

    let n = decoded.len();
    // Trailing flat_materials (1 word): pattern 0, mat 0x11
    assert_eq!(decoded[n - 1], 0x11);
    // Preceding tex_materials (2 words):
    // tri 0 -> pattern 0, tex 0, mat 0x21
    assert_eq!(decoded[n - 3] as u32, 0x0000_0021);
    // tri 1 -> pattern 1, tex 1, mat 0x35
    assert_eq!(decoded[n - 2] as u32, 0x0101_0035);
    // Preceding flat tri (4 words): color 0x0000_10ff, verts 0, 1, 2
    assert_eq!(&decoded[n - 7..n - 3], &[0x0000_10ff, 0, 1, 2]);
}
