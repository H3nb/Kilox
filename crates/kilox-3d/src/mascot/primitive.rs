// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use crate::mascot::{
    evaluate_action_posture, BONE_WORDS, MODEL_FLAG_FLAT_MATERIALS, MODEL_FLAG_POLY_MATERIALS,
    MODEL_HEADER_WORDS,
};
use crate::math::{
    mat3_mul_vec3, mat4_mul, mat4_mul_point3, normal_matrix_from_mat4, vec3_normalize,
};
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, DrawBatch3d, Light3d, LightKind,
    PipelineState3d, Point, PrimitiveKind, ShadingMode, TextureCoords3d, TextureUnitState,
    Viewport3d, Winding, IDENTITY_MATRIX,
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ModelBatchKey {
    blended: bool,
    is_flat: bool,
    tex_slot: usize,
    color_key: bool,
    double_sided: bool,
    blend_mode: u8,
    lighting: bool,
    sphere_map: bool,
}

fn mascot_blend_func(blend_mode: u8) -> Option<BlendFunc> {
    let blend = match blend_mode {
        1 => Some(BlendFunc::ALPHA),
        2 => Some(BlendFunc::simple(
            BlendFactor::One,
            BlendFactor::One,
            BlendEquation::Add,
        )),
        3 => Some(BlendFunc::simple(
            BlendFactor::One,
            BlendFactor::One,
            BlendEquation::ReverseSubtract,
        )),
        _ => None,
    };
    blend.map(|b| BlendFunc {
        src_alpha: BlendFactor::Zero,
        dst_alpha: BlendFactor::One,
        ..b
    })
}

fn pattern_visible(pattern_idx: usize, effective_mask: u64) -> bool {
    pattern_idx == 0 || (pattern_idx < 64 && (effective_mask & (1u64 << pattern_idx)) != 0)
}

