// SPDX-License-Identifier: GPL-3.0-only

use crate::mascot::{evaluate_action_bones, BONE_WORDS, MODEL_HEADER_WORDS};
use crate::math::{mat4_mul, mat4_mul_point3, vec3_normalize};
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, DrawBatch3d, Light3d, LightKind,
    PipelineState3d, Point, PrimitiveKind, ShadingMode, TextureCoords3d, TextureUnitState,
    Viewport3d, IDENTITY_MATRIX,
};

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
    kind: PrimitiveKind,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    colors: Vec<[u8; 4]>,
    indices: Vec<u16>,
}

impl PreparedPrimitives {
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
        for (i, point) in raw_vertices.iter().enumerate() {
            let at = if command & 0x3000 == 0x1000 { 0 } else { i * 8 };
            let info = arrays.coordinates.get(at..at + 8)?.try_into().ok()?;
            let [x, y, z, _] = mat4_mul_point3(&pipeline.model_view, point.map(|v| v as f32));
            sprite(
                [x, y, z],
                info,
                &pipeline,
                size,
                texture_size,
                &mut positions,
                &mut uv,
            );
            quad_indices(i, &mut indices);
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
        kind,
        positions,
        normals,
        uv,
        colors,
        indices,
    })
}

/// Render the immutable, indexed figure data produced by the MBAC decoder,
/// optionally skinned by an MTRA `ActionTable` posture.
pub fn prepare_model(
    state: &[i32; 34],
    words: &[i32],
    size: (u32, u32),
    translation: Point,
    texture: Option<PrimitiveTexture>,
    sphere: Option<TextureUnitState>,
    posture: Option<ModelPosture<'_>>,
) -> Option<Vec<PreparedPrimitives>> {
    let (
        &[vertices, tex_tris, tex_quads, flat_tris, flat_quads, _patterns, num_bones, _flags],
        rest,
    ) = words.split_first_chunk::<MODEL_HEADER_WORDS>()?;
    let vertices = usize::from(u16::try_from(vertices).ok()?);
    let tex_tris = usize::from(u16::try_from(tex_tris).ok()?);
    let tex_quads = usize::from(u16::try_from(tex_quads).ok()?);
    let flat_tris = usize::from(u16::try_from(flat_tris).ok()?);
    let flat_quads = usize::from(u16::try_from(flat_quads).ok()?);
    let num_bones = usize::from(u16::try_from(num_bones).ok()?);
    if vertices == 0 || num_bones == 0 {
        return None;
    }

    let (local_positions, rest) = rest.split_at_checked(vertices * 3)?;
    let (local_normals, rest) = rest.split_at_checked(vertices * 3)?;
    let (bone_data, rest) = rest.split_at_checked(num_bones * BONE_WORDS)?;
    let (tris, rest) = rest.split_at_checked(tex_tris * 3)?;
    let (quad_faces, rest) = rest.split_at_checked(tex_quads * 4)?;
    let (f_tris, f_quads) = rest.split_at_checked(flat_tris * 4)?;
    if f_quads.len() != flat_quads * 5 {
        return None;
    }

    let action_bones = match posture {
        Some(p) => evaluate_action_bones(p.action_table, p.action, p.frame_fixed),
        None => None,
    };

    // Evaluate hierarchical bone matrices (bind pose or MTRA animated posture).
    let mut world_bones = Vec::with_capacity(num_bones);
    let mut positions = vec![[0.0f32; 3]; vertices];
    let mut normals = vec![[0.0f32; 3]; vertices];
    let local_positions = local_positions.as_chunks::<3>().0;
    let local_normals = local_normals.as_chunks::<3>().0;
    let mut first = 0usize;
    for (bone_idx, bone) in bone_data.as_chunks::<BONE_WORDS>().0.iter().enumerate() {
        let count = usize::try_from(bone[0]).ok()?;
        let parent = bone[1];
        let mut local_mat = [0.0f32; 16];
        local_mat[15] = 1.0;
        for row in 0..3 {
            for col in 0..4 {
                let raw = bone[2 + row * 4 + col] as f32;
                local_mat[col * 4 + row] = if col == 3 { raw } else { raw / 4096.0 };
            }
        }
        if let Some(ref anim_mats) = action_bones {
            if let Some(anim) = anim_mats.get(bone_idx) {
                local_mat = mat4_mul(&local_mat, anim);
            }
        }
        let world_mat = if parent >= 0 {
            mat4_mul(world_bones.get(parent as usize)?, &local_mat)
        } else {
            local_mat
        };
        if !world_mat.iter().all(|v| v.is_finite()) {
            return None;
        }
        world_bones.push(world_mat);

        let end = first.checked_add(count)?;
        if end > vertices {
            return None;
        }
        for i in first..end {
            let p = mat4_mul_point3(&world_mat, local_positions[i].map(|v| v as f32));
            positions[i] = [p[0], p[1], p[2]];
            let n_local = local_normals[i].map(|v| v as f32 / 4096.0);
            let n_world = [
                world_mat[0] * n_local[0] + world_mat[4] * n_local[1] + world_mat[8] * n_local[2],
                world_mat[1] * n_local[0] + world_mat[5] * n_local[1] + world_mat[9] * n_local[2],
                world_mat[2] * n_local[0] + world_mat[6] * n_local[1] + world_mat[10] * n_local[2],
            ];
            normals[i] = if action_bones.is_some() {
                vec3_normalize(n_world)
            } else {
                n_local
            };
        }
        first = end;
    }
    if first != vertices {
        return None;
    }

    let base_pipeline = pipeline(state, size, translation)?;
    let shade = base_pipeline.lighting_enabled || sphere.is_some();
    let mut batches = Vec::with_capacity(2);

    if tex_tris + tex_quads > 0 {
        let mut tex_pipeline = base_pipeline;
        tex_pipeline.textures[0] = texture.map(|t| t.unit);
        tex_pipeline.textures[1] = sphere;
        let corners = tex_tris * 3 + tex_quads * 6;
        let mut prepared = PreparedPrimitives {
            pipeline: tex_pipeline,
            kind: PrimitiveKind::Triangles,
            positions: Vec::with_capacity(corners),
            normals: if shade {
                Vec::with_capacity(corners)
            } else {
                Vec::new()
            },
            uv: if texture.is_some() {
                Vec::with_capacity(corners)
            } else {
                Vec::new()
            },
            colors: Vec::new(),
            indices: Vec::new(),
        };
        let mut append = |word: i32| {
            let word = word as u32;
            let index = (word >> 16) as usize;
            prepared.positions.push(*positions.get(index)?);
            if shade {
                prepared.normals.push(*normals.get(index)?);
            }
            if let Some(texture) = texture {
                let (w, h) = texture.dimensions;
                prepared.uv.push([
                    ((word >> 8) & 255) as f32 / w as f32,
                    (word & 255) as f32 / h as f32,
                ]);
            }
            Some(())
        };
        for &corner in tris {
            append(corner)?;
        }
        for &[a, b, c, d] in quad_faces.as_chunks::<4>().0 {
            for corner in [a, b, c, c, b, d] {
                append(corner)?;
            }
        }
        batches.push(prepared);
    }

    if flat_tris + flat_quads > 0 {
        let mut flat_pipeline = base_pipeline;
        flat_pipeline.textures[0] = None;
        flat_pipeline.textures[1] = sphere;
        let corners = flat_tris * 3 + flat_quads * 6;
        let mut prepared = PreparedPrimitives {
            pipeline: flat_pipeline,
            kind: PrimitiveKind::Triangles,
            positions: Vec::with_capacity(corners),
            normals: if shade {
                Vec::with_capacity(corners)
            } else {
                Vec::new()
            },
            uv: Vec::new(),
            colors: Vec::with_capacity(corners),
            indices: Vec::new(),
        };
        let mut append_flat = |index: i32, rgba: [u8; 4]| {
            let index = usize::try_from(index).ok()?;
            prepared.positions.push(*positions.get(index)?);
            if shade {
                prepared.normals.push(*normals.get(index)?);
            }
            prepared.colors.push(rgba);
            Some(())
        };
        for &[color, a, b, c] in f_tris.as_chunks::<4>().0 {
            let [_, r, g, b_ch] = color.to_be_bytes();
            let rgba = [r, g, b_ch, 255];
            for idx in [a, b, c] {
                append_flat(idx, rgba)?;
            }
        }
        for &[color, a, b, c, d] in f_quads.as_chunks::<5>().0 {
            let [_, r, g, b_ch] = color.to_be_bytes();
            let rgba = [r, g, b_ch, 255];
            for idx in [a, b, c, c, b, d] {
                append_flat(idx, rgba)?;
            }
        }
        batches.push(prepared);
    }

    Some(batches)
}

