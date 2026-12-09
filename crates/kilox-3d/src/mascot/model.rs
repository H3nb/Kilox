// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MBAC model parser (v2–v5, textured and flat-colored,
//! multi-pattern, authored or reconstructed normals, and preserved bone hierarchy for MTRA).

mod bits;
mod v5;

use self::bits::{
    accumulate_normal, bind_normals_to_local, compute_decoded_words, i16_le,
    parse_and_validate_bones, u32_le, word,
};
use self::v5::PackedV5Pattern;

const V5_BASE_HEADER: usize = 26;
const NODE_BYTES: usize = 28;
const TRAILER: usize = 20;

/// Decoded model header word count:
/// `[vertices, tex_tris, tex_quads, flat_tris, flat_quads, num_patterns, num_bones, flags]`
pub const MODEL_HEADER_WORDS: usize = 8;
/// Words stored per bone: `[vertex_count, parent_or_neg1, m00..m23]`
pub const BONE_WORDS: usize = 14;
/// Model header `flags` bit indicating trailing per-polygon textured material words
/// (`tex_tris + tex_quads` words: `(pattern << 24) | (tex_idx << 16) | (mat & 0xffff)`).
pub const MODEL_FLAG_POLY_MATERIALS: i32 = 1;
/// Model header `flags` bit indicating trailing per-polygon flat material words after
/// textured materials (`flat_tris + flat_quads` words: `(pattern << 24) | (mat & 0xffff)`).
pub const MODEL_FLAG_FLAT_MATERIALS: i32 = 2;

enum MbacVariant<'a> {
    /// Standard v5 bit-packed vertex + polygon streams (`vertex_format == 2, polygon_format == 3`),
    /// supporting single/multi-pattern, single/multi-texture, flat-colored, textured, and mixed models.
    PackedV5 {
        num_colors: usize,
        normal_encoding: u8,
        patterns: Vec<PackedV5Pattern>,
        vertex_data: &'a [i8],
        polygon_data: &'a [i8],
        nodes: &'a [[i8; NODE_BYTES]],
    },
    /// Uncompressed v2–v5 stream (`vertex_format == 1`, raw `i16` vertices, optional authored
    /// `i16` normals, flat-colored and/or textured triangles & quads, and bone table).
    Uncompressed {
        normal_encoding: u8,
        vertex_data: &'a [i8],
        normal_data: &'a [i8],
        poly_t3_data: &'a [i8],
        poly_t4_data: &'a [i8],
        poly_f3_data: &'a [i8],
        poly_f4_data: &'a [i8],
        nodes: &'a [[i8; NODE_BYTES]],
    },
}

pub struct Mbac<'a> {
    vertices: usize,
    tex_tris: usize,
    tex_quads: usize,
    flat_tris: usize,
    flat_quads: usize,
    num_patterns: usize,
    num_bones: usize,
    decoded_words: usize,
    variant: MbacVariant<'a>,
}

impl<'a> Mbac<'a> {
    pub fn parse(data: &'a [i8]) -> Option<Self> {
        let &[77, 66, ver_lo, ver_hi] = data.first_chunk::<4>()? else {
            return None;
        };
        let version = u16::from_le_bytes([ver_lo as u8, ver_hi as u8]);
        if !(2..=5).contains(&version) {
            return None;
        }
        if version == 5 && data.get(4..8) == Some(&[2, 0, 3, 1])
            || version == 5 && data.get(4..8) == Some(&[2, 2, 3, 1])
        {
            if let Some(parsed) = Self::parse_packed_v5(data) {
                return Some(parsed);
            }
        }
        Self::parse_uncompressed(data, version)
    }

