// SPDX-License-Identifier: GPL-3.0-only

use crate::math::{mat4_mul, mat4_mul_point3, vec3_normalize, vec3_sub};

use super::{BONE_WORDS, MODEL_HEADER_WORDS, NODE_BYTES};

pub(super) fn compute_decoded_words(
    vertices: usize,
    num_bones: usize,
    tex_tris: usize,
    tex_quads: usize,
    flat_tris: usize,
    flat_quads: usize,
    has_flat_materials: bool,
) -> Option<usize> {
    let mut total = MODEL_HEADER_WORDS
        .checked_add(vertices.checked_mul(6)?)?
        .checked_add(num_bones.checked_mul(BONE_WORDS)?)?
        .checked_add(tex_tris.checked_mul(3)?)?
        .checked_add(tex_quads.checked_mul(4)?)?
        .checked_add(flat_tris.checked_mul(4)?)?
        .checked_add(flat_quads.checked_mul(5)?)?
        .checked_add(tex_tris.checked_add(tex_quads)?)?;
    if has_flat_materials {
        total = total.checked_add(flat_tris.checked_add(flat_quads)?)?;
    }
    i32::try_from(total).ok()?;
    total.checked_mul(std::mem::size_of::<i32>())?;
    Some(total)
}

type DecodedBones = (Vec<[i32; BONE_WORDS]>, Vec<[i32; 3]>, Vec<[f32; 16]>);

pub(super) fn parse_and_validate_bones(
    nodes: &[[i8; NODE_BYTES]],
    local_vertices: &[[i32; 3]],
) -> Option<DecodedBones> {
    let mut bones = Vec::with_capacity(nodes.len());
    let mut transforms = Vec::with_capacity(nodes.len());
    let mut bind_vertices = local_vertices.to_vec();
    let mut first = 0usize;
    for node in nodes {
        let count = word(node, 0)?;
        let parent_raw = word(node, 2)?;
        let parent = if parent_raw == usize::from(u16::MAX) {
            -1i32
        } else {
            i32::try_from(parent_raw).ok()?
        };
        let mut bone_words = [0i32; BONE_WORDS];
        bone_words[0] = count as i32;
        bone_words[1] = parent;
        let mut matrix = [0.0f32; 16];
        matrix[15] = 1.0;
        for row in 0..3 {
            for col in 0..4 {
                let raw = i16_le(node, 4 + 2 * (row * 4 + col))?;
                bone_words[2 + row * 4 + col] = raw;
                matrix[col * 4 + row] = if col == 3 {
                    raw as f32
                } else {
                    raw as f32 / 4096.0
                };
            }
        }
        if parent >= 0 {
            matrix = mat4_mul(transforms.get(parent as usize)?, &matrix);
            if !matrix.iter().all(|value| value.is_finite()) {
                return None;
            }
        }
        transforms.push(matrix);
        bones.push(bone_words);
        let end = first.checked_add(count)?;
        for p in bind_vertices.get_mut(first..end)? {
            let transformed = mat4_mul_point3(&matrix, p.map(|v| v as f32));
            for (coord, value) in p.iter_mut().zip(transformed) {
                if !value.is_finite() || (value as f64).abs() > f64::from(i32::MAX) {
                    return None;
                }
                *coord = value.round() as i32;
            }
        }
        first = end;
    }
    (first == local_vertices.len()).then_some((bones, bind_vertices, transforms))
}

/// Converts normals accumulated in bind-world geometry back into each owning bone's canonical
/// local space (`n_local ∝ L_B^T * n_bind`) so static and animated poses apply the same normal
/// transform once. Falls back to normalized bind normal if the linear 3x3 block is singular.
pub(super) fn bind_normals_to_local(
    bones: &[[i32; BONE_WORDS]],
    bind_transforms: &[[f32; 16]],
    bind_normals: &[[f32; 3]],
) -> Vec<[i32; 3]> {
    let mut out = vec![[0i32; 3]; bind_normals.len()];
    let mut first = 0usize;
    for (bone_idx, bone) in bones.iter().enumerate() {
        let count = bone[0] as usize;
        let end = first + count;
        let m = &bind_transforms[bone_idx];
        let det = m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2])
            + m[8] * (m[1] * m[6] - m[5] * m[2]);
        let nonsingular = det.is_finite() && det.abs() >= 1e-12;
        for (dst, &n) in out[first..end].iter_mut().zip(&bind_normals[first..end]) {
            let local = if nonsingular {
                [
                    m[0] * n[0] + m[1] * n[1] + m[2] * n[2],
                    m[4] * n[0] + m[5] * n[1] + m[6] * n[2],
                    m[8] * n[0] + m[9] * n[1] + m[10] * n[2],
                ]
            } else {
                n
            };
            *dst = vec3_normalize(local).map(|v| (v * 4096.0).round() as i32);
        }
        first = end;
    }
    out
}

pub(super) fn word(data: &[i8], offset: usize) -> Option<usize> {
    let &[lo, hi] = data.get(offset..offset + 2)?.first_chunk()?;
    Some(usize::from(u16::from_le_bytes([lo as u8, hi as u8])))
}

pub(super) fn i16_le(data: &[i8], offset: usize) -> Option<i32> {
    let &[lo, hi] = data.get(offset..offset + 2)?.first_chunk()?;
    Some(i32::from(i16::from_le_bytes([lo as u8, hi as u8])))
}

pub(super) fn u32_le(data: &[i8], offset: usize) -> Option<u32> {
    let &[b0, b1, b2, b3] = data.get(offset..offset + 4)?.first_chunk()?;
    Some(u32::from_le_bytes([b0 as u8, b1 as u8, b2 as u8, b3 as u8]))
}

pub(super) struct Bits<'a> {
    pub(super) data: &'a [i8],
    pub(super) at: usize,
}

impl<'a> Bits<'a> {
    pub(super) fn new(data: &'a [i8]) -> Self {
        Self { data, at: 0 }
    }
    pub(super) fn read(&mut self, width: usize) -> Option<u32> {
        if width > 32 {
            return None;
        }
        if width == 0 {
            return Some(0);
        }
        let start = self.at / 8;
        let end = self.at.checked_add(width)?;
        let bytes = self.data.get(start..end.div_ceil(8))?;
        let mut bits = 0u64;
        for (i, &byte) in bytes.iter().enumerate() {
            bits |= u64::from(byte as u8) << (8 * i);
        }
        let mask = if width == 32 {
            u64::from(u32::MAX)
        } else {
            (1u64 << width) - 1
        };
        let value = ((bits >> (self.at % 8)) & mask) as u32;
        self.at = end;
        Some(value)
    }

    pub(super) fn signed(&mut self, width: usize) -> Option<i32> {
        if width == 0 || width > 32 {
            return None;
        }
        let bits = self.read(width)?;
        if width == 32 {
            Some(bits as i32)
        } else {
            let shift = 32 - width;
            Some(((bits << shift) as i32) >> shift)
        }
    }
}

pub(super) fn accumulate_normal(
    vertices: &[[i32; 3]],
    normals: &mut [[f32; 3]],
    indices: [usize; 3],
) {
    let [a, b, c] = indices.map(|i| vertices[i].map(|coord| coord as f32));
    let [ax, ay, az] = vec3_sub(b, a);
    let [bx, by, bz] = vec3_sub(c, a);
    let normal = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
    for i in indices {
        for (dst, src) in normals[i].iter_mut().zip(normal) {
            *dst += src;
        }
    }
}
