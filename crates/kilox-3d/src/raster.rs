// SPDX-License-Identifier: GPL-3.0-only
//! Watertight half-space triangle, line, and point software rasterizer.

use crate::clip::ClipVertex;
use crate::math::clamp01;
use crate::texture::{apply_tex_env, CachedTexture};
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, FogMode, FogState, PipelineState3d, Rect, Viewport3d,
    MAX_TEX_UNITS,
};
use std::collections::BTreeMap;

/// Smallest resolvable polygon-offset unit (tuned to 16-bit J2ME depth precision).
const DEPTH_OFFSET_UNIT: f32 = 1.0 / 65_535.0;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScreenVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub inv_w: f64,
    pub eye_depth: f32,
    pub color: [f32; 4],
    pub tex_coords: [[f32; 3]; MAX_TEX_UNITS],
}

impl ScreenVertex {
    pub fn from_clip(v: &ClipVertex, viewport: &Viewport3d, use_back_color: bool) -> Self {
        let inv_w = f64::from(v.clip[3]).recip();
        let [ndc_x, ndc_y, ndc_z] = [v.clip[0], v.clip[1], v.clip[2]]
            .map(|coordinate| (f64::from(coordinate) * inv_w) as f32);
        let x = viewport.x as f32 + (ndc_x * 0.5 + 0.5) * viewport.width as f32;
        let y = viewport.y as f32 + (0.5 - ndc_y * 0.5) * viewport.height as f32;
        let z =
            viewport.min_depth + (ndc_z * 0.5 + 0.5) * (viewport.max_depth - viewport.min_depth);
        Self {
            x,
            y,
            z,
            inv_w,
            eye_depth: v.eye_depth,
            color: if use_back_color {
                v.back_color
            } else {
                v.color
            },
            tex_coords: v.tex_coords,
        }
    }
}

pub(crate) struct RasterTarget<'a> {
    pub width: u32,
    pub height: u32,
    pub color: &'a mut [u32],
    pub depth: Option<&'a mut [u32]>,
    pub clip: Rect,
}

