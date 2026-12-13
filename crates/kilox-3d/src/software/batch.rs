// SPDX-License-Identifier: GPL-3.0-only
use super::ActivePass;
use crate::clip::{clip_line, clip_triangle, point_in_frustum, ClipVertex};
use crate::lighting::{shade_vertex, PreparedLighting};
use crate::math::{mat3_mul_vec3, mat4_mul, mat4_mul_vec4, normal_matrix_from_mat4};
use crate::raster::{
    edge_function, rasterize_line, rasterize_point, rasterize_triangle, BoundTextures,
    RasterTarget, ScreenVertex,
};
use crate::texture::{sphere_map_uv, transform_uv, CachedTexture};
use kilox_host::{
    BackgroundBlit, BackgroundRepeat, CullMode, DrawBatch3d, PipelineState3d, Point, PrimitiveKind,
    Rect, RenderError3d, ShadingMode, TexGenMode, TextureCoords3d, Viewport3d, Winding,
    MAX_TEX_UNITS,
};
use std::collections::BTreeMap;

pub(super) fn draw_batch(
    mut target: RasterTarget<'_>,
    textures: &BTreeMap<kilox_host::TextureId, CachedTexture>,
    vertex_scratch: &mut Vec<ClipVertex>,
    state: &PipelineState3d,
    batch: &DrawBatch3d<'_>,
) -> Result<(), RenderError3d> {
    if batch.positions.is_empty() || state.viewport.width == 0 || state.viewport.height == 0 {
        return Ok(());
    }

    target.clip = intersect_rect(
        target.clip,
        Rect {
            origin: Point {
                x: state.viewport.x,
                y: state.viewport.y,
            },
            width: state.viewport.width,
            height: state.viewport.height,
        },
    );
    if let Some(scissor) = state.scissor {
        target.clip = intersect_rect(target.clip, scissor);
    }
    if target.clip.width == 0 || target.clip.height == 0 {
        return Ok(());
    }

    // Resolve bound textures and precomputed light vectors once per batch.
    let bound_textures: BoundTextures<'_> = std::array::from_fn(|unit| {
        let unit_state = state.textures[unit].as_ref()?;
        let tex = textures
            .get(&unit_state.texture.id)
            .filter(|tex| tex.key == unit_state.texture)?;
        Some((unit_state, tex))
    });
    let prepared_lights = PreparedLighting::new(state);
    let needs_normals = state.lighting_enabled
        || bound_textures
            .iter()
            .any(|slot| slot.is_some_and(|(u, _)| u.tex_gen == TexGenMode::SphereMap));

    // Transform and light all vertices in the batch once.
    let mvp = mat4_mul(&state.projection, &state.model_view);
    let normal_mat = needs_normals.then(|| normal_matrix_from_mat4(&state.model_view));
    vertex_scratch.clear();
    vertex_scratch
        .try_reserve(batch.positions.len())
        .map_err(|_| RenderError3d::AllocationFailed)?;

    let default_color = rgba_bytes_to_f32(batch.default_color);
    for (i, &pos) in batch.positions.iter().enumerate() {
        let w = batch
            .position_w
            .and_then(|values| values.get(i))
            .copied()
            .unwrap_or(1.0);
        let position = [pos[0], pos[1], pos[2], w];
        let eye = mat4_mul_vec4(&state.model_view, position);
        let eye_depth = -eye[2];
        let [x, y, z, w] = eye;
        let eye_pos = if w == 0.0 {
            [x, y, z]
        } else {
            [x / w, y / w, z / w]
        };
        let clip = mat4_mul_vec4(&mvp, position);

        let eye_normal = if let Some(ref normal_mat) = normal_mat {
            let raw_normal = batch
                .normals
                .and_then(|n| n.get(i).copied())
                .unwrap_or([0.0, 0.0, 1.0]);
            mat3_mul_vec3(normal_mat, raw_normal)
        } else {
            [0.0, 0.0, 1.0]
        };

        let vcolor = batch
            .colors
            .and_then(|c| c.get(i).copied())
            .map(rgba_bytes_to_f32)
            .unwrap_or(default_color);

        let (front_color, back_color) = if state.lighting_enabled {
            let front = shade_vertex(state, &prepared_lights, eye_pos, eye_normal, vcolor, false);
            let back = if state.two_sided_lighting {
                shade_vertex(state, &prepared_lights, eye_pos, eye_normal, vcolor, true)
            } else {
                front
            };
            (front, back)
        } else {
            (vcolor, vcolor)
        };

        let mut tex_coords = [[0.0, 0.0, 1.0]; MAX_TEX_UNITS];
        for (unit, dst) in tex_coords.iter_mut().enumerate() {
            if let Some((unit_state, _)) = bound_textures[unit] {
                let uv = match unit_state.tex_gen {
                    TexGenMode::ExplicitUv => match batch.tex_coords[unit] {
                        Some(TextureCoords3d::Projective(coords)) => {
                            *dst = coords.get(i).copied().unwrap_or(*dst);
                            continue;
                        }
                        Some(TextureCoords3d::Constant(coords)) => {
                            *dst = coords;
                            continue;
                        }
                        Some(TextureCoords3d::Uvr(coords)) => {
                            coords.get(i).copied().unwrap_or_default()
                        }
                        Some(TextureCoords3d::Uv(coords)) => {
                            let [s, t] = coords.get(i).copied().unwrap_or_default();
                            [s, t, 0.0]
                        }
                        _ => [0.0, 0.0, 0.0],
                    },
                    TexGenMode::SphereMap => {
                        let [s, t] = sphere_map_uv(eye_normal);
                        [s, t, 0.0]
                    }
                };
                *dst = transform_uv(&unit_state.matrix, uv);
            }
        }

        vertex_scratch.push(ClipVertex {
            clip,
            eye_depth,
            color: front_color,
            back_color,
            tex_coords,
        });
    }

    let index_count = batch.indices.map_or(batch.positions.len(), <[u16]>::len);
    let vert_len = vertex_scratch.len();
    let resolve = |slot: usize| -> Option<usize> {
        let idx = match batch.indices {
            Some(indices) => usize::from(*indices.get(slot)?),
            None => slot,
        };
        (idx < vert_len).then_some(idx)
    };

    match batch.primitive {
        PrimitiveKind::Points => {
            for slot in 0..index_count {
                let Some(i0) = resolve(slot) else { continue };
                let v = vertex_scratch[i0];
                if point_in_frustum(&v) {
                    let sv = ScreenVertex::from_clip(&v, &state.viewport, false);
                    rasterize_point(&mut target, state, &bound_textures, &sv);
                }
            }
        }
        PrimitiveKind::Lines => {
            for pair in (0..index_count).step_by(2) {
                let (Some(i0), Some(i1)) = (resolve(pair), resolve(pair + 1)) else {
                    break;
                };
                emit_line(
                    &mut target,
                    state,
                    &bound_textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                );
            }
        }
        PrimitiveKind::LineStrip => {
            for slot in 0..index_count.saturating_sub(1) {
                let (Some(i0), Some(i1)) = (resolve(slot), resolve(slot + 1)) else {
                    break;
                };
                emit_line(
                    &mut target,
                    state,
                    &bound_textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                );
            }
        }
        PrimitiveKind::LineLoop => {
            if index_count >= 2 {
                for slot in 0..index_count {
                    let next = (slot + 1) % index_count;
                    let (Some(i0), Some(i1)) = (resolve(slot), resolve(next)) else {
                        break;
                    };
                    emit_line(
                        &mut target,
                        state,
                        &bound_textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                    );
                }
            }
        }
        PrimitiveKind::Triangles => {
            for tri in (0..index_count).step_by(3) {
                let (Some(i0), Some(i1), Some(i2)) =
                    (resolve(tri), resolve(tri + 1), resolve(tri + 2))
                else {
                    break;
                };
                emit_triangle(
                    &mut target,
                    state,
                    &bound_textures,
                    vertex_scratch[i0],
                    vertex_scratch[i1],
                    vertex_scratch[i2],
                );
            }
        }
        PrimitiveKind::TriangleStrip => {
            for slot in 0..index_count.saturating_sub(2) {
                let (Some(i0), Some(i1), Some(i2)) =
                    (resolve(slot), resolve(slot + 1), resolve(slot + 2))
                else {
                    break;
                };
                // Odd strip triangles flip winding to preserve consistent front orientation.
                if slot % 2 == 0 {
                    emit_triangle(
                        &mut target,
                        state,
                        &bound_textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                        vertex_scratch[i2],
                    );
                } else {
                    emit_triangle(
                        &mut target,
                        state,
                        &bound_textures,
                        vertex_scratch[i1],
                        vertex_scratch[i0],
                        vertex_scratch[i2],
                    );
                }
            }
        }
        PrimitiveKind::TriangleFan => {
            if let Some(i0) = resolve(0) {
                for slot in 1..index_count.saturating_sub(1) {
                    let (Some(i1), Some(i2)) = (resolve(slot), resolve(slot + 1)) else {
                        break;
                    };
                    emit_triangle(
                        &mut target,
                        state,
                        &bound_textures,
                        vertex_scratch[i0],
                        vertex_scratch[i1],
                        vertex_scratch[i2],
                    );
                }
            }
        }
    }
    Ok(())
}