/// Render the immutable, indexed figure data produced by the MBAC decoder,
/// optionally skinned by an MTRA `ActionTable` posture and filtered by pattern visibility.
pub fn prepare_model(
    state: &[i32; 34],
    words: &[i32],
    size: (u32, u32),
    translation: Point,
    textures: &[PrimitiveTexture],
    sphere: Option<TextureUnitState>,
    posture: Option<ModelPosture<'_>>,
) -> Option<Vec<PreparedPrimitives>> {
    let (
        &[vertices, tex_tris, tex_quads, flat_tris, flat_quads, _patterns, num_bones, flags],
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
    let (f_tris, rest) = rest.split_at_checked(flat_tris * 4)?;
    let (f_quads, rest) = rest.split_at_checked(flat_quads * 5)?;
    let (tex_materials, rest) = if flags & MODEL_FLAG_POLY_MATERIALS != 0 {
        let (tm, tail) = rest.split_at_checked(tex_tris + tex_quads)?;
        (Some(tm), tail)
    } else {
        (None, rest)
    };
    let flat_materials = if flags & MODEL_FLAG_FLAT_MATERIALS != 0 {
        if rest.len() != flat_tris + flat_quads {
            return None;
        }
        Some(rest)
    } else {
        if !rest.is_empty() {
            return None;
        }
        None
    };

    let (action_bones, action_dyn_mask) = match posture {
        Some(p) => match evaluate_action_posture(p.action_table, p.action, p.frame_fixed) {
            Some((bones, mask)) => (Some(bones), mask),
            None => (None, None),
        },
        None => (None, None),
    };

    // Pattern 0 (common set) is always visible; dynamic patterns 1..N follow MTRA v5
    // dynamic-polygon keyframes unless overridden explicitly via Figure.setPattern().
    let explicit_pattern = state[32] & 0x80 != 0;
    let effective_pattern_mask: u64 = if !explicit_pattern {
        if let Some(dyn_mask) = action_dyn_mask {
            1u64 | u64::from(dyn_mask)
        } else {
            1u64 | (u64::from(state[33] as u32) << 1)
        }
    } else {
        1u64 | (u64::from(state[33] as u32) << 1)
    };

    let base_pipeline = pipeline(state, size, translation)?;
    let allow_semi_transparent = state[21] != 0;
    let shade = base_pipeline.lighting_enabled || sphere.is_some();

    // Evaluate hierarchical bone matrices (bind pose or MTRA animated posture).
    let mut world_bones = Vec::with_capacity(num_bones);
    let mut positions = vec![[0.0f32; 3]; vertices];
    let mut normals = if shade {
        vec![[0.0f32; 3]; vertices]
    } else {
        Vec::new()
    };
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

        let normal_mat = shade.then(|| normal_matrix_from_mat4(&world_mat));
        let end = first.checked_add(count)?;
        if end > vertices {
            return None;
        }
        for i in first..end {
            let p = mat4_mul_point3(&world_mat, local_positions[i].map(|v| v as f32));
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                return None;
            }
            positions[i] = [p[0], p[1], p[2]];
            if let Some(ref nm) = normal_mat {
                let n_local = local_normals[i].map(|v| v as f32 / 4096.0);
                normals[i] = vec3_normalize(mat3_mul_vec3(nm, n_local));
            }
        }
        first = end;
    }
    if first != vertices {
        return None;
    }

    let mut grouped: BTreeMap<ModelBatchKey, PreparedPrimitives> = BTreeMap::new();

    if tex_tris + tex_quads > 0 {
        let resolve_tex = |slot: usize| -> Option<(usize, PrimitiveTexture)> {
            if textures.is_empty() {
                return None;
            }
            let clamped = if slot < textures.len() { slot } else { 0 };
            Some((clamped, textures[clamped]))
        };
        let make_tex_key = |word: i32| -> Option<ModelBatchKey> {
            let raw = word as u32;
            let pat = ((raw >> 24) & 0xff) as usize;
            if !pattern_visible(pat, effective_pattern_mask) {
                return None;
            }
            let tex_slot = ((raw >> 16) & 0xff) as usize;
            let mat = raw & 0xffff;
            let blend_mode = if allow_semi_transparent {
                ((mat >> 1) & 0x03) as u8
            } else {
                0
            };
            let resolved_slot = if textures.is_empty() {
                0
            } else if tex_slot < textures.len() {
                tex_slot
            } else {
                0
            };
            Some(ModelBatchKey {
                blended: blend_mode != 0,
                is_flat: false,
                tex_slot: resolved_slot,
                color_key: mat & 0x10 != 0,
                double_sided: mat & 0x01 != 0,
                blend_mode,
                lighting: (mat & 0x20 != 0) && base_pipeline.lighting_enabled,
                sphere_map: (mat & 0x40 != 0) && sphere.is_some(),
            })
        };

        let mut push_tex_corners = |mat_word: i32, corners: &[i32]| -> Option<()> {
            let Some(key) = make_tex_key(mat_word) else {
                return Some(());
            };
            let tex = resolve_tex(key.tex_slot);
            let batch = grouped.entry(key).or_insert_with(|| {
                let mut tex_pipeline = base_pipeline;
                tex_pipeline.textures[0] = tex.map(|(_, mut t)| {
                    t.unit.texture.version = u64::from(key.color_key);
                    t.unit
                });
                tex_pipeline.textures[1] = if key.sphere_map { sphere } else { None };
                tex_pipeline.lighting_enabled = key.lighting;
                tex_pipeline.alpha_test = key.color_key.then_some((CompareFunc::Greater, 0.0));
                tex_pipeline.cull_mode = if key.double_sided {
                    CullMode::None
                } else {
                    CullMode::Back
                };
                tex_pipeline.front_face = Winding::Cw;
                tex_pipeline.blend = mascot_blend_func(key.blend_mode);
                if tex_pipeline.blend.is_some() {
                    tex_pipeline.depth_write = false;
                }
                PreparedPrimitives {
                    pipeline: tex_pipeline,
                    texture_slot: tex.map(|(slot, _)| slot),
                    kind: PrimitiveKind::Triangles,
                    positions: Vec::new(),
                    normals: Vec::new(),
                    uv: Vec::new(),
                    colors: Vec::new(),
                    indices: Vec::new(),
                }
            });
            let need_normals = key.lighting || key.sphere_map;
            let half_alpha = key.blend_mode == 1;
            for &word in corners {
                let word = word as u32;
                let index = (word >> 16) as usize;
                batch.positions.push(*positions.get(index)?);
                if need_normals {
                    batch.normals.push(*normals.get(index)?);
                }
                if let Some((_, texture)) = tex {
                    let (w, h) = texture.dimensions;
                    batch.uv.push([
                        ((word >> 8) & 255) as f32 / w as f32,
                        (word & 255) as f32 / h as f32,
                    ]);
                }
                if half_alpha {
                    batch.colors.push([255, 255, 255, 128]);
                }
            }
            Some(())
        };

        for (i, &tri) in tris.as_chunks::<3>().0.iter().enumerate() {
            let mat = tex_materials.map_or(0x21, |m| m[i]);
            push_tex_corners(mat, &tri)?;
        }
        for (i, &[a, b, c, d]) in quad_faces.as_chunks::<4>().0.iter().enumerate() {
            let mat = tex_materials.map_or(0x21, |m| m[tex_tris + i]);
            push_tex_corners(mat, &[a, b, c, c, b, d])?;
        }
    }

    if flat_tris + flat_quads > 0 {
        let make_flat_key = |word: i32| -> Option<ModelBatchKey> {
            let raw = word as u32;
            let pat = ((raw >> 24) & 0xff) as usize;
            if !pattern_visible(pat, effective_pattern_mask) {
                return None;
            }
            let mat = raw & 0xffff;
            let blend_mode = if allow_semi_transparent {
                ((mat >> 1) & 0x03) as u8
            } else {
                0
            };
            Some(ModelBatchKey {
                blended: blend_mode != 0,
                is_flat: true,
                tex_slot: 0,
                color_key: false,
                double_sided: mat & 0x01 != 0,
                blend_mode,
                lighting: (mat & 0x10 != 0) && base_pipeline.lighting_enabled,
                sphere_map: (mat & 0x20 != 0) && sphere.is_some(),
            })
        };

        let mut push_flat_corners = |mat_word: i32, color: i32, idxs: &[i32]| -> Option<()> {
            let Some(key) = make_flat_key(mat_word) else {
                return Some(());
            };
            let batch = grouped.entry(key).or_insert_with(|| {
                let mut flat_pipeline = base_pipeline;
                flat_pipeline.textures[0] = None;
                flat_pipeline.textures[1] = if key.sphere_map { sphere } else { None };
                flat_pipeline.lighting_enabled = key.lighting;
                flat_pipeline.cull_mode = if key.double_sided {
                    CullMode::None
                } else {
                    CullMode::Back
                };
                flat_pipeline.front_face = Winding::Cw;
                flat_pipeline.blend = mascot_blend_func(key.blend_mode);
                if flat_pipeline.blend.is_some() {
                    flat_pipeline.depth_write = false;
                }
                PreparedPrimitives {
                    pipeline: flat_pipeline,
                    texture_slot: None,
                    kind: PrimitiveKind::Triangles,
                    positions: Vec::new(),
                    normals: Vec::new(),
                    uv: Vec::new(),
                    colors: Vec::new(),
                    indices: Vec::new(),
                }
            });
            let need_normals = key.lighting || key.sphere_map;
            let [_, r, g, b_ch] = color.to_be_bytes();
            let alpha = if key.blend_mode == 1 { 128 } else { 255 };
            let rgba = [r, g, b_ch, alpha];
            for &idx in idxs {
                let index = usize::try_from(idx).ok()?;
                batch.positions.push(*positions.get(index)?);
                if need_normals {
                    batch.normals.push(*normals.get(index)?);
                }
                batch.colors.push(rgba);
            }
            Some(())
        };

        for (i, &[color, a, b, c]) in f_tris.as_chunks::<4>().0.iter().enumerate() {
            let mat = flat_materials.map_or(0x11, |m| m[i]);
            push_flat_corners(mat, color, &[a, b, c])?;
        }
        for (i, &[color, a, b, c, d]) in f_quads.as_chunks::<5>().0.iter().enumerate() {
            let mat = flat_materials.map_or(0x11, |m| m[flat_tris + i]);
            push_flat_corners(mat, color, &[a, b, c, c, b, d])?;
        }
    }

    Some(grouped.into_values().collect())
}