    /// Parses uncompressed MBAC v2–v5 models (`vertex_format == 1`):
    /// - v2/v3 header (18 bytes): `MB`, `version:u16`, `vertices:u16`, `tex_tris:u16`,
    ///   `tex_quads:u16`, `num_bones:u16`, `flat_tris:u16`, `flat_quads:u16`, `num_patterns:u16`
    /// - v4/v5 header (22 bytes): `MB`, `version:u16`, `vertex_fmt:u8(1)`, `normal_fmt:u8(0|1)`,
    ///   `poly_fmt:u8(1|2|3)`, `bone_fmt:u8(1)`, `vertices:u16`, `tex_tris:u16`,
    ///   `tex_quads:u16`, `num_bones:u16`, `flat_tris:u16`, `flat_quads:u16`, `num_patterns:u16`
    ///
    /// Followed sequentially by:
    /// - vertices (`vertices * 6` bytes, `i16` LE triples)
    /// - normals (`vertices * 6` bytes if `normal_fmt == 1`)
    /// - textured triangles (`tex_tris * 12` bytes: 3 * `(u16 idx, u8 u, u8 v)`)
    /// - textured quads (`tex_quads * 16` bytes: 4 * `(u16 idx, u8 u, u8 v)`)
    /// - flat triangles (`flat_tris * 10` bytes: `u32 rgb` + 3 * `u16 idx`)
    /// - flat quads (`flat_quads * 12` bytes: `u32 rgb` + 4 * `u16 idx`)
    /// - bones (`num_bones * 28` bytes: `[count:u16, parent:u16, 12*i16]`)
    fn parse_uncompressed(data: &'a [i8], version: u16) -> Option<Self> {
        let (normal_encoding, header_off) = if version <= 3 {
            (0u8, 4usize)
        } else {
            let &[v_fmt, n_fmt, p_fmt, b_fmt] = data.get(4..8)?.first_chunk::<4>()?;
            if v_fmt != 1 || !(n_fmt == 0 || n_fmt == 1) || !(1..=3).contains(&p_fmt) || b_fmt != 1
            {
                return None;
            }
            (n_fmt as u8, 8usize)
        };
        let vertices = word(data, header_off)?;
        let tex_tris = word(data, header_off + 2)?;
        let tex_quads = word(data, header_off + 4)?;
        let num_bones = word(data, header_off + 6)?;
        let flat_tris = word(data, header_off + 8)?;
        let flat_quads = word(data, header_off + 10)?;
        let num_patterns = word(data, header_off + 12)?;
        if vertices == 0
            || num_bones == 0
            || num_patterns == 0
            || tex_tris + tex_quads + flat_tris + flat_quads == 0
        {
            return None;
        }
        let mut cursor = header_off + 14;
        let vertex_bytes = vertices.checked_mul(6)?;
        let vertex_data = data.get(cursor..cursor.checked_add(vertex_bytes)?)?;
        cursor += vertex_bytes;

        let normal_bytes = if normal_encoding == 1 {
            vertices.checked_mul(6)?
        } else {
            0
        };
        let normal_data = data.get(cursor..cursor.checked_add(normal_bytes)?)?;
        cursor += normal_bytes;

        let t3_bytes = tex_tris.checked_mul(12)?;
        let poly_t3_data = data.get(cursor..cursor.checked_add(t3_bytes)?)?;
        cursor += t3_bytes;

        let t4_bytes = tex_quads.checked_mul(16)?;
        let poly_t4_data = data.get(cursor..cursor.checked_add(t4_bytes)?)?;
        cursor += t4_bytes;

        let f3_bytes = flat_tris.checked_mul(10)?;
        let poly_f3_data = data.get(cursor..cursor.checked_add(f3_bytes)?)?;
        cursor += f3_bytes;

        let f4_bytes = flat_quads.checked_mul(12)?;
        let poly_f4_data = data.get(cursor..cursor.checked_add(f4_bytes)?)?;
        cursor += f4_bytes;

        let decoded_words = compute_decoded_words(
            vertices, num_bones, tex_tris, tex_quads, flat_tris, flat_quads, false,
        )?;
        let node_bytes = num_bones.checked_mul(NODE_BYTES)?;
        let node_slice = data.get(cursor..cursor.checked_add(node_bytes)?)?;
        let nodes = node_slice.as_chunks::<NODE_BYTES>().0;

        Some(Self {
            vertices,
            tex_tris,
            tex_quads,
            flat_tris,
            flat_quads,
            num_patterns,
            num_bones,
            decoded_words,
            variant: MbacVariant::Uncompressed {
                normal_encoding,
                vertex_data,
                normal_data,
                poly_t3_data,
                poly_t4_data,
                poly_f3_data,
                poly_f4_data,
                nodes,
            },
        })
    }

