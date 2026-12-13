// SPDX-License-Identifier: GPL-3.0-only
//! Watertight half-space triangle software rasterizer.

use super::fragment::commit_fragment;
use super::{
    edge_function, is_top_left, perspective_weights, project_uv, BoundTextures, RasterTarget,
    ScreenVertex, TextureLod,
};
use crate::texture::apply_tex_env;
use kilox_host::{PipelineState3d, MAX_TEX_UNITS};

/// Smallest resolvable polygon-offset unit (tuned to 16-bit J2ME depth precision).
const DEPTH_OFFSET_UNIT: f32 = 1.0 / 65_535.0;

#[inline]
fn triangle_depth_offset(
    state: &PipelineState3d,
    v0: &ScreenVertex,
    v1: &ScreenVertex,
    v2: &ScreenVertex,
    inv_area: f32,
) -> f32 {
    if state.polygon_offset_factor == 0.0 && state.polygon_offset_units == 0.0 {
        return 0.0;
    }
    let dz_dx = ((v2.y - v0.y) * (v1.z - v0.z) - (v1.y - v0.y) * (v2.z - v0.z)) * inv_area;
    let dz_dy = ((v1.x - v0.x) * (v2.z - v0.z) - (v2.x - v0.x) * (v1.z - v0.z)) * inv_area;
    let max_slope = dz_dx.abs().max(dz_dy.abs());
    state.polygon_offset_factor * max_slope + state.polygon_offset_units * DEPTH_OFFSET_UNIT
}

