// SPDX-License-Identifier: GPL-3.0-only
//! Screen-space line and point software rasterizers.

use super::fragment::commit_fragment;
use super::{
    perspective_weights, project_uv, BoundTextures, RasterTarget, ScreenVertex, TextureLod,
};
use crate::texture::apply_tex_env;
use kilox_host::{PipelineState3d, Rect, MAX_TEX_UNITS};

/// Rasterizes a clipped screen-space line using half-open major-axis coverage.
pub(crate) fn rasterize_line(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    a: &ScreenVertex,
    b: &ScreenVertex,
) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let x_major = dx.abs() >= dy.abs();
    let (major_a, major_b, minor_a, minor_delta, clip_start, clip_size) = if x_major {
        (a.x, b.x, a.y, dy, target.clip.origin.x, target.clip.width)
    } else {
        (a.y, b.y, a.x, dx, target.clip.origin.y, target.clip.height)
    };
    let first = major_a.floor() as i32;
    let last = major_b.floor() as i32;
    // Include the starting pixel and exclude the terminal pixel. Each major
    // coordinate is visited once, so adjacent segments blend a joint once.
    let (start, end) = if first <= last {
        (first, last)
    } else {
        (last.saturating_add(1), first.saturating_add(1))
    };
    let clip_end = (i64::from(clip_start) + i64::from(clip_size)) as i32;
    let perspective = state.perspective_correction;
    let inv_w = [a, b].map(|v| if perspective { v.inv_w } else { 1.0 });
    let length = f64::from(dx).hypot(f64::from(dy));
    let lods: [TextureLod; MAX_TEX_UNITS] = std::array::from_fn(|unit| {
        let Some((binding, tex)) = bound_textures[unit] else {
            return TextureLod::Fixed(0.0);
        };
        if length == 0.0 || (tex.levels.len() == 1 && binding.min_filter == binding.mag_filter) {
            return TextureLod::Fixed(0.0);
        }
        let q = f64::from(a.tex_coords[unit][2]) * inv_w[0];
        let gradient = std::array::from_fn(|i| {
            let first = f64::from(a.tex_coords[unit][i]) * inv_w[0];
            let last = f64::from(b.tex_coords[unit][i]) * inv_w[1];
            (last - first) / length
        });
        TextureLod::new(tex, gradient, [0.0; 3], q)
    });
    for major in start.max(clip_start)..end.min(clip_end) {
        let t = ((major as f32 + 0.5 - major_a) / (major_b - major_a)).clamp(0.0, 1.0);
        let minor = (minor_a + minor_delta * t).floor() as i32;
        let (px, py) = if x_major {
            (major, minor)
        } else {
            (minor, major)
        };
        if !point_in_clip(px, py, target.clip, target.width, target.height) {
            continue;
        }
        let depth = (a.z + (b.z - a.z) * t).clamp(0.0, 1.0);
        let idx = py as usize * target.width as usize + px as usize;
        if state.depth_test {
            if let Some(ref depth_buf) = target.depth {
                if !state
                    .depth_func
                    .test_f32(depth, f32::from_bits(depth_buf[idx]))
                {
                    continue;
                }
            }
        }
        let ([wa, wb], inverse_w) = if perspective {
            perspective_weights([1.0 - t, t], inv_w)
        } else {
            ([1.0 - t, t], 1.0)
        };
        let mut frag = [
            wa * a.color[0] + wb * b.color[0],
            wa * a.color[1] + wb * b.color[1],
            wa * a.color[2] + wb * b.color[2],
            wa * a.color[3] + wb * b.color[3],
        ];
        for (unit, bound) in bound_textures.iter().enumerate() {
            if let Some((binding, tex)) = *bound {
                let coords = std::array::from_fn(|i| {
                    wa * a.tex_coords[unit][i] + wb * b.tex_coords[unit][i]
                });
                let uv = project_uv(coords);
                let texel = tex.sample(
                    uv[0],
                    uv[1],
                    binding,
                    lods[unit].at(uv, f64::from(coords[2]) * inverse_w),
                );
                frag = apply_tex_env(frag, texel, tex.format, binding.env_mode, binding.env_color);
            }
        }
        let eye_depth = wa * a.eye_depth + wb * b.eye_depth;
        commit_fragment(target, state, idx, depth, frag, eye_depth);
    }
}

/// Rasterizes a single clipped screen-space point.
pub(crate) fn rasterize_point(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    v: &ScreenVertex,
) {
    let px = v.x.floor() as i32;
    let py = v.y.floor() as i32;
    if !point_in_clip(px, py, target.clip, target.width, target.height) {
        return;
    }
    let depth = v.z.clamp(0.0, 1.0);
    let idx = py as usize * target.width as usize + px as usize;
    if state.depth_test {
        if let Some(ref depth_buf) = target.depth {
            if !state
                .depth_func
                .test_f32(depth, f32::from_bits(depth_buf[idx]))
            {
                return;
            }
        }
    }
    let mut frag = v.color;
    for (unit, bound) in bound_textures.iter().enumerate() {
        if let Some((unit_state, tex)) = *bound {
            let [su, sv] = project_uv(v.tex_coords[unit]);
            let texel = tex.sample(su, sv, unit_state, 0.0);
            frag = apply_tex_env(
                frag,
                texel,
                tex.format,
                unit_state.env_mode,
                unit_state.env_color,
            );
        }
    }
    commit_fragment(target, state, idx, depth, frag, v.eye_depth);
}

#[inline]
fn point_in_clip(px: i32, py: i32, clip: Rect, width: u32, height: u32) -> bool {
    let min_x = clip.origin.x.max(0);
    let min_y = clip.origin.y.max(0);
    let max_x = (i64::from(clip.origin.x) + i64::from(clip.width)).min(i64::from(width)) as i32;
    let max_y = (i64::from(clip.origin.y) + i64::from(clip.height)).min(i64::from(height)) as i32;
    px >= min_x && px < max_x && py >= min_y && py < max_y
}
