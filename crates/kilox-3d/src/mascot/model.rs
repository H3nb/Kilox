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
/// Model header `flags` bit indicating trailing per-polygon textured material flags (`tex_tris + tex_quads` words).
pub const MODEL_FLAG_POLY_MATERIALS: i32 = 1;

enum MbacVariant<'a> {
    /// Standard v5 bit-packed vertex + polygon streams (`vertex_format == 2, polygon_format == 3`).
    PackedV5 {
        material_bits: usize,
        index_bits: usize,
        uv_bits: usize,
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
        let decoded_words = compute_decoded_words(vertices, node_count, tex_tris, tex_quads, 0, 0)?;
        let index_bits = (vertices - 1).checked_ilog2().map_or(0, |b| b + 1) as usize;
        let node_bytes = node_count.checked_mul(NODE_BYTES)?;
        let nodes_start = data.len().checked_sub(TRAILER.checked_add(node_bytes)?)?;
        let mut layout = None;
        'search: for uv_bits in (1..=8usize).rev() {
            for material_bits in 1..=32usize {
                let Some(tri_stride) = material_bits
                    .checked_add(3usize.checked_mul(index_bits.checked_add(uv_bits * 2)?)?)
                else {
                    continue;
                };
                let Some(quad_stride) = material_bits
                    .checked_add(4usize.checked_mul(index_bits.checked_add(uv_bits * 2)?)?)
                else {
                    continue;
                };
                let Some(tri_bits) = tex_tris.checked_mul(tri_stride) else {
                    continue;
                };
                let Some(quad_bits) = tex_quads.checked_mul(quad_stride) else {
                    continue;
                };
                let Some(polygon_bits) = tri_bits.checked_add(quad_bits) else {
                    continue;
                };
                let Some(polygons_start) = nodes_start.checked_sub(polygon_bits.div_ceil(8)) else {
                    continue;
                };
                let Some(vertex_end) = polygons_start.checked_sub(4) else {
                    continue;
                };
                if vertex_end < V5_HEADER {
                    continue;
                }
                if data.get(vertex_end..polygons_start)
                    != Some(&[material_bits as i8, index_bits as i8, uv_bits as i8, 0])
                {
                    continue;
                }
                let Some(vertex_data) = data.get(V5_HEADER..vertex_end) else {
                    continue;
                };
                if validate_packed_v5_vertex_stream(vertex_data, vertices, normals as u8) {
                    layout = Some((material_bits, uv_bits, vertex_data, polygons_start));
                    break 'search;
                }
            }
        }
        let (material_bits, uv_bits, vertex_data, polygons_start) = layout?;
        let nodes_end = data.len() - TRAILER;
        Some(Self {
            vertices,
            tex_tris,
            tex_quads,
            flat_tris: 0,
            flat_quads: 0,
            num_patterns,
            num_bones: node_count,
            decoded_words,
            variant: MbacVariant::PackedV5 {
                material_bits,
                index_bits,
                uv_bits,
                normal_encoding: normals as u8,
                vertex_data,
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

        let decoded_words = compute_decoded_words(
            vertices, num_bones, tex_tris, tex_quads, flat_tris, flat_quads,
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
                material_bits,
                index_bits,
                uv_bits,
                normal_encoding,
                vertex_data,
                polygon_data,
                nodes,
            } => self.decode_packed_v5(
                *material_bits,
                *index_bits,
                *uv_bits,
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

    #[allow(clippy::too_many_arguments)]
    fn decode_packed_v5(
        &self,
        material_bits: usize,
        index_bits: usize,
        uv_bits: usize,
        normal_encoding: u8,
        vertex_data: &[i8],
        polygon_data: &[i8],
        nodes: &[[i8; NODE_BYTES]],
    ) -> Option<Vec<i32>> {
        let (local_vertices, authored_normals) =
            decode_packed_v5_vertices(vertex_data, self.vertices, normal_encoding)?;
        let (bones, bind_vertices, bind_transforms) =
            parse_and_validate_bones(nodes, &local_vertices)?;

        let mut reader = Bits::new(polygon_data);
        let mut corners = Vec::with_capacity(self.tex_tris * 3 + self.tex_quads * 4);
        let mut tex_materials = Vec::with_capacity(self.tex_tris + self.tex_quads);
        let mut normals = if authored_normals.is_none() {
            vec![[0.0; 3]; self.vertices]
        } else {
            Vec::new()
        };
        for n in 0..self.tex_tris + self.tex_quads {
            tex_materials.push(reader.read(material_bits)? as i32);
            let face_size = if n < self.tex_tris { 3 } else { 4 };
            let mut indices = [0usize; 4];
            for index in &mut indices[..face_size] {
                *index = reader.read(index_bits)? as usize;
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

        let packed_normals = match authored_normals {
            Some(authored) => authored,
            None => bind_normals_to_local(&bones, &bind_transforms, &normals),
        };
        self.pack_decoded(
            &local_vertices,
            &packed_normals,
            &bones,
            &corners,
            &[],
            &[],
            &tex_materials,
            MODEL_FLAG_POLY_MATERIALS,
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

fn validate_packed_v5_vertex_stream(
    vertex_data: &[i8],
    vertices: usize,
    normal_encoding: u8,
) -> bool {
    let mut reader = Bits::new(vertex_data);
    let mut decoded = 0usize;
    let total_bits = vertex_data.len() * 8;
    while decoded < vertices {
        let Some(run) = reader.read(8) else {
            return false;
        };
        let run = run as usize;
        let count = (run & 63) + 1;
        if count > vertices - decoded {
            return false;
        }
        let width = [8, 10, 13, 16][run >> 6];
        let Some(skip) = count.checked_mul(width * 3) else {
            return false;
        };
        if reader
            .at
            .checked_add(skip)
            .is_none_or(|end| end > total_bits)
        {
            return false;
        }
        reader.at += skip;
        decoded += count;
    }
    reader.at = reader.at.div_ceil(8) * 8;
    match normal_encoding {
        0 => reader.at / 8 == vertex_data.len(),
        2 => {
            for _ in 0..vertices {
                let Some(x) = reader.signed(7) else {
                    return false;
                };
                let extra = if x == -64 { 3 } else { 8 };
                let Some(next) = reader.at.checked_add(extra) else {
                    return false;
                };
                if next > total_bits {
                    return false;
                }
                reader.at = next;
            }
            reader.at.div_ceil(8) == vertex_data.len()
        }
        _ => false,
    }
}

fn compute_decoded_words(
    vertices: usize,
    num_bones: usize,
    tex_tris: usize,
    tex_quads: usize,
    flat_tris: usize,
    flat_quads: usize,
) -> Option<usize> {
    let total = MODEL_HEADER_WORDS
        .checked_add(vertices.checked_mul(6)?)?
        .checked_add(num_bones.checked_mul(BONE_WORDS)?)?
        .checked_add(tex_tris.checked_mul(3)?)?
        .checked_add(tex_quads.checked_mul(4)?)?
        .checked_add(flat_tris.checked_mul(4)?)?
        .checked_add(flat_quads.checked_mul(5)?)?
        .checked_add(tex_tris.checked_add(tex_quads)?)?;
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
        assert!(compute_decoded_words(usize::MAX, 1, 0, 0, 0, 0).is_none());
        assert!(compute_decoded_words(i32::MAX as usize / 6, 1, 0, 0, 0, 0).is_none());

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
        assert_eq!(bytes.len(), V5_HEADER);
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
        let hdr_at = V5_HEADER + 13;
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
        assert_eq!(bytes.len(), V5_HEADER);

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
}