#[inline]
fn prepare_triangle_lods(
    bound_textures: &BoundTextures<'_>,
    verts: [&ScreenVertex; 3],
    inv_w: [f64; 3],
    inv_area: f32,
) -> [TextureLod; MAX_TEX_UNITS] {
    let [v0, v1, v2] = verts;
    let dx = [v2.y - v0.y, v0.y - v1.y].map(|d| f64::from(d) * f64::from(inv_area));
    let dy = [v0.x - v2.x, v1.x - v0.x].map(|d| f64::from(d) * f64::from(inv_area));
    std::array::from_fn(|unit| {
        let Some((unit_state, texture)) = bound_textures[unit] else {
            return TextureLod::Fixed(0.0);
        };
        if texture.levels.len() == 1 && unit_state.min_filter == unit_state.mag_filter {
            return TextureLod::Fixed(0.0);
        }
        let [a, b, c] =
            std::array::from_fn(|i| verts[i].tex_coords[unit].map(|v| f64::from(v) * inv_w[i]));
        let gradient =
            |[k1, k2]: [f64; 2]| std::array::from_fn(|i| k1 * (b[i] - a[i]) + k2 * (c[i] - a[i]));
        TextureLod::new(texture, gradient(dx), gradient(dy), a[2])
    })
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn sample_triangle_textures(
    mut frag: [f32; 4],
    bound_textures: &BoundTextures<'_>,
    projective: &[bool; MAX_TEX_UNITS],
    lods: &[TextureLod; MAX_TEX_UNITS],
    v0: &ScreenVertex,
    v1: &ScreenVertex,
    v2: &ScreenVertex,
    weights: [f32; 3],
    inverse_w: f64,
) -> [f32; 4] {
    let [w0, w1, w2] = weights;
    for unit in 0..MAX_TEX_UNITS {
        if let Some((unit_state, tex)) = bound_textures[unit] {
            let s = w0 * v0.tex_coords[unit][0]
                + w1 * v1.tex_coords[unit][0]
                + w2 * v2.tex_coords[unit][0];
            let t = w0 * v0.tex_coords[unit][1]
                + w1 * v1.tex_coords[unit][1]
                + w2 * v2.tex_coords[unit][1];
            let q = if projective[unit] {
                w0 * v0.tex_coords[unit][2]
                    + w1 * v1.tex_coords[unit][2]
                    + w2 * v2.tex_coords[unit][2]
            } else {
                1.0
            };
            let uv = project_uv([s, t, q]);
            let lod = lods[unit].at(uv, f64::from(q) * inverse_w);
            let texel = tex.sample(uv[0], uv[1], unit_state, lod);
            frag = apply_tex_env(
                frag,
                texel,
                tex.format,
                unit_state.env_mode,
                unit_state.env_color,
            );
        }
    }
    frag
}

/// Rasterizes a screen-space triangle whose vertices `(v0, v1, v2)` have strictly
/// positive `edge_function(v0, v1, v2) > 0`.
pub(crate) fn rasterize_triangle(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    v0: &ScreenVertex,
    v1: &ScreenVertex,
    v2: &ScreenVertex,
    area: f32,
) {
    if area <= 1e-8 || !area.is_finite() {
        return;
    }

    let clip_min_x = target.clip.origin.x.max(0);
    let clip_min_y = target.clip.origin.y.max(0);
    let clip_max_x = (target.clip.origin.x as i64 + i64::from(target.clip.width))
        .min(i64::from(target.width)) as i32;
    let clip_max_y = (target.clip.origin.y as i64 + i64::from(target.clip.height))
        .min(i64::from(target.height)) as i32;

    let min_x = (v0.x.min(v1.x).min(v2.x).floor() as i32).max(clip_min_x);
    let min_y = (v0.y.min(v1.y).min(v2.y).floor() as i32).max(clip_min_y);
    let max_x = (v0.x.max(v1.x).max(v2.x).ceil() as i32).min(clip_max_x);
    let max_y = (v0.y.max(v1.y).max(v2.y).ceil() as i32).min(clip_max_y);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let inv_area = 1.0 / area;
    let tl0 = is_top_left(v1.x, v1.y, v2.x, v2.y);
    let tl1 = is_top_left(v2.x, v2.y, v0.x, v0.y);
    let tl2 = is_top_left(v0.x, v0.y, v1.x, v1.y);
    let depth_offset = triangle_depth_offset(state, v0, v1, v2, inv_area);

    let perspective = state.perspective_correction;
    let verts = [v0, v1, v2];
    let projective = std::array::from_fn::<_, MAX_TEX_UNITS, _>(|unit| {
        verts.iter().any(|vertex| vertex.tex_coords[unit][2] != 1.0)
    });
    let inv_w = verts.map(|v| if perspective { v.inv_w } else { 1.0 });
    let lods = prepare_triangle_lods(bound_textures, verts, inv_w, inv_area);

    let stride = target.width as usize;
    let start_x = min_x as f32 + 0.5;
    let start_y = min_y as f32 + 0.5;
    let (dx0, dy0) = (v1.y - v2.y, v2.x - v1.x);
    let (dx1, dy1) = (v2.y - v0.y, v0.x - v2.x);
    let (dx2, dy2) = (v0.y - v1.y, v1.x - v0.x);
    let mut e0_row = edge_function(v1.x, v1.y, v2.x, v2.y, start_x, start_y);
    let mut e1_row = edge_function(v2.x, v2.y, v0.x, v0.y, start_x, start_y);
    let mut e2_row = edge_function(v0.x, v0.y, v1.x, v1.y, start_x, start_y);

    for py in min_y..max_y {
        let row_offset = py as usize * stride;
        let (mut e0, mut e1, mut e2) = (e0_row, e1_row, e2_row);
        for px in min_x..max_x {
            let inside0 = if tl0 { e0 >= 0.0 } else { e0 > 0.0 };
            let inside1 = if tl1 { e1 >= 0.0 } else { e1 > 0.0 };
            let inside2 = if tl2 { e2 >= 0.0 } else { e2 > 0.0 };
            if inside0 && inside1 && inside2 {
                let (b0, b1, b2) = (e0 * inv_area, e1 * inv_area, e2 * inv_area);
                let depth = (b0 * v0.z + b1 * v1.z + b2 * v2.z + depth_offset).clamp(0.0, 1.0);
                let idx = row_offset + px as usize;
                let depth_passes = if state.depth_test {
                    target.depth.as_ref().is_none_or(|depth_buf| {
                        state
                            .depth_func
                            .test_f32(depth, f32::from_bits(depth_buf[idx]))
                    })
                } else {
                    true
                };
                if depth_passes {
                    let (weights, inverse_w) = if perspective {
                        perspective_weights([b0, b1, b2], inv_w)
                    } else {
                        ([b0, b1, b2], 1.0)
                    };
                    let [w0, w1, w2] = weights;
                    let base_frag = [
                        w0 * v0.color[0] + w1 * v1.color[0] + w2 * v2.color[0],
                        w0 * v0.color[1] + w1 * v1.color[1] + w2 * v2.color[1],
                        w0 * v0.color[2] + w1 * v1.color[2] + w2 * v2.color[2],
                        w0 * v0.color[3] + w1 * v1.color[3] + w2 * v2.color[3],
                    ];
                    let frag = sample_triangle_textures(
                        base_frag,
                        bound_textures,
                        &projective,
                        &lods,
                        v0,
                        v1,
                        v2,
                        weights,
                        inverse_w,
                    );
                    let eye_depth = w0 * v0.eye_depth + w1 * v1.eye_depth + w2 * v2.eye_depth;
                    commit_fragment(target, state, idx, depth, frag, eye_depth);
                }
            }
            e0 += dx0;
            e1 += dx1;
            e2 += dx2;
        }
        e0_row += dy0;
        e1_row += dy1;
        e2_row += dy2;
    }
}