    /// Exact `int[]` length produced by [`Self::decode`], for VM heap pre-flight checks.
    pub fn decoded_words(&self) -> usize {
        self.decoded_words
    }

    pub fn decode(&self) -> Option<Vec<i32>> {
        match &self.variant {
            MbacVariant::PackedV5 {
                num_colors,
                normal_encoding,
                patterns,
                vertex_data,
                polygon_data,
                nodes,
            } => self.decode_packed_v5(
                *num_colors,
                *normal_encoding,
                patterns,
                vertex_data,
                polygon_data,
                nodes,
            ),
            MbacVariant::Uncompressed {
                normal_encoding,
                vertex_data,
                normal_data,
                poly_t3_data,
                poly_t4_data,
                poly_f3_data,
                poly_f4_data,
                nodes,
            } => self.decode_uncompressed(
                *normal_encoding,
                vertex_data,
                normal_data,
                poly_t3_data,
                poly_t4_data,
                poly_f3_data,
                poly_f4_data,
                nodes,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_uncompressed(
        &self,
        normal_encoding: u8,
        vertex_data: &[i8],
        normal_data: &[i8],
        poly_t3_data: &[i8],
        poly_t4_data: &[i8],
        poly_f3_data: &[i8],
        poly_f4_data: &[i8],
        nodes: &[[i8; NODE_BYTES]],
    ) -> Option<Vec<i32>> {
        let mut local_vertices = Vec::with_capacity(self.vertices);
        for i in 0..self.vertices {
            let off = i * 6;
            local_vertices.push([
                i16_le(vertex_data, off)?,
                i16_le(vertex_data, off + 2)?,
                i16_le(vertex_data, off + 4)?,
            ]);
        }
        let (bones, bind_vertices, bind_transforms) =
            parse_and_validate_bones(nodes, &local_vertices)?;

        let mut tex_corners = Vec::with_capacity(self.tex_tris * 3 + self.tex_quads * 4);
        let mut accum_normals = vec![[0.0; 3]; self.vertices];

        for i in 0..self.tex_tris {
            let off = i * 12;
            let mut idx = [0usize; 3];
            for c in 0..3 {
                let v = word(poly_t3_data, off + c * 4)?;
                if v >= self.vertices {
                    return None;
                }
                let u = poly_t3_data[off + c * 4 + 2] as u8 as u32;
                let tv = poly_t3_data[off + c * 4 + 3] as u8 as u32;
                idx[c] = v;
                tex_corners.push(((v as u32) << 16 | u << 8 | tv) as i32);
            }
            accumulate_normal(&bind_vertices, &mut accum_normals, idx);
        }
        for i in 0..self.tex_quads {
            let off = i * 16;
            let mut idx = [0usize; 4];
            for c in 0..4 {
                let v = word(poly_t4_data, off + c * 4)?;
                if v >= self.vertices {
                    return None;
                }
                let u = poly_t4_data[off + c * 4 + 2] as u8 as u32;
                let tv = poly_t4_data[off + c * 4 + 3] as u8 as u32;
                idx[c] = v;
                tex_corners.push(((v as u32) << 16 | u << 8 | tv) as i32);
            }
            accumulate_normal(&bind_vertices, &mut accum_normals, [idx[0], idx[1], idx[2]]);
            accumulate_normal(&bind_vertices, &mut accum_normals, [idx[2], idx[1], idx[3]]);
        }

        let mut flat_tris = Vec::with_capacity(self.flat_tris * 4);
        for i in 0..self.flat_tris {
            let off = i * 10;
            let color = u32_le(poly_f3_data, off)? as i32;
            let a = word(poly_f3_data, off + 4)?;
            let b = word(poly_f3_data, off + 6)?;
            let c = word(poly_f3_data, off + 8)?;
            if a >= self.vertices || b >= self.vertices || c >= self.vertices {
                return None;
            }
            flat_tris.extend([color, a as i32, b as i32, c as i32]);
            accumulate_normal(&bind_vertices, &mut accum_normals, [a, b, c]);
        }

        let mut flat_quads = Vec::with_capacity(self.flat_quads * 5);
        for i in 0..self.flat_quads {
            let off = i * 12;
            let color = u32_le(poly_f4_data, off)? as i32;
            let a = word(poly_f4_data, off + 4)?;
            let b = word(poly_f4_data, off + 6)?;
            let c = word(poly_f4_data, off + 8)?;
            let d = word(poly_f4_data, off + 10)?;
            if a >= self.vertices || b >= self.vertices || c >= self.vertices || d >= self.vertices
            {
                return None;
            }
            flat_quads.extend([color, a as i32, b as i32, c as i32, d as i32]);
            accumulate_normal(&bind_vertices, &mut accum_normals, [a, b, c]);
            accumulate_normal(&bind_vertices, &mut accum_normals, [c, b, d]);
        }

        let (packed_normals, mut flags) = if normal_encoding == 1 {
            let mut authored = Vec::with_capacity(self.vertices);
            for i in 0..self.vertices {
                let off = i * 6;
                authored.push([
                    i16_le(normal_data, off)?,
                    i16_le(normal_data, off + 2)?,
                    i16_le(normal_data, off + 4)?,
                ]);
            }
            (authored, 0i32)
        } else {
            let computed = bind_normals_to_local(&bones, &bind_transforms, &accum_normals);
            (computed, 0i32)
        };
        flags |= MODEL_FLAG_POLY_MATERIALS;
        // Uncompressed v2-v4 streams carry no per-polygon flags; treat them as opaque double-sided.
        let tex_materials = vec![0x21i32; self.tex_tris + self.tex_quads];

        self.pack_decoded(
            &local_vertices,
            &packed_normals,
            &bones,
            &tex_corners,
            &flat_tris,
            &flat_quads,
            &tex_materials,
            &[],
            flags,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn pack_decoded(
        &self,
        local_vertices: &[[i32; 3]],
        normals: &[[i32; 3]],
        bones: &[[i32; BONE_WORDS]],
        tex_corners: &[i32],
        flat_tris: &[i32],
        flat_quads: &[i32],
        tex_materials: &[i32],
        flat_materials: &[i32],
        flags: i32,
    ) -> Option<Vec<i32>> {
        let mut decoded = Vec::new();
        decoded.try_reserve_exact(self.decoded_words).ok()?;
        decoded.extend([
            self.vertices as i32,
            self.tex_tris as i32,
            self.tex_quads as i32,
            self.flat_tris as i32,
            self.flat_quads as i32,
            self.num_patterns as i32,
            self.num_bones as i32,
            flags,
        ]);
        decoded.extend(local_vertices.iter().copied().flatten());
        decoded.extend(normals.iter().copied().flatten());
        decoded.extend(bones.iter().copied().flatten());
        decoded.extend_from_slice(tex_corners);
        decoded.extend_from_slice(flat_tris);
        decoded.extend_from_slice(flat_quads);
        decoded.extend_from_slice(tex_materials);
        decoded.extend_from_slice(flat_materials);
        (decoded.len() == self.decoded_words).then_some(decoded)
    }
}

#[cfg(test)]
mod tests;
