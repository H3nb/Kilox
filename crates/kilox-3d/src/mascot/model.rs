// SPDX-License-Identifier: GPL-3.0-only
//! Textured, single-pattern MBAC v5 models.

use crate::math::{mat4_mul, mat4_mul_point3, vec3_normalize, vec3_sub};

const HEADER: usize = 34;
const NODE_BYTES: usize = 28;
const TRAILER: usize = 20;

pub struct Mbac<'a> {
    vertices: usize,
    triangles: usize,
    quads: usize,
    index_bits: usize,
    normal_encoding: u8,
    vertex_data: &'a [i8],
    polygon_data: &'a [i8],
    nodes: &'a [[i8; NODE_BYTES]],
}

impl<'a> Mbac<'a> {
    pub fn parse(data: &'a [i8]) -> Option<Self> {
        // The v5 layout used here packs positions and textured corners in two streams.
        let [77, 66, 5, 0, 2, normals @ (0 | 2), 3, 1] = *data.first_chunk::<8>()? else {
            return None;
        };
        let vertices = word(data, 8)?;
        let triangles = word(data, 10)?;
        let quads = word(data, 12)?;
        let node_count = word(data, 14)?;
        if ![0, 0, 1, 1, 0, 0, 0, triangles, quads]
            .into_iter()
            .enumerate()
            .all(|(i, count)| word(data, 16 + 2 * i) == Some(count))
            || vertices == 0
            || triangles + quads == 0
            || node_count == 0
        {
            return None;
        }
        let index_bits = (vertices - 1).checked_ilog2().map_or(0, |b| b + 1) as usize;
        let polygon_bits =
            triangles * (7 + 3 * (index_bits + 16)) + quads * (7 + 4 * (index_bits + 16));
        let nodes_start = data.len().checked_sub(TRAILER + node_count * NODE_BYTES)?;
        let polygons_start = nodes_start.checked_sub(polygon_bits.div_ceil(8))?;
        let vertex_end = polygons_start.checked_sub(4)?;
        if data.get(vertex_end..polygons_start)? != [7, index_bits as i8, 8, 0] {
            return None;
        }
        let nodes_end = data.len() - TRAILER;
        Some(Self {
            vertices,
            triangles,
            quads,
            index_bits,
            normal_encoding: normals as u8,
            vertex_data: data.get(HEADER..vertex_end)?,
            polygon_data: data.get(polygons_start..nodes_start)?,
            nodes: data[nodes_start..nodes_end].as_chunks::<NODE_BYTES>().0,
        })
    }

    /// Each corner packs its vertex index and two original 8-bit texture coordinates.
    pub fn decoded_words(&self) -> usize {
        3 + self.vertices * 6 + self.triangles * 3 + self.quads * 4
    }

    pub fn decode(&self) -> Option<Vec<i32>> {
        let mut reader = Bits::new(self.vertex_data);
        let mut vertices = Vec::with_capacity(self.vertices);
        while vertices.len() < self.vertices {
            let run = reader.read(8)? as usize;
            let count = (run & 63) + 1;
            if count > self.vertices - vertices.len() {
                return None;
            }
            let width = [8, 10, 13, 16][run >> 6];
            for _ in 0..count {
                vertices.push([
                    reader.signed(width)?,
                    reader.signed(width)?,
                    reader.signed(width)?,
                ]);
            }
        }
        let normal_bytes = self.vertex_data.len() - reader.at.div_ceil(8);
        if self.normal_encoding == 0 && normal_bytes != 0
            || self.normal_encoding == 2
                && !(10 * self.vertices..=16 * self.vertices + 7).contains(&(normal_bytes * 8))
        {
            return None;
        }
        self.apply_bind_transforms(&mut vertices)?;

        let mut reader = Bits::new(self.polygon_data);
        let mut corners = Vec::with_capacity(self.triangles * 3 + self.quads * 4);
        let mut normals = vec![[0.0; 3]; self.vertices];
        for n in 0..self.triangles + self.quads {
            reader.read(7)?; // Per-face attributes.
            let face_size = if n < self.triangles { 3 } else { 4 };
            let mut indices = [0usize; 4];
            for index in &mut indices[..face_size] {
                *index = reader.read(self.index_bits)? as usize;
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
                &vertices,
                &mut normals,
                [indices[0], indices[1], indices[2]],
            );
            if face_size == 4 {
                accumulate_normal(
                    &vertices,
                    &mut normals,
                    [indices[2], indices[1], indices[3]],
                );
            }
        }
        let mut decoded = Vec::with_capacity(self.decoded_words());
        decoded.extend([
            self.vertices as i32,
            self.triangles as i32,
            self.quads as i32,
        ]);
        decoded.extend(vertices.into_iter().flatten());
        // Reconstruct shading normals until the authored packed normal encoding is understood.
        decoded.extend(
            normals
                .into_iter()
                .flat_map(|normal| vec3_normalize(normal).map(|n| (n * 4096.0).round() as i32)),
        );
        decoded.extend(corners);
        Some(decoded)
    }

    fn apply_bind_transforms(&self, vertices: &mut [[i32; 3]]) -> Option<()> {
        let mut transforms = Vec::with_capacity(self.nodes.len());
        let mut first = 0;
        for node in self.nodes {
            let count = word(node, 0)?;
            let parent = word(node, 2)?;
            let mut matrix = [0.0; 16];
            matrix[15] = 1.0;
            for row in 0..3 {
                for col in 0..4 {
                    let raw = word(node, 4 + 2 * (row * 4 + col))? as i16 as f32;
                    matrix[col * 4 + row] = if col == 3 { raw } else { raw / 4096.0 };
                }
            }
            if parent != usize::from(u16::MAX) {
                matrix = mat4_mul(transforms.get(parent)?, &matrix);
                if !matrix.iter().all(|value| value.is_finite()) {
                    return None;
                }
            }
            transforms.push(matrix);
            let end = first + count;
            for p in vertices.get_mut(first..end)? {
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
        (first == vertices.len()).then_some(())
    }
}

fn word(data: &[i8], offset: usize) -> Option<usize> {
    let &[lo, hi] = data.get(offset..offset + 2)?.first_chunk()?;
    Some(usize::from(u16::from_le_bytes([lo as u8, hi as u8])))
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