fn emit_line(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    mut a: ClipVertex,
    b: ClipVertex,
) {
    if matches!(state.shading, ShadingMode::Flat) {
        a.color = b.color;
    }
    if let Some([ca, cb]) = clip_line(a, b, state.perspective_correction) {
        let sa = ScreenVertex::from_clip(&ca, &state.viewport, false);
        let sb = ScreenVertex::from_clip(&cb, &state.viewport, false);
        rasterize_line(target, state, bound_textures, &sa, &sb);
    }
}

fn emit_triangle(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    mut v0: ClipVertex,
    mut v1: ClipVertex,
    v2: ClipVertex,
) {
    if matches!(state.shading, ShadingMode::Flat) {
        v0.color = v2.color;
        v1.color = v2.color;
        v0.back_color = v2.back_color;
        v1.back_color = v2.back_color;
    }

    let poly = clip_triangle(v0, v1, v2, state.perspective_correction);
    let verts = poly.as_slice();
    if verts.len() < 3 {
        return;
    }

    for i in 1..verts.len() - 1 {
        let a = ScreenVertex::from_clip(&verts[0], &state.viewport, false);
        let b = ScreenVertex::from_clip(&verts[i], &state.viewport, false);
        let c = ScreenVertex::from_clip(&verts[i + 1], &state.viewport, false);

        // In top-left screen coordinates (+Y down), `area < 0` corresponds to NDC CCW.
        let area = edge_function(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() <= 1e-8 || !area.is_finite() {
            continue;
        }
        let is_ccw = area < 0.0;
        let is_front = match state.front_face {
            Winding::Ccw => is_ccw,
            Winding::Cw => !is_ccw,
        };
        let culled = matches!(
            (state.cull_mode, is_front),
            (CullMode::Back, false) | (CullMode::Front, true) | (CullMode::Both, _)
        );
        if culled {
            continue;
        }

        let use_back = !is_front && state.two_sided_lighting && state.lighting_enabled;
        let (sa, sb, sc) = if use_back {
            (
                ScreenVertex::from_clip(&verts[0], &state.viewport, true),
                ScreenVertex::from_clip(&verts[i], &state.viewport, true),
                ScreenVertex::from_clip(&verts[i + 1], &state.viewport, true),
            )
        } else {
            (a, b, c)
        };

        if area > 0.0 {
            rasterize_triangle(target, state, bound_textures, &sa, &sb, &sc, area);
        } else {
            rasterize_triangle(target, state, bound_textures, &sa, &sc, &sb, -area);
        }
    }
}

pub(super) fn blit_background(
    pass: &mut ActivePass,
    bg: &BackgroundBlit<'_>,
    vp: &Viewport3d,
    area: Rect,
) {
    if bg.crop_width == 0 || bg.crop_height == 0 || vp.width == 0 || vp.height == 0 {
        return;
    }
    let (img_w, img_h) = bg.image.dimensions();
    if img_w == 0 || img_h == 0 {
        return;
    }
    let img_pixels = bg.image.pixels();
    let stride = pass.width as usize;
    let x0 = area.origin.x;
    let x1 = x0 + area.width as i32;
    let y0 = area.origin.y;
    let y1 = y0 + area.height as i32;

    for y in y0..y1 {
        let rel_y = (y - vp.y) as f32 / vp.height as f32;
        let src_y_raw = bg.crop_y + (rel_y * bg.crop_height as f32).floor() as i32;
        let src_y = match bg.mode_y {
            BackgroundRepeat::Repeat => src_y_raw.rem_euclid(img_h as i32) as usize,
            BackgroundRepeat::Border => {
                if src_y_raw < 0 || src_y_raw >= img_h as i32 {
                    continue;
                }
                src_y_raw as usize
            }
        };
        let row_dst = y as usize * stride;
        let row_src = src_y * img_w as usize;
        for x in x0..x1 {
            let rel_x = (x - vp.x) as f32 / vp.width as f32;
            let src_x_raw = bg.crop_x + (rel_x * bg.crop_width as f32).floor() as i32;
            let src_x = match bg.mode_x {
                BackgroundRepeat::Repeat => src_x_raw.rem_euclid(img_w as i32) as usize,
                BackgroundRepeat::Border => {
                    if src_x_raw < 0 || src_x_raw >= img_w as i32 {
                        continue;
                    }
                    src_x_raw as usize
                }
            };
            pass.color[row_dst + x as usize] = img_pixels[row_src + src_x];
        }
    }
}

pub(super) fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = i64::from(a.origin.x).max(i64::from(b.origin.x));
    let y0 = i64::from(a.origin.y).max(i64::from(b.origin.y));
    let x1 = (i64::from(a.origin.x) + i64::from(a.width))
        .min(i64::from(b.origin.x) + i64::from(b.width));
    let y1 = (i64::from(a.origin.y) + i64::from(a.height))
        .min(i64::from(b.origin.y) + i64::from(b.height));
    if x1 <= x0 || y1 <= y0 {
        Rect {
            origin: Point { x: 0, y: 0 },
            width: 0,
            height: 0,
        }
    } else {
        Rect {
            origin: Point {
                x: x0 as i32,
                y: y0 as i32,
            },
            width: (x1 - x0) as u32,
            height: (y1 - y0) as u32,
        }
    }
}

#[inline]
fn rgba_bytes_to_f32(bytes: [u8; 4]) -> [f32; 4] {
    const INV_255: f32 = 1.0 / 255.0;
    [
        f32::from(bytes[0]) * INV_255,
        f32::from(bytes[1]) * INV_255,
        f32::from(bytes[2]) * INV_255,
        f32::from(bytes[3]) * INV_255,
    ]
}