fn quad_indices(face: usize, out: &mut Vec<u16>) {
    let i = (face * 4) as u16;
    out.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
}

fn sprite(
    [x, y, z]: [f32; 3],
    [w, h, angle, left, top, right, bottom, flags]: &[i32; 8],
    pipeline: &PipelineState3d,
    size: (u32, u32),
    tex_size: Option<(u32, u32)>,
    positions: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
) {
    let angle = (*angle & 4095) as f32 * (std::f32::consts::TAU / 4096.0);
    let (s, c) = angle.sin_cos();
    let (width, height) = (size.0 as f32, size.1 as f32);
    let persp = pipeline.projection[11] != 0.0;
    let pixel_units = flags & 1 != 0;
    let inv_x = 2.0 / (width * pipeline.projection[0]);
    let inv_y = -2.0 / (height * pipeline.projection[5]);
    let depth = if persp { z } else { 1.0 };
    let zoom = if persp && flags & 2 != 0 { depth } else { 1.0 };
    let (scale_x, scale_y) = if pixel_units {
        let zoom = if persp { depth } else { 1.0 };
        (inv_x * zoom, inv_y * zoom)
    } else {
        (zoom, -pipeline.projection[5].signum() * zoom)
    };
    let (w, h) = (*w as f32 * 0.5, *h as f32 * 0.5);
    for (dx, dy) in [(-w, -h), (w, -h), (w, h), (-w, h)] {
        positions.push([
            x + (dx * c - dy * s) * scale_x,
            y + (dx * s + dy * c) * scale_y,
            z,
        ]);
    }
    if let Some((width, height)) = tex_size {
        for (u, v) in [
            (*left, *top),
            (*right, *top),
            (*right, *bottom),
            (*left, *bottom),
        ] {
            uv.push([u as f32 / width as f32, v as f32 / height as f32]);
        }
    }
}

