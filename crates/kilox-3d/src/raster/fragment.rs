// SPDX-License-Identifier: GPL-3.0-only
//! Fragment post-processing: fog, alpha test, depth write, blending, and color conversion.

use super::RasterTarget;
use crate::math::clamp01;
use kilox_host::{BlendEquation, BlendFactor, BlendFunc, FogMode, FogState, PipelineState3d};

/// Applies fog, alpha test, depth write, blending, and color write mask for one fragment.
#[inline]
pub(super) fn commit_fragment(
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

    if state.blend.is_none() && mask == [true; 4] {
        target.color[idx] = rgba_f32_to_argb_u32(frag);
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
