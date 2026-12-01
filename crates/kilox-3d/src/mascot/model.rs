// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MBAC model parser (v2–v5, textured and flat-colored,
//! multi-pattern, authored or reconstructed normals, and preserved bone hierarchy for MTRA).

use crate::math::{mat4_mul, mat4_mul_point3, vec3_normalize, vec3_sub};

const V5_HEADER: usize = 34;
const NODE_BYTES: usize = 28;
const TRAILER: usize = 20;

/// Decoded model header word count:
/// `[vertices, tex_tris, tex_quads, flat_tris, flat_quads, num_patterns, num_bones, flags]`
pub const MODEL_HEADER_WORDS: usize = 8;
/// Words stored per bone: `[vertex_count, parent_or_neg1, m00..m23]`
pub const BONE_WORDS: usize = 14;

enum MbacVariant<'a> {
    /// Standard v5 bit-packed vertex + polygon streams (`vertex_format == 2, polygon_format == 3`).
    PackedV5 {
        index_bits: usize,
        normal_encoding: u8,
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

    fn parse_packed_v5(data: &'a [i8]) -> Option<Self> {
        let [77, 66, 5, 0, 2, normals @ (0 | 2), 3, 1] = *data.first_chunk::<8>()? else {
            return None;
        };
        let vertices = word(data, 8)?;
        let tex_tris = word(data, 10)?;
        let tex_quads = word(data, 12)?;
        let node_count = word(data, 14)?;
        let flat_tris = word(data, 16)?;
        let flat_quads = word(data, 18)?;
        let num_patterns = word(data, 20)?;
        let num_textures = word(data, 22)?;
        if vertices == 0
            || node_count == 0
            || num_patterns == 0
            || flat_tris != 0
            || flat_quads != 0
            || tex_tris + tex_quads == 0
            || num_textures == 0
            || word(data, 24) != Some(0)
            || word(data, 26) != Some(0)
            || word(data, 28) != Some(0)
            || word(data, 30) != Some(tex_tris)
            || word(data, 32) != Some(tex_quads)
        {
            return None;
        }
        let index_bits = (vertices - 1).checked_ilog2().map_or(0, |b| b + 1) as usize;
        let polygon_bits =
            tex_tris * (7 + 3 * (index_bits + 16)) + tex_quads * (7 + 4 * (index_bits + 16));
        let nodes_start = data.len().checked_sub(TRAILER + node_count * NODE_BYTES)?;
        let polygons_start = nodes_start.checked_sub(polygon_bits.div_ceil(8))?;
        let vertex_end = polygons_start.checked_sub(4)?;
        if data.get(vertex_end..polygons_start)? != [7, index_bits as i8, 8, 0] {
            return None;
        }
        let nodes_end = data.len() - TRAILER;
        Some(Self {
            vertices,
            tex_tris,
            tex_quads,
            flat_tris: 0,
            flat_quads: 0,
            num_patterns,
            num_bones: node_count,
            variant: MbacVariant::PackedV5 {
                index_bits,
                normal_encoding: normals as u8,
                vertex_data: data.get(V5_HEADER..vertex_end)?,
                polygon_data: data.get(polygons_start..nodes_start)?,
                nodes: data[nodes_start..nodes_end].as_chunks::<NODE_BYTES>().0,
            },
        })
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
        MODEL_HEADER_WORDS
            + self.vertices * 6
            + self.num_bones * BONE_WORDS
            + self.tex_tris * 3
            + self.tex_quads * 4
            + self.flat_tris * 4
            + self.flat_quads * 5
    }

    pub fn decode(&self) -> Option<Vec<i32>> {
        match &self.variant {
            MbacVariant::PackedV5 {
                index_bits,
                normal_encoding,
                vertex_data,
                polygon_data,
                nodes,
            } => self.decode_packed_v5(
                *index_bits,
                *normal_encoding,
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

    fn decode_packed_v5(
        &self,
        index_bits: usize,
        normal_encoding: u8,
        vertex_data: &[i8],
        polygon_data: &[i8],
        nodes: &[[i8; NODE_BYTES]],
    ) -> Option<Vec<i32>> {
        let mut reader = Bits::new(vertex_data);
        let mut local_vertices = Vec::with_capacity(self.vertices);
        while local_vertices.len() < self.vertices {
            let run = reader.read(8)? as usize;
            let count = (run & 63) + 1;
            if count > self.vertices - local_vertices.len() {
                return None;
            }
            let width = [8, 10, 13, 16][run >> 6];
            for _ in 0..count {
                local_vertices.push([
                    reader.signed(width)?,
                    reader.signed(width)?,
                    reader.signed(width)?,
                ]);
            }
        }
        let normal_bytes = vertex_data.len() - reader.at.div_ceil(8);
        if normal_encoding == 0 && normal_bytes != 0
            || normal_encoding == 2
                && !(10 * self.vertices..=16 * self.vertices + 7).contains(&(normal_bytes * 8))
        {
            return None;
        }
        let (bones, bind_vertices) = parse_and_validate_bones(nodes, &local_vertices)?;

        let mut reader = Bits::new(polygon_data);
        let mut corners = Vec::with_capacity(self.tex_tris * 3 + self.tex_quads * 4);
        let mut normals = vec![[0.0; 3]; self.vertices];
        for n in 0..self.tex_tris + self.tex_quads {
            reader.read(7)?;
            let face_size = if n < self.tex_tris { 3 } else { 4 };
            let mut indices = [0usize; 4];
            for index in &mut indices[..face_size] {
                *index = reader.read(index_bits)? as usize;
                if *index >= self.vertices {
                    return None;
                }
            }
            for &index in &indices[..face_size] {
                let u = reader.read(8)?;
                let v = reader.read(8)?;
                corners.push(((index as u32) << 16 | u << 8 | v) as i32);
            }
            accumulate_normal(
                &bind_vertices,
                &mut normals,
                [indices[0], indices[1], indices[2]],
            );
            if face_size == 4 {
                accumulate_normal(
                    &bind_vertices,
                    &mut normals,
                    [indices[2], indices[1], indices[3]],
                );
            }
        }

        let packed_normals: Vec<[i32; 3]> = normals
            .into_iter()
            .map(|normal| vec3_normalize(normal).map(|n| (n * 4096.0).round() as i32))
            .collect();
        Some(self.pack_decoded(
            &local_vertices,
            &packed_normals,
            &bones,
            &corners,
            &[],
            &[],
            0,
        ))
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
        let (bones, bind_vertices) = parse_and_validate_bones(nodes, &local_vertices)?;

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

        let (packed_normals, flags) = if normal_encoding == 1 {
            let mut authored = Vec::with_capacity(self.vertices);
            for i in 0..self.vertices {
                let off = i * 6;
                authored.push([
                    i16_le(normal_data, off)?,
                    i16_le(normal_data, off + 2)?,
                    i16_le(normal_data, off + 4)?,
                ]);
            }
            (authored, 1i32)
        } else {
            let computed = accum_normals
                .into_iter()
                .map(|normal| vec3_normalize(normal).map(|n| (n * 4096.0).round() as i32))
                .collect();
            (computed, 0i32)
        };

        Some(self.pack_decoded(
            &local_vertices,
            &packed_normals,
            &bones,
            &tex_corners,
            &flat_tris,
            &flat_quads,
            flags,
        ))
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
        flags: i32,
    ) -> Vec<i32> {
        let mut decoded = Vec::with_capacity(self.decoded_words());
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
        decoded
    }
}

type DecodedBones = (Vec<[i32; BONE_WORDS]>, Vec<[i32; 3]>);

fn parse_and_validate_bones(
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
    (first == local_vertices.len()).then_some((bones, bind_vertices))
}

fn word(data: &[i8], offset: usize) -> Option<usize> {
    let &[lo, hi] = data.get(offset..offset + 2)?.first_chunk()?;
    Some(usize::from(u16::from_le_bytes([lo as u8, hi as u8])))
}

fn i16_le(data: &[i8], offset: usize) -> Option<i32> {
    let &[lo, hi] = data.get(offset..offset + 2)?.first_chunk()?;
    Some(i32::from(i16::from_le_bytes([lo as u8, hi as u8])))
}

fn u32_le(data: &[i8], offset: usize) -> Option<u32> {
    let &[b0, b1, b2, b3] = data.get(offset..offset + 4)?.first_chunk()?;
    Some(u32::from_le_bytes([b0 as u8, b1 as u8, b2 as u8, b3 as u8]))
}

struct Bits<'a> {
    data: &'a [i8],
    at: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [i8]) -> Self {
        Self { data, at: 0 }
    }
    fn read(&mut self, width: usize) -> Option<u32> {
        if width == 0 {
            return Some(0);
        }
        let start = self.at / 8;
        let end = self.at + width;
        let bytes = self.data.get(start..end.div_ceil(8))?;
        let mut bits = 0u32;
        for (i, &byte) in bytes.iter().enumerate() {
            bits |= u32::from(byte as u8) << (8 * i);
        }
        let value = (bits >> (self.at % 8)) & ((1 << width) - 1);
        self.at = end;
        Some(value)
    }

    fn signed(&mut self, width: usize) -> Option<i32> {
        let bits = self.read(width)?;
        let shift = 32 - width;
        Some(((bits << shift) as i32) >> shift)
    }
}

fn accumulate_normal(vertices: &[[i32; 3]], normals: &mut [[f32; 3]], indices: [usize; 3]) {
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
