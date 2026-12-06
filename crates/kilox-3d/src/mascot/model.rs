// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Mascot Capsule Micro3D v3 MBAC model parser (v2–v5, textured and flat-colored,
//! multi-pattern, authored or reconstructed normals, and preserved bone hierarchy for MTRA).

use crate::math::{mat4_mul, mat4_mul_point3, vec3_normalize, vec3_sub};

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

struct PackedV5Pattern {
    flat_tris: usize,
    flat_quads: usize,
    tex_counts: Vec<(usize, usize)>,
}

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
        let num_textures = word(data, 20)?;
        let num_patterns = word(data, 22)?;
        let num_colors = word(data, 24)?;
        if vertices == 0
            || node_count == 0
            || num_patterns == 0
            || tex_tris + tex_quads + flat_tris + flat_quads == 0
            || (tex_tris + tex_quads > 0 && num_textures == 0)
            || (flat_tris + flat_quads > 0 && num_colors == 0)
        {
            return None;
        }

        // Parse per-pattern polygon count table starting at byte 26.
        let pat_entry_bytes = 4usize.checked_add(num_textures.checked_mul(4)?)?;
        let pat_table_bytes = num_patterns.checked_mul(pat_entry_bytes)?;
        let vertex_start = V5_BASE_HEADER.checked_add(pat_table_bytes)?;
        if vertex_start > data.len() {
            return None;
        }
        let mut patterns = Vec::with_capacity(num_patterns);
        let (mut sum_f3, mut sum_f4, mut sum_t3, mut sum_t4) = (0usize, 0usize, 0usize, 0usize);
        for pi in 0..num_patterns {
            let off = V5_BASE_HEADER + pi * pat_entry_bytes;
            let pf3 = word(data, off)?;
            let pf4 = word(data, off + 2)?;
            sum_f3 = sum_f3.checked_add(pf3)?;
            sum_f4 = sum_f4.checked_add(pf4)?;
            let mut tex_counts = Vec::with_capacity(num_textures);
            for ti in 0..num_textures {
                let toff = off + 4 + ti * 4;
                let pt3 = word(data, toff)?;
                let pt4 = word(data, toff + 2)?;
                sum_t3 = sum_t3.checked_add(pt3)?;
                sum_t4 = sum_t4.checked_add(pt4)?;
                tex_counts.push((pt3, pt4));
            }
            patterns.push(PackedV5Pattern {
                flat_tris: pf3,
                flat_quads: pf4,
                tex_counts,
            });
        }
        if (sum_f3, sum_f4, sum_t3, sum_t4) != (flat_tris, flat_quads, tex_tris, tex_quads) {
            return None;
        }

        let has_flat_materials = flat_tris + flat_quads > 0;
        let decoded_words = compute_decoded_words(
            vertices,
            node_count,
            tex_tris,
            tex_quads,
            flat_tris,
            flat_quads,
            has_flat_materials,
        )?;
        let index_bits = (vertices - 1).checked_ilog2().map_or(0, |b| b + 1) as usize;
        let node_bytes = node_count.checked_mul(NODE_BYTES)?;
        let nodes_start = data.len().checked_sub(TRAILER.checked_add(node_bytes)?)?;
        if nodes_start < vertex_start {
            return None;
        }

        let stream = data.get(vertex_start..nodes_start)?;
        let vertex_bytes = find_packed_v5_vertex_stream_len(stream, vertices, normals as u8)?;
        let vertex_data = stream.get(..vertex_bytes)?;
        let polygon_data = stream.get(vertex_bytes..)?;
        if !validate_packed_v5_polygon_stream(
            polygon_data,
            index_bits,
            flat_tris,
            flat_quads,
            num_colors,
            tex_tris,
            tex_quads,
        ) {
            return None;
        }

        let nodes_end = data.len() - TRAILER;
        Some(Self {
            vertices,
            tex_tris,
            tex_quads,
            flat_tris,
            flat_quads,
            num_patterns,
            num_bones: node_count,
            decoded_words,
            variant: MbacVariant::PackedV5 {
                num_colors,
                normal_encoding: normals as u8,
                patterns,
                vertex_data,
                polygon_data,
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
    fn decode_packed_v5(
        &self,
        num_colors: usize,
        normal_encoding: u8,
        patterns: &[PackedV5Pattern],
        vertex_data: &[i8],
        polygon_data: &[i8],
        nodes: &[[i8; NODE_BYTES]],
    ) -> Option<Vec<i32>> {
        let (local_vertices, authored_normals) =
            decode_packed_v5_vertices(vertex_data, self.vertices, normal_encoding)?;
        let (bones, bind_vertices, bind_transforms) =
            parse_and_validate_bones(nodes, &local_vertices)?;

        let mut reader = Bits::new(polygon_data);
        let mut flat_tris_out = Vec::with_capacity(self.flat_tris * 4);
        let mut flat_quads_out = Vec::with_capacity(self.flat_quads * 5);
        let mut flat_materials = Vec::with_capacity(self.flat_tris + self.flat_quads);
        let mut corners = Vec::with_capacity(self.tex_tris * 3 + self.tex_quads * 4);
        let mut tex_materials = Vec::with_capacity(self.tex_tris + self.tex_quads);
        let mut normals = if authored_normals.is_none() {
            vec![[0.0; 3]; self.vertices]
        } else {
            Vec::new()
        };

        if self.flat_tris + self.flat_quads > 0 {
            let mat_f_bits = reader.read(8)? as usize;
            let idx_bits = reader.read(8)? as usize;
            let _col_bits = reader.read(8)? as usize;
            let col_id_bits = reader.read(8)? as usize;
            let _extra = reader.read(8)?;

            let mut palette = Vec::with_capacity(num_colors);
            for _ in 0..num_colors {
                let r = reader.read(8)?;
                let g = reader.read(8)?;
                let b = reader.read(8)?;
                palette.push(((r << 16) | (g << 8) | b) as i32);
            }

            let mut flat_tri_pats = Vec::with_capacity(self.flat_tris);
            let mut flat_quad_pats = Vec::with_capacity(self.flat_quads);
            for (pat_idx, pat) in patterns.iter().enumerate() {
                flat_tri_pats.resize(flat_tri_pats.len() + pat.flat_tris, pat_idx as u32);
                flat_quad_pats.resize(flat_quad_pats.len() + pat.flat_quads, pat_idx as u32);
            }

            for &pat in &flat_tri_pats {
                let mat = reader.read(mat_f_bits)? & 0xffff;
                let a = reader.read(idx_bits)? as usize;
                let b = reader.read(idx_bits)? as usize;
                let c = reader.read(idx_bits)? as usize;
                if a >= self.vertices || b >= self.vertices || c >= self.vertices {
                    return None;
                }
                let col_idx = reader.read(col_id_bits)? as usize;
                let color = *palette.get(col_idx)?;
                flat_tris_out.extend([color, a as i32, b as i32, c as i32]);
                flat_materials.push((((pat & 0xff) << 24) | mat) as i32);
                if !normals.is_empty() {
                    accumulate_normal(&bind_vertices, &mut normals, [a, b, c]);
                }
            }
            for &pat in &flat_quad_pats {
                let mat = reader.read(mat_f_bits)? & 0xffff;
                let a = reader.read(idx_bits)? as usize;
                let b = reader.read(idx_bits)? as usize;
                let c = reader.read(idx_bits)? as usize;
                let d = reader.read(idx_bits)? as usize;
                if a >= self.vertices
                    || b >= self.vertices
                    || c >= self.vertices
                    || d >= self.vertices
                {
                    return None;
                }
                let col_idx = reader.read(col_id_bits)? as usize;
                let color = *palette.get(col_idx)?;
                flat_quads_out.extend([color, a as i32, b as i32, c as i32, d as i32]);
                flat_materials.push((((pat & 0xff) << 24) | mat) as i32);
                if !normals.is_empty() {
                    accumulate_normal(&bind_vertices, &mut normals, [a, b, c]);
                    accumulate_normal(&bind_vertices, &mut normals, [c, b, d]);
                }
            }
        }

        if self.tex_tris + self.tex_quads > 0 {
            let mat_t_bits = reader.read(8)? as usize;
            let idx_bits = reader.read(8)? as usize;
            let uv_bits = reader.read(8)? as usize;
            let _extra = reader.read(8)?;

            let mut tex_tri_meta = Vec::with_capacity(self.tex_tris);
            let mut tex_quad_meta = Vec::with_capacity(self.tex_quads);
            for (pat_idx, pat) in patterns.iter().enumerate() {
                for (tex_idx, &(pt3, pt4)) in pat.tex_counts.iter().enumerate() {
                    let meta = ((pat_idx as u32 & 0xff) << 24) | ((tex_idx as u32 & 0xff) << 16);
                    tex_tri_meta.resize(tex_tri_meta.len() + pt3, meta);
                    tex_quad_meta.resize(tex_quad_meta.len() + pt4, meta);
                }
            }

            for n in 0..self.tex_tris + self.tex_quads {
                let mat = reader.read(mat_t_bits)? & 0xffff;
                let meta = if n < self.tex_tris {
                    tex_tri_meta[n]
                } else {
                    tex_quad_meta[n - self.tex_tris]
                };
                tex_materials.push((meta | mat) as i32);
                let face_size = if n < self.tex_tris { 3 } else { 4 };
                let mut indices = [0usize; 4];
                for index in &mut indices[..face_size] {
                    *index = reader.read(idx_bits)? as usize;
                    if *index >= self.vertices {
                        return None;
                    }
                }
                for &index in &indices[..face_size] {
                    let u = reader.read(uv_bits)?;
                    let v = reader.read(uv_bits)?;
                    corners.push(((index as u32) << 16 | u << 8 | v) as i32);
                }
                if !normals.is_empty() {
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
            }
        }

        let packed_normals = match authored_normals {
            Some(authored) => authored,
            None => bind_normals_to_local(&bones, &bind_transforms, &normals),
        };
        let mut flags = MODEL_FLAG_POLY_MATERIALS;
        if !flat_materials.is_empty() {
            flags |= MODEL_FLAG_FLAT_MATERIALS;
        }
        self.pack_decoded(
            &local_vertices,
            &packed_normals,
            &bones,
            &corners,
            &flat_tris_out,
            &flat_quads_out,
            &tex_materials,
            &flat_materials,
            flags,
        )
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

type DecodedPackedV5Vertices = (Vec<[i32; 3]>, Option<Vec<[i32; 3]>>);

fn decode_packed_v5_vertices(
    vertex_data: &[i8],
    vertices: usize,
    normal_encoding: u8,
) -> Option<DecodedPackedV5Vertices> {
    let mut reader = Bits::new(vertex_data);
    let mut local_vertices = Vec::new();
    local_vertices.try_reserve_exact(vertices).ok()?;
    while local_vertices.len() < vertices {
        let run = reader.read(8)? as usize;
        let count = (run & 63) + 1;
        if count > vertices - local_vertices.len() {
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
    reader.at = reader.at.div_ceil(8) * 8;
    match normal_encoding {
        0 => (reader.at / 8 == vertex_data.len()).then_some((local_vertices, None)),
        2 => {
            let mut normals = Vec::new();
            normals.try_reserve_exact(vertices).ok()?;
            for _ in 0..vertices {
                let x = reader.signed(7)?;
                let normal = if x == -64 {
                    match reader.read(3)? {
                        0 => [4096, 0, 0],
                        1 => [0, 4096, 0],
                        2 => [0, 0, 4096],
                        3 => [-4096, 0, 0],
                        4 => [0, -4096, 0],
                        5 => [0, 0, -4096],
                        _ => [0, 0, 0],
                    }
                } else {
                    let y = reader.signed(7)?;
                    let z_neg = reader.read(1)?;
                    let nx = x * 64;
                    let ny = y * 64;
                    let z_sq = (4096 * 4096 - nx * nx - ny * ny).max(0);
                    let nz_mag = (z_sq as f32).sqrt().round() as i32;
                    let nz = if z_neg != 0 { -nz_mag } else { nz_mag };
                    [nx, ny, nz]
                };
                normals.push(normal);
            }
            (reader.at.div_ceil(8) == vertex_data.len()).then_some((local_vertices, Some(normals)))
        }
        _ => None,
    }
}

fn find_packed_v5_vertex_stream_len(
    stream: &[i8],
    vertices: usize,
    normal_encoding: u8,
) -> Option<usize> {
    let mut reader = Bits::new(stream);
    let mut decoded = 0usize;
    let total_bits = stream.len().checked_mul(8)?;
    while decoded < vertices {
        let run = reader.read(8)? as usize;
        let count = (run & 63) + 1;
        if count > vertices - decoded {
            return None;
        }
        let width = [8, 10, 13, 16][run >> 6];
        let skip = count.checked_mul(width * 3)?;
        let next = reader.at.checked_add(skip)?;
        if next > total_bits {
            return None;
        }
        reader.at = next;
        decoded += count;
    }
    reader.at = reader.at.div_ceil(8) * 8;
    match normal_encoding {
        0 => Some(reader.at / 8),
        2 => {
            for _ in 0..vertices {
                let x = reader.signed(7)?;
                let extra = if x == -64 { 3 } else { 8 };
                let next = reader.at.checked_add(extra)?;
                if next > total_bits {
                    return None;
                }
                reader.at = next;
            }
            Some(reader.at.div_ceil(8))
        }
        _ => None,
    }
}

fn validate_packed_v5_polygon_stream(
    polygon_data: &[i8],
    expected_index_bits: usize,
    flat_tris: usize,
    flat_quads: usize,
    num_colors: usize,
    tex_tris: usize,
    tex_quads: usize,
) -> bool {
    validate_packed_v5_polygon_stream_inner(
        polygon_data,
        expected_index_bits,
        flat_tris,
        flat_quads,
        num_colors,
        tex_tris,
        tex_quads,
    )
    .is_some()
}

fn validate_packed_v5_polygon_stream_inner(
    polygon_data: &[i8],
    expected_index_bits: usize,
    flat_tris: usize,
    flat_quads: usize,
    num_colors: usize,
    tex_tris: usize,
    tex_quads: usize,
) -> Option<()> {
    let mut reader = Bits::new(polygon_data);
    let total_bits = polygon_data.len().checked_mul(8)?;
    if flat_tris + flat_quads > 0 {
        let mat_f_bits = reader.read(8)? as usize;
        let idx_bits = reader.read(8)? as usize;
        let col_bits = reader.read(8)? as usize;
        let col_id_bits = reader.read(8)? as usize;
        let extra = reader.read(8)?;
        if !(1..=32).contains(&mat_f_bits)
            || idx_bits != expected_index_bits
            || col_bits != 8
            || !(1..=16).contains(&col_id_bits)
            || extra != 0
        {
            return None;
        }
        let pal_bits = num_colors.checked_mul(24)?;
        let tri_stride = mat_f_bits
            .checked_add(idx_bits.checked_mul(3)?)?
            .checked_add(col_id_bits)?;
        let quad_stride = mat_f_bits
            .checked_add(idx_bits.checked_mul(4)?)?
            .checked_add(col_id_bits)?;
        let skip = pal_bits
            .checked_add(flat_tris.checked_mul(tri_stride)?)?
            .checked_add(flat_quads.checked_mul(quad_stride)?)?;
        let next = reader.at.checked_add(skip)?;
        if next > total_bits {
            return None;
        }
        reader.at = next;
    }
    if tex_tris + tex_quads > 0 {
        let mat_t_bits = reader.read(8)? as usize;
        let idx_bits = reader.read(8)? as usize;
        let uv_bits = reader.read(8)? as usize;
        let extra = reader.read(8)?;
        if !(1..=32).contains(&mat_t_bits)
            || idx_bits != expected_index_bits
            || !(1..=8).contains(&uv_bits)
            || extra != 0
        {
            return None;
        }
        let corner_bits = idx_bits.checked_add(uv_bits.checked_mul(2)?)?;
        let tri_stride = mat_t_bits.checked_add(corner_bits.checked_mul(3)?)?;
        let quad_stride = mat_t_bits.checked_add(corner_bits.checked_mul(4)?)?;
        let skip = tex_tris
            .checked_mul(tri_stride)?
            .checked_add(tex_quads.checked_mul(quad_stride)?)?;
        let next = reader.at.checked_add(skip)?;
        if next > total_bits {
            return None;
        }
        reader.at = next;
    }
    (reader.at.div_ceil(8) == polygon_data.len()).then_some(())
}

fn compute_decoded_words(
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
    (first == local_vertices.len()).then_some((bones, bind_vertices, transforms))
}

/// Converts normals accumulated in bind-world geometry back into each owning bone's canonical
/// local space (`n_local ∝ L_B^T * n_bind`) so static and animated poses apply the same normal
/// transform once. Falls back to normalized bind normal if the linear 3x3 block is singular.
fn bind_normals_to_local(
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

    fn signed(&mut self, width: usize) -> Option<i32> {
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

#[cfg(test)]
mod tests {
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
        let z7 =
            -(((4096.0f32 * 4096.0 - 2048.0 * 2048.0 - 1024.0 * 1024.0).sqrt()).round() as i32);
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
}