#[inline]
pub(crate) fn edge_function(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

#[inline]
fn is_top_left(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    (by < ay) || (by == ay && bx > ax)
}

/// Rasterizes a screen-space triangle whose vertices `(v0, v1, v2)` have strictly
/// positive `edge_function(v0, v1, v2) > 0`.
pub(crate) fn rasterize_triangle(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    textures: &BTreeMap<kilox_host::TextureId, CachedTexture>,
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

    // Polygon offset computed once from triangle screen-space depth gradient.
    let depth_offset = if state.polygon_offset_factor != 0.0 || state.polygon_offset_units != 0.0 {
        let dz_dx = ((v2.y - v0.y) * (v1.z - v0.z) - (v1.y - v0.y) * (v2.z - v0.z)) * inv_area;
        let dz_dy = ((v1.x - v0.x) * (v2.z - v0.z) - (v2.x - v0.x) * (v1.z - v0.z)) * inv_area;
        let max_slope = dz_dx.abs().max(dz_dy.abs());
        state.polygon_offset_factor * max_slope + state.polygon_offset_units * DEPTH_OFFSET_UNIT
    } else {
        0.0
    };

    // Resolve bound textures once per triangle.
    let bound_textures: [Option<(&kilox_host::TextureUnitState, &CachedTexture)>; MAX_TEX_UNITS] =
        std::array::from_fn(|unit| {
            let unit_state = state.textures[unit].as_ref()?;
            let tex = textures
                .get(&unit_state.texture.id)
                .filter(|tex| tex.key == unit_state.texture)?;
            Some((unit_state, tex))
        });

    let perspective = state.perspective_correction;
    let verts = [v0, v1, v2];
    let projective = std::array::from_fn::<_, MAX_TEX_UNITS, _>(|unit| {
        verts.iter().any(|vertex| vertex.tex_coords[unit][2] != 1.0)
    });
    let inv_w = verts.map(|v| if perspective { v.inv_w } else { 1.0 });
    let dx = [v2.y - v0.y, v0.y - v1.y].map(|d| f64::from(d) * f64::from(inv_area));
    let dy = [v0.x - v2.x, v1.x - v0.x].map(|d| f64::from(d) * f64::from(inv_area));
    let lods: [TextureLod; MAX_TEX_UNITS] = std::array::from_fn(|unit| {
        let Some((_, texture)) = bound_textures[unit] else {
            return TextureLod::Fixed(0.0);
        };
        let [a, b, c] =
            std::array::from_fn(|i| verts[i].tex_coords[unit].map(|v| f64::from(v) * inv_w[i]));
        let gradient =
            |[k1, k2]: [f64; 2]| std::array::from_fn(|i| k1 * (b[i] - a[i]) + k2 * (c[i] - a[i]));
        TextureLod::new(texture, gradient(dx), gradient(dy), a[2])
    });

    let stride = target.width as usize;
    let start_x = min_x as f32 + 0.5;
    let start_y = min_y as f32 + 0.5;
    let dx0 = v1.y - v2.y;
    let dy0 = v2.x - v1.x;
    let dx1 = v2.y - v0.y;
    let dy1 = v0.x - v2.x;
    let dx2 = v0.y - v1.y;
    let dy2 = v1.x - v0.x;
    let mut e0_row = edge_function(v1.x, v1.y, v2.x, v2.y, start_x, start_y);
    let mut e1_row = edge_function(v2.x, v2.y, v0.x, v0.y, start_x, start_y);
    let mut e2_row = edge_function(v0.x, v0.y, v1.x, v1.y, start_x, start_y);

    for py in min_y..max_y {
        let row_offset = py as usize * stride;
        let mut e0 = e0_row;
        let mut e1 = e1_row;
        let mut e2 = e2_row;
        for px in min_x..max_x {
            let inside0 = if tl0 { e0 >= 0.0 } else { e0 > 0.0 };
            let inside1 = if tl1 { e1 >= 0.0 } else { e1 > 0.0 };
            let inside2 = if tl2 { e2 >= 0.0 } else { e2 > 0.0 };
            if inside0 && inside1 && inside2 {
                let b0 = e0 * inv_area;
                let b1 = e1 * inv_area;
                let b2 = e2 * inv_area;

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
                    let ([w0, w1, w2], inverse_w) = if perspective {
                        perspective_weights([b0, b1, b2], inv_w)
                    } else {
                        ([b0, b1, b2], 1.0)
                    };

                    let mut frag = [
                        w0 * v0.color[0] + w1 * v1.color[0] + w2 * v2.color[0],
                        w0 * v0.color[1] + w1 * v1.color[1] + w2 * v2.color[1],
                        w0 * v0.color[2] + w1 * v1.color[2] + w2 * v2.color[2],
                        w0 * v0.color[3] + w1 * v1.color[3] + w2 * v2.color[3],
                    ];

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

#[inline]
fn perspective_weights<const N: usize>(barycentric: [f32; N], inv_w: [f64; N]) -> ([f32; N], f64) {
    let weighted: [f64; N] = std::array::from_fn(|i| f64::from(barycentric[i]) * inv_w[i]);
    let sum = weighted.iter().sum::<f64>();
    let inverse = sum.recip();
    (weighted.map(|weight| (weight * inverse) as f32), sum)
}

#[inline]
fn project_uv([s, t, q]: [f32; 3]) -> [f32; 2] {
    // The API leaves division by zero undefined. Keep a finite sampling path.
    if q != 1.0 && q.is_finite() && q != 0.0 {
        [s / q, t / q]
    } else {
        [s, t]
    }
}

enum TextureLod {
    Fixed(f32),
    Projective {
        dx: [f64; 3],
        dy: [f64; 3],
        extent: [f64; 2],
    },
}

impl TextureLod {
    fn new(texture: &CachedTexture, dx: [f64; 3], dy: [f64; 3], q: f64) -> Self {
        let base = &texture.levels[0];
        let lod = Self::Projective {
            dx,
            dy,
            extent: [f64::from(base.width), f64::from(base.height)],
        };
        if dx[2] == 0.0 && dy[2] == 0.0 {
            Self::Fixed(lod.at([0.0; 2], q))
        } else {
            lod
        }
    }

    #[inline]
    fn at(&self, uv: [f32; 2], q: f64) -> f32 {
        match *self {
            Self::Fixed(lod) => lod,
            Self::Projective { dx, dy, extent } if q != 0.0 && q.is_finite() => {
                // The quotient rule gives d(S/Q) = (dS - (S/Q)*dQ)/Q.
                let magnitude = |[ds, dt, dq]: [f64; 3]| {
                    let du = (ds - f64::from(uv[0]) * dq) * extent[0] / q;
                    let dv = (dt - f64::from(uv[1]) * dq) * extent[1] / q;
                    du * du + dv * dv
                };
                (0.5 * magnitude(dx).max(magnitude(dy)).log2()) as f32
            }
            _ => 0.0,
        }
    }
}

/// Rasterizes a clipped screen-space line using half-open major-axis coverage.
pub(crate) fn rasterize_line(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    textures: &BTreeMap<kilox_host::TextureId, CachedTexture>,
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
    let unit_textures: [Option<_>; MAX_TEX_UNITS] = std::array::from_fn(|unit| {
        let binding = state.textures[unit].as_ref()?;
        let tex = textures
            .get(&binding.texture.id)
            .filter(|t| t.key == binding.texture)?;
        let length = f64::from(dx).hypot(f64::from(dy));
        let q = f64::from(a.tex_coords[unit][2]) * inv_w[0];
        let lod = if length == 0.0 {
            TextureLod::Fixed(0.0)
        } else {
            let gradient = std::array::from_fn(|i| {
                let first = f64::from(a.tex_coords[unit][i]) * inv_w[0];
                let last = f64::from(b.tex_coords[unit][i]) * inv_w[1];
                (last - first) / length
            });
            TextureLod::new(tex, gradient, [0.0; 3], q)
        };
        Some((binding, tex, lod))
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
        for (unit, info) in unit_textures.iter().enumerate() {
            if let Some((binding, tex, lod)) = info {
                let coords = std::array::from_fn(|i| {
                    wa * a.tex_coords[unit][i] + wb * b.tex_coords[unit][i]
                });
                let uv = project_uv(coords);
                let texel = tex.sample(
                    uv[0],
                    uv[1],
                    binding,
                    lod.at(uv, f64::from(coords[2]) * inverse_w),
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
    textures: &BTreeMap<kilox_host::TextureId, CachedTexture>,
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
    for unit in 0..MAX_TEX_UNITS {
        if let Some(ref unit_state) = state.textures[unit] {
            if let Some(tex) = textures
                .get(&unit_state.texture.id)
                .filter(|tex| tex.key == unit_state.texture)
            {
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

/// Applies fog, alpha test, depth write, blending, and color write mask for one fragment.
#[inline]
fn commit_fragment(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    idx: usize,
    depth: f32,
    mut frag: [f32; 4],
    eye_depth: f32,
) {
    if let Some(fog) = state.fog {
        frag = apply_fog(frag, eye_depth, fog);
    }

    if let Some((func, reference)) = state.alpha_test {
        // The reference and fragment alpha use the same RGBA8 quantization.
        if !func.test_f32(
            (clamp01(frag[3]) * 255.0).round(),
            (clamp01(reference) * 255.0).round(),
        ) {
            return;
        }
    }

    if state.depth_write {
        if let Some(ref mut depth_buf) = target.depth {
            depth_buf[idx] = depth.to_bits();
        }
    }

    let mask = state.color_write_mask;
    if !(mask[0] || mask[1] || mask[2] || mask[3]) {
        return;
    }

    let dst_word = target.color[idx];
    let dst = argb_u32_to_rgba_f32(dst_word);
    let out = match state.blend {
        Some(blend) => apply_blend(frag, dst, blend),
        None => [
            clamp01(frag[0]),
            clamp01(frag[1]),
            clamp01(frag[2]),
            clamp01(frag[3]),
        ],
    };

    let final_rgba = [
        if mask[0] { out[0] } else { dst[0] },
        if mask[1] { out[1] } else { dst[1] },
        if mask[2] { out[2] } else { dst[2] },
        if mask[3] { out[3] } else { dst[3] },
    ];
    target.color[idx] = rgba_f32_to_argb_u32(final_rgba);
}

#[inline]
fn apply_fog(frag: [f32; 4], eye_depth: f32, fog: FogState) -> [f32; 4] {
    let dist = eye_depth.abs();
    let f = match fog.mode {
        FogMode::Linear { start, end } => {
            let denom = end - start;
            if denom == 0.0 {
                if dist >= end {
                    0.0
                } else {
                    1.0
                }
            } else {
                ((end - dist) / denom).clamp(0.0, 1.0)
            }
        }
        FogMode::Exp { density } => (-(density.max(0.0) * dist)).exp().clamp(0.0, 1.0),
        FogMode::Exp2 { density } => {
            let scaled = density.max(0.0) * dist;
            (-(scaled * scaled)).exp().clamp(0.0, 1.0)
        }
        _ => 1.0,
    };
    let inv = 1.0 - f;
    [
        frag[0] * f + fog.color[0] * inv,
        frag[1] * f + fog.color[1] * inv,
        frag[2] * f + fog.color[2] * inv,
        frag[3],
    ]
}

#[inline]
fn blend_factor_rgb(factor: BlendFactor, src: [f32; 4], dst: [f32; 4]) -> [f32; 3] {
    match factor {
        BlendFactor::Zero => [0.0, 0.0, 0.0],
        BlendFactor::One => [1.0, 1.0, 1.0],
        BlendFactor::SrcColor => [src[0], src[1], src[2]],
        BlendFactor::OneMinusSrcColor => [1.0 - src[0], 1.0 - src[1], 1.0 - src[2]],
        BlendFactor::DstColor => [dst[0], dst[1], dst[2]],
        BlendFactor::OneMinusDstColor => [1.0 - dst[0], 1.0 - dst[1], 1.0 - dst[2]],
        BlendFactor::SrcAlpha => [src[3], src[3], src[3]],
        BlendFactor::SrcAlphaSaturate => [src[3].min(1.0 - dst[3]); 3],
        BlendFactor::OneMinusSrcAlpha => [1.0 - src[3], 1.0 - src[3], 1.0 - src[3]],
        BlendFactor::DstAlpha => [dst[3], dst[3], dst[3]],
        BlendFactor::OneMinusDstAlpha => [1.0 - dst[3], 1.0 - dst[3], 1.0 - dst[3]],
    }
}

#[inline]
fn blend_factor_alpha(factor: BlendFactor, src: [f32; 4], dst: [f32; 4]) -> f32 {
    match factor {
        BlendFactor::Zero => 0.0,
        BlendFactor::One | BlendFactor::SrcAlphaSaturate => 1.0,
        BlendFactor::SrcColor | BlendFactor::SrcAlpha => src[3],
        BlendFactor::OneMinusSrcColor | BlendFactor::OneMinusSrcAlpha => 1.0 - src[3],
        BlendFactor::DstColor | BlendFactor::DstAlpha => dst[3],
        BlendFactor::OneMinusDstColor | BlendFactor::OneMinusDstAlpha => 1.0 - dst[3],
    }
}

#[inline]
fn apply_blend(src: [f32; 4], dst: [f32; 4], blend: BlendFunc) -> [f32; 4] {
    let s = [
        clamp01(src[0]),
        clamp01(src[1]),
        clamp01(src[2]),
        clamp01(src[3]),
    ];
    let sf_rgb = blend_factor_rgb(blend.src_rgb, s, dst);
    let df_rgb = blend_factor_rgb(blend.dst_rgb, s, dst);
    let sf_a = blend_factor_alpha(blend.src_alpha, s, dst);
    let df_a = blend_factor_alpha(blend.dst_alpha, s, dst);

    let combine = |sv: f32, sf: f32, dv: f32, df: f32| -> f32 {
        let raw = match blend.equation {
            BlendEquation::Add => sv * sf + dv * df,
            BlendEquation::Subtract => sv * sf - dv * df,
            BlendEquation::ReverseSubtract => dv * df - sv * sf,
        };
        clamp01(raw)
    };

    [
        combine(s[0], sf_rgb[0], dst[0], df_rgb[0]),
        combine(s[1], sf_rgb[1], dst[1], df_rgb[1]),
        combine(s[2], sf_rgb[2], dst[2], df_rgb[2]),
        combine(s[3], sf_a, dst[3], df_a),
    ]
}

#[inline]
fn argb_u32_to_rgba_f32(word: u32) -> [f32; 4] {
    const INV_255: f32 = 1.0 / 255.0;
    [
        ((word >> 16) & 255) as f32 * INV_255,
        ((word >> 8) & 255) as f32 * INV_255,
        (word & 255) as f32 * INV_255,
        ((word >> 24) & 255) as f32 * INV_255,
    ]
}

#[inline]
fn rgba_f32_to_argb_u32(rgba: [f32; 4]) -> u32 {
    let r = (clamp01(rgba[0]) * 255.0 + 0.5) as u32;
    let g = (clamp01(rgba[1]) * 255.0 + 0.5) as u32;
    let b = (clamp01(rgba[2]) * 255.0 + 0.5) as u32;
    let a = (clamp01(rgba[3]) * 255.0 + 0.5) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}
