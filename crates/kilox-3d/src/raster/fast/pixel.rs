// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-point pixel arithmetic, depth testing, linear fog, and blending helpers for fast paths.

use crate::math::clamp01;

/// Simplified depth test mode supported by all three fast paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FastDepthTest {
    None,
    Less,
    Lequal,
}

/// Byte-alpha comparison supported by `AlphaBlendedTextured`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FastAlphaTest {
    None,
    Greater(u8),
    Gequal(u8),
    Notequal(u8),
}

/// Standard blend equations supported by fast paths 2 and 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FastBlend {
    None,
    Alpha,
    AlphaAdd,
    AdditiveOne,
}

/// Precomputed linear fog parameters with RGB color in 8.8 fixed-point (`[0, 255 * 256]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FastLinearFog {
    pub end: f32,
    pub inv_denom: f32,
    pub color_fp8: [u32; 3],
}

#[inline]
pub(super) fn div255_round(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

#[inline]
pub(super) fn mul_u8(a: u32, b: u32) -> u32 {
    div255_round(a * b)
}

#[inline]
pub(super) fn pack_argb(r: u32, g: u32, b: u32, a: u32) -> u32 {
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
pub(super) fn f32_to_u8(v: f32) -> u32 {
    (clamp01(v) * 255.0 + 0.5) as u32
}

#[inline]
pub(super) fn test_alpha(alpha: u32, mode: FastAlphaTest) -> bool {
    match mode {
        FastAlphaTest::None => true,
        FastAlphaTest::Greater(r) => alpha > u32::from(r),
        FastAlphaTest::Gequal(r) => alpha >= u32::from(r),
        FastAlphaTest::Notequal(r) => alpha != u32::from(r),
    }
}

#[inline]
pub(super) fn test_depth_px(
    depth: f32,
    depth_buf: Option<&[u32]>,
    idx: usize,
    mode: FastDepthTest,
) -> bool {
    match (mode, depth_buf) {
        (FastDepthTest::None, _) | (_, None) => true,
        (FastDepthTest::Less, Some(buf)) => depth < f32::from_bits(buf[idx]),
        (FastDepthTest::Lequal, Some(buf)) => depth <= f32::from_bits(buf[idx]),
    }
}

#[inline]
pub(super) fn test_depth_row(
    zs: [f32; 4],
    depth_buf: Option<&[u32]>,
    row_start: usize,
    mode: FastDepthTest,
) -> [bool; 4] {
    match (mode, depth_buf) {
        (FastDepthTest::None, _) | (_, None) => [true; 4],
        (FastDepthTest::Less, Some(buf)) => {
            let d = &buf[row_start..row_start + 4];
            [
                zs[0] < f32::from_bits(d[0]),
                zs[1] < f32::from_bits(d[1]),
                zs[2] < f32::from_bits(d[2]),
                zs[3] < f32::from_bits(d[3]),
            ]
        }
        (FastDepthTest::Lequal, Some(buf)) => {
            let d = &buf[row_start..row_start + 4];
            [
                zs[0] <= f32::from_bits(d[0]),
                zs[1] <= f32::from_bits(d[1]),
                zs[2] <= f32::from_bits(d[2]),
                zs[3] <= f32::from_bits(d[3]),
            ]
        }
    }
}

#[inline]
pub(super) fn apply_linear_fog_u8(rgb: [u32; 3], eye_depth: f32, fog: FastLinearFog) -> [u32; 3] {
    let dist = eye_depth.abs();
    let f = if fog.inv_denom == 0.0 {
        if dist >= fog.end {
            0.0
        } else {
            1.0
        }
    } else {
        ((fog.end - dist) * fog.inv_denom).clamp(0.0, 1.0)
    };
    let f1024 = ((f * 1024.0 + 0.5) as u32).min(1024);
    let inv1024 = 1024 - f1024;
    [
        ((rgb[0] << 8) * f1024 + fog.color_fp8[0] * inv1024 + (1 << 17)) >> 18,
        ((rgb[1] << 8) * f1024 + fog.color_fp8[1] * inv1024 + (1 << 17)) >> 18,
        ((rgb[2] << 8) * f1024 + fog.color_fp8[2] * inv1024 + (1 << 17)) >> 18,
    ]
}

#[inline]
pub(super) fn blend_argb(src: [u32; 4], dst_word: u32, mode: FastBlend) -> u32 {
    let [sr, sg, sb, sa] = src;
    match mode {
        FastBlend::None => pack_argb(sr, sg, sb, sa),
        FastBlend::Alpha => {
            if sa == 255 {
                return pack_argb(sr, sg, sb, 255);
            }
            if sa == 0 {
                return dst_word;
            }
            let inv = 255 - sa;
            let rb_dst = dst_word & 0x00ff_00ff;
            let ag_dst = (dst_word >> 8) & 0x00ff_00ff;
            let rb_src = (sr << 16) | sb;
            let ag_src = (sa << 16) | sg;
            let rb = rb_src * sa + rb_dst * inv + 0x0080_0080;
            let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
            let ag = ag_src * sa + ag_dst * inv + 0x0080_0080;
            let ag = ((ag + ((ag >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
            (ag << 8) | rb
        }
        FastBlend::AlphaAdd => {
            if sa == 0 {
                return dst_word;
            }
            let da = (dst_word >> 24) & 255;
            let dr = (dst_word >> 16) & 255;
            let dg = (dst_word >> 8) & 255;
            let db = dst_word & 255;
            pack_argb(
                (mul_u8(sr, sa) + dr).min(255),
                (mul_u8(sg, sa) + dg).min(255),
                (mul_u8(sb, sa) + db).min(255),
                (mul_u8(sa, sa) + da).min(255),
            )
        }
        FastBlend::AdditiveOne => {
            let da = (dst_word >> 24) & 255;
            let dr = (dst_word >> 16) & 255;
            let dg = (dst_word >> 8) & 255;
            let db = dst_word & 255;
            pack_argb(
                (sr + dr).min(255),
                (sg + dg).min(255),
                (sb + db).min(255),
                (sa + da).min(255),
            )
        }
    }
}