fn pipeline(state: &[i32; 34], (w, h): (u32, u32), translation: Point) -> Option<PipelineState3d> {
    let (width, height) = (w as f32, h as f32);
    if w == 0 || h == 0 {
        return None;
    }
    let command = state[32];
    let model_view = std::array::from_fn(|i| {
        let row = i % 4;
        let col = i / 4;
        if row == 3 {
            return if i == 15 { 1.0 } else { 0.0 };
        }
        let value = state[row * 4 + col] as f32;
        if col == 3 {
            value
        } else {
            value / 4096.0
        }
    });
    let x = 2.0 * (state[17] as f32 + state[19] as f32 + translation.x as f32) / width - 1.0;
    let y = 1.0 - 2.0 * (state[18] as f32 + state[20] as f32 + translation.y as f32) / height;
    let (a, b) = (state[13] as f32, state[14] as f32);
    let projection = match state[12] {
        0 | 1 => {
            let (sx, sy) = if state[12] == 0 {
                (a / 4096.0, b / 4096.0)
            } else {
                (width / a.max(1.0), height / b.max(1.0))
            };
            [
                2.0 * sx / width,
                0.0,
                0.0,
                0.0,
                0.0,
                -2.0 * sy / height,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0 / 32768.0,
                0.0,
                x,
                y,
                0.0,
                1.0,
            ]
        }
        2 | 3 => {
            let (near, far) = (state[15] as f32, state[16] as f32);
            if near <= 0.0 || far <= near {
                return None;
            }
            let (sx, sy) = if state[12] == 2 {
                let f = 1.0 / (a * (std::f32::consts::PI / 4096.0)).tan();
                (f * height / width, f)
            } else {
                (8192.0 * near / a.max(1.0), 8192.0 * near / b.max(1.0))
            };
            [
                sx,
                0.0,
                0.0,
                0.0,
                0.0,
                sy,
                0.0,
                0.0,
                x,
                y,
                (far + near) / (far - near),
                1.0,
                0.0,
                0.0,
                -2.0 * far * near / (far - near),
                0.0,
            ]
        }
        _ => return None,
    };
    let mut pipeline = PipelineState3d {
        viewport: Viewport3d {
            width: w,
            height: h,
            ..Viewport3d::default()
        },
        model_view,
        projection,
        depth_func: CompareFunc::Lequal,
        alpha_test: (command & 0x10 != 0).then_some((CompareFunc::Greater, 0.0)),
        color_material: true,
        ..PipelineState3d::default()
    };
    if state[21] != 0 {
        let blend = match command & 0x60 {
            0x20 => Some(BlendFunc::ALPHA),
            0x40 => Some(BlendFunc::simple(
                BlendFactor::One,
                BlendFactor::One,
                BlendEquation::Add,
            )),
            0x60 => Some(BlendFunc::simple(
                BlendFactor::One,
                BlendFactor::One,
                BlendEquation::ReverseSubtract,
            )),
            _ => None,
        };
        pipeline.blend = blend.map(|b| BlendFunc {
            src_alpha: BlendFactor::Zero,
            dst_alpha: BlendFactor::One,
            ..b
        });
    }
    if state[26] != 0 && command & 1 != 0 {
        pipeline.lighting_enabled = true;
        let intensity = (state[30] as f32 / 4096.0).clamp(0.0, 1.0);
        let ambient = (state[31] as f32 / 4096.0).clamp(0.0, 1.0);
        pipeline.global_ambient = [ambient, ambient, ambient, 1.0];
        pipeline.lights[0] = Light3d {
            kind: LightKind::Directional,
            position: [state[27] as f32, state[28] as f32, state[29] as f32, 0.0],
            diffuse: [intensity, intensity, intensity, 1.0],
            ..Light3d::default()
        };
        pipeline.light_count = 1;
        if state[22] == 1 {
            pipeline.shading = ShadingMode::Toon {
                threshold: state[23] as f32 / 255.0,
                high: state[24] as f32 / 255.0,
                low: state[25] as f32 / 255.0,
            };
        }
    }
    Some(pipeline)
}
