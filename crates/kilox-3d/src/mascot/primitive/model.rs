// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;

use super::pipeline::pipeline;
use super::{ModelPosture, PreparedPrimitives, PrimitiveTexture};
use crate::mascot::{
    evaluate_action_posture, BONE_WORDS, MODEL_FLAG_FLAT_MATERIALS, MODEL_FLAG_POLY_MATERIALS,
    MODEL_HEADER_WORDS,
};
use crate::math::{
    mat3_mul_vec3, mat4_mul, mat4_mul_point3, normal_matrix_from_mat4, vec3_normalize,
};
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, Point, PrimitiveKind,
    TextureUnitState, Winding,
};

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
