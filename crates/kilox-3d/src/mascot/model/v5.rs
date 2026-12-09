// SPDX-License-Identifier: GPL-3.0-only

use super::bits::{
    accumulate_normal, bind_normals_to_local, compute_decoded_words, parse_and_validate_bones,
    word, Bits,
};
use super::{
    Mbac, MbacVariant, MODEL_FLAG_FLAT_MATERIALS, MODEL_FLAG_POLY_MATERIALS, NODE_BYTES, TRAILER,
    V5_BASE_HEADER,
};

pub(super) struct PackedV5Pattern {
    flat_tris: usize,
    flat_quads: usize,
    tex_counts: Vec<(usize, usize)>,
}

impl<'a> Mbac<'a> {
    pub(super) fn parse_packed_v5(data: &'a [i8]) -> Option<Self> {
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn decode_packed_v5(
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