fn quad_indices(face: usize, out: &mut Vec<u16>) {
    let i = (face * 4) as u16;
    out.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
}

#[allow(clippy::too_many_arguments)]
fn sprite(
    [x, y, z]: [f32; 3],
    [w, h, angle, left, top, right, bottom, flags]: &[i32; 8],
    pipeline: &PipelineState3d,
    size: (u32, u32),
    local_scale: (f32, f32),
    near: f32,
    tex_size: Option<(u32, u32)>,
    positions: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return false;
    }
    let angle = (*angle & 4095) as f32 * (std::f32::consts::TAU / 4096.0);
    let (s, c) = angle.sin_cos();
    let (width, height) = (size.0 as f32, size.1 as f32);
    let persp = pipeline.projection[11] != 0.0;
    let pixel_units = flags & 1 != 0;
    let no_pers = flags & 2 != 0;
    let (scale_x, scale_y) = if pixel_units {
        let denom_x = width * pipeline.projection[0];
        let denom_y = height * pipeline.projection[5];
        if !denom_x.is_finite()
            || !denom_y.is_finite()
            || denom_x.abs() <= 1e-12
            || denom_y.abs() <= 1e-12
        {
            return false;
        }
        let inv_x = 2.0 / denom_x;
        let inv_y = -2.0 / denom_y;
        let zoom = if persp {
            if no_pers {
                z
            } else {
                near
            }
        } else {
            1.0
        };
        (inv_x * zoom, inv_y * zoom)
    } else {
        let zoom = if persp && no_pers { z / near } else { 1.0 };
        let y_sign = -pipeline.projection[5].signum();
        (local_scale.0 * zoom, y_sign * local_scale.1 * zoom)
    };
    if !scale_x.is_finite() || !scale_y.is_finite() {
        return false;
    }
    let (w, h) = (*w as f32 * 0.5, *h as f32 * 0.5);
    let mut corners = [[0.0f32; 3]; 4];
    for (dst, (dx, dy)) in corners.iter_mut().zip([(-w, -h), (w, -h), (w, h), (-w, h)]) {
        let px = x + (dx * c - dy * s) * scale_x;
        let py = y + (dx * s + dy * c) * scale_y;
        if !px.is_finite() || !py.is_finite() {
            return false;
        }
        *dst = [px, py, z];
    }
    positions.extend_from_slice(&corners);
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
    true
}

fn resolve_aspect_pair(a: f32, b: f32, width: f32, height: f32) -> Option<(f32, f32)> {
    if a > 0.0 && b > 0.0 {
        Some((a, b))
    } else if a > 0.0 && b == 0.0 {
        Some((a, a * height / width))
    } else if a == 0.0 && b > 0.0 {
        Some((b * width / height, b))
    } else {
        None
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
            } else if let Some((pw, ph)) = resolve_aspect_pair(a, b, width, height) {
                (width / pw, height / ph)
            } else {
                (0.0, 0.0)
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
            } else if let Some((pw, ph)) = resolve_aspect_pair(a, b, width, height) {
                (8192.0 * near / pw, 8192.0 * near / ph)
            } else {
                (0.0, 0.0)
            };
            [
                sx,
                0.0,
                0.0,
                0.0,
                0.0,
                -sy,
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
        if pipeline.blend.is_some() {
            pipeline.depth_write = false;
        }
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

#[cfg(test)]
mod tests;
