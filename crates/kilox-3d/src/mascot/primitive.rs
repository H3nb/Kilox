// SPDX-License-Identifier: GPL-3.0-only
use crate::math::mat4_mul_point3;
use kilox_host::{
    DrawBatch3d, PipelineState3d, Point, PrimitiveKind, TextureCoords3d, TextureUnitState,
    IDENTITY_MATRIX,
};

mod model;
mod pipeline;

#[cfg(test)]
use crate::mascot::{MODEL_FLAG_POLY_MATERIALS, MODEL_HEADER_WORDS};
#[cfg(test)]
use kilox_host::{CullMode, Winding};
pub use model::prepare_model;
use pipeline::{pipeline, quad_indices, sprite};

/// Optional MTRA animation posture evaluated during [`prepare_model`].
#[derive(Clone, Copy)]
pub struct ModelPosture<'a> {
    pub action_table: &'a [i32],
    pub action: usize,
    pub frame_fixed: i32,
}

pub struct PrimitiveArrays<'a> {
    pub vertices: &'a [i32],
    pub normals: &'a [i32],
    pub coordinates: &'a [i32],
    pub colors: &'a [i32],
}

#[derive(Clone, Copy)]
pub struct PrimitiveTexture {
    pub unit: TextureUnitState,
    pub dimensions: (u32, u32),
}

pub struct PreparedPrimitives {
    pub pipeline: PipelineState3d,
    texture_slot: Option<usize>,
    kind: PrimitiveKind,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    colors: Vec<[u8; 4]>,
    indices: Vec<u16>,
}

impl PreparedPrimitives {
    pub fn uses_color_key(&self) -> bool {
        self.pipeline.alpha_test.is_some()
    }

    pub fn texture_slot(&self) -> Option<usize> {
        self.texture_slot
    }

    pub fn batch(&self) -> DrawBatch3d<'_> {
        DrawBatch3d {
            primitive: self.kind,
            positions: &self.positions,
            position_w: None,
            normals: (!self.normals.is_empty()).then_some(&self.normals),
            colors: (!self.colors.is_empty()).then_some(&self.colors),
            default_color: [255; 4],
            tex_coords: [
                (!self.uv.is_empty()).then_some(TextureCoords3d::Uv(&self.uv)),
                None,
            ],
            indices: (!self.indices.is_empty()).then_some(&self.indices),
        }
    }
}

/// Translate one queued Micro3D primitive submission into the shared 3D pipeline.
pub fn prepare(
    state: &[i32; 34],
    arrays: PrimitiveArrays<'_>,
    size: (u32, u32),
    translation: Point,
    texture: Option<PrimitiveTexture>,
    sphere: Option<TextureUnitState>,
) -> Option<PreparedPrimitives> {
    let command = state[32];
    let count = usize::try_from(state[33]).ok()?;
    if !(1..=255).contains(&count) {
        return None;
    }
    let (kind, per_primitive) = match command >> 24 {
        1 => (PrimitiveKind::Points, 1),
        2 => (PrimitiveKind::Lines, 2),
        3 => (PrimitiveKind::Triangles, 3),
        4 => (PrimitiveKind::Triangles, 4),
        5 => (PrimitiveKind::Triangles, 1),
        _ => return None,
    };
    let sprites = command >> 24 == 5;
    let vertex_count = count * per_primitive;
    let raw_vertices = arrays.vertices.get(..vertex_count * 3)?.as_chunks::<3>().0;
    let mut positions = Vec::with_capacity(if sprites { count * 4 } else { vertex_count });
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut pipeline = pipeline(state, size, translation)?;
    let texture_size = texture.map(|texture| texture.dimensions);
    pipeline.textures[0] = texture.map(|texture| texture.unit);
    pipeline.textures[1] = sphere;
    let alpha = if state[21] != 0 && command & 0x60 == 0x20 {
        128
    } else {
        255
    };

    if sprites {
        let mv = &pipeline.model_view;
        let local_scale = (
            (mv[0] * mv[0] + mv[1] * mv[1] + mv[2] * mv[2]).sqrt(),
            (mv[4] * mv[4] + mv[5] * mv[5] + mv[6] * mv[6]).sqrt(),
        );
        let near = (state[15] as f32).max(1.0);
        let mut pushed_sprites = 0usize;
        for (i, point) in raw_vertices.iter().enumerate() {
            let at = if command & 0x3000 == 0x1000 { 0 } else { i * 8 };
            let info = arrays.coordinates.get(at..at + 8)?.try_into().ok()?;
            let [x, y, z, _] = mat4_mul_point3(&pipeline.model_view, point.map(|v| v as f32));
            if sprite(
                [x, y, z],
                info,
                &pipeline,
                size,
                local_scale,
                near,
                texture_size,
                &mut positions,
                &mut uv,
            ) {
                quad_indices(pushed_sprites, &mut indices);
                pushed_sprites += 1;
            }
        }
        pipeline.model_view = IDENTITY_MATRIX;
        if alpha != 255 {
            colors.resize(positions.len(), [255, 255, 255, alpha]);
        }
    } else {
        positions.extend(raw_vertices.iter().map(|v| v.map(|part| part as f32)));
        let raw_normals = arrays.normals.as_chunks::<3>().0;
        if per_primitive >= 3 && command & 0x300 != 0 {
            for i in 0..vertex_count {
                let source = if command & 0x300 == 0x200 {
                    i / per_primitive
                } else {
                    i
                };
                normals.push(raw_normals.get(source)?.map(|part| part as f32 / 4096.0));
            }
        }
        if let Some((width, height)) = texture_size {
            let coords = arrays.coordinates.as_chunks::<2>().0.get(..vertex_count)?;
            uv.extend(
                coords
                    .iter()
                    .map(|&[u, v]| [u as f32 / width as f32, v as f32 / height as f32]),
            );
        }
        if !arrays.colors.is_empty() || alpha != 255 {
            for i in 0..vertex_count {
                let color = if arrays.colors.is_empty() {
                    -1
                } else {
                    let source = if command & 0xc00 == 0x400 {
                        0
                    } else {
                        i / per_primitive
                    };
                    *arrays.colors.get(source)?
                };
                let [_, r, g, b] = color.to_be_bytes();
                colors.push([r, g, b, alpha]);
            }
        }
        if per_primitive == 4 {
            for i in 0..count {
                quad_indices(i, &mut indices);
            }
        }
    }
    Some(PreparedPrimitives {
        pipeline,
        texture_slot: None,
        kind,
        positions,
        normals,
        uv,
        colors,
        indices,
    })
}

#[cfg(test)]
mod tests;
