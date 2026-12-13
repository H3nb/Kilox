// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-point power-of-two texture sampling and TexEnv modulation for fast paths 1 & 2.

use super::{f32_to_u8, mul_u8, TexColorMode};
use crate::math::clamp01;
use crate::raster::perspective_lod;
use crate::raster::triangle::{TexLodMode, TriangleSetup};
use crate::texture::{linear_axis_pot, texel_index_pot, CachedTexture, MipLevel};
use kilox_host::{FilterMode, TextureUnitState, WrapMode, MAX_TEX_UNITS};

/// Pre-validated power-of-two mip level view for zero-Option per-pixel sampling.
#[derive(Clone, Copy)]
pub(super) struct PotLevel<'a> {
    pub rgba: &'a [[u8; 4]],
    pub width: u32,
    pub height: u32,
    pub mask_x: usize,
    pub mask_y: usize,
}

impl<'a> PotLevel<'a> {
    #[inline]
    pub(super) fn from_mip(level: &'a MipLevel) -> Self {
        let (mask_x, mask_y) = level
            .pow2_mask
            .unwrap_or((level.width as usize - 1, level.height as usize - 1));
        Self {
            rgba: &level.rgba,
            width: level.width,
            height: level.height,
            mask_x,
            mask_y,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum TileMip<'a> {
    Single(PotLevel<'a>, bool),
    Trilinear(PotLevel<'a>, PotLevel<'a>, bool, u32),
}

#[inline]
pub(super) fn resolve_tile_mip<'a>(
    tex: &'a CachedTexture,
    unit: &TextureUnitState,
    lod: f32,
) -> TileMip<'a> {
    let mag_threshold = if unit.mag_filter == FilterMode::Linear
        && matches!(
            unit.min_filter,
            FilterMode::NearestMipmapNearest | FilterMode::NearestMipmapLinear
        ) {
        0.5
    } else {
        0.0
    };
    if lod <= mag_threshold || lod.is_nan() {
        return TileMip::Single(
            PotLevel::from_mip(&tex.levels[0]),
            unit.mag_filter == FilterMode::Linear,
        );
    }
    let max_idx = tex.levels.len() - 1;
    let lod = lod.min(max_idx as f32);
    match unit.min_filter {
        FilterMode::Nearest => TileMip::Single(PotLevel::from_mip(&tex.levels[0]), false),
        FilterMode::Linear => TileMip::Single(PotLevel::from_mip(&tex.levels[0]), true),
        FilterMode::NearestMipmapNearest => {
            let idx = ((lod - 0.5).ceil() as usize).min(max_idx);
            TileMip::Single(PotLevel::from_mip(&tex.levels[idx]), false)
        }
        FilterMode::LinearMipmapNearest => {
            let idx = ((lod - 0.5).ceil() as usize).min(max_idx);
            TileMip::Single(PotLevel::from_mip(&tex.levels[idx]), true)
        }
        FilterMode::NearestMipmapLinear | FilterMode::LinearMipmapLinear => {
            let linear = unit.min_filter == FilterMode::LinearMipmapLinear;
            let low = (lod as usize).min(max_idx);
            let frac = lod.fract();
            if frac == 0.0 || low >= max_idx {
                TileMip::Single(PotLevel::from_mip(&tex.levels[low]), linear)
            } else {
                let frac256 = ((frac * 256.0 + 0.5) as u32).min(256);
                TileMip::Trilinear(
                    PotLevel::from_mip(&tex.levels[low]),
                    PotLevel::from_mip(&tex.levels[low + 1]),
                    linear,
                    frac256,
                )
            }
        }
    }
}

#[inline]
fn sample_nearest_pot(
    level: PotLevel<'_>,
    u: f32,
    v: f32,
    wrap_s: WrapMode,
    wrap_t: WrapMode,
) -> [u8; 4] {
    let x = texel_index_pot(u, level.width, level.mask_x, wrap_s);
    let y = texel_index_pot(v, level.height, level.mask_y, wrap_t);
    level.rgba[y * level.width as usize + x]
}

#[inline]
fn sample_linear_pot(
    level: PotLevel<'_>,
    u: f32,
    v: f32,
    wrap_s: WrapMode,
    wrap_t: WrapMode,
) -> [u8; 4] {
    let (x0, x1, frac_x) = linear_axis_pot(u, level.width, level.mask_x, wrap_s);
    let (y0, y1, frac_y) = linear_axis_pot(v, level.height, level.mask_y, wrap_t);
    let fx = ((frac_x * 2048.0 + 0.5) as u32).min(2048);
    let fy = ((frac_y * 2048.0 + 0.5) as u32).min(2048);
    let ifx = 2048 - fx;
    let ify = 2048 - fy;
    let w00 = ifx * ify;
    let w10 = fx * ify;
    let w01 = ifx * fy;
    let w11 = fx * fy;
    let stride = level.width as usize;
    let p00 = level.rgba[y0 * stride + x0];
    let p10 = level.rgba[y0 * stride + x1];
    let p01 = level.rgba[y1 * stride + x0];
    let p11 = level.rgba[y1 * stride + x1];
    let lerp = |c: usize| -> u8 {
        ((u32::from(p00[c]) * w00
            + u32::from(p10[c]) * w10
            + u32::from(p01[c]) * w01
            + u32::from(p11[c]) * w11
            + (1 << 21))
            >> 22) as u8
    };
    [lerp(0), lerp(1), lerp(2), lerp(3)]
}

#[inline]
pub(super) fn sample_tile_mip(
    mip: TileMip<'_>,
    u: f32,
    v: f32,
    wrap_s: WrapMode,
    wrap_t: WrapMode,
) -> [u8; 4] {
    match mip {
        TileMip::Single(level, false) => sample_nearest_pot(level, u, v, wrap_s, wrap_t),
        TileMip::Single(level, true) => sample_linear_pot(level, u, v, wrap_s, wrap_t),
        TileMip::Trilinear(low, high, linear, frac256) => {
            let a = if linear {
                sample_linear_pot(low, u, v, wrap_s, wrap_t)
            } else {
                sample_nearest_pot(low, u, v, wrap_s, wrap_t)
            };
            let b = if linear {
                sample_linear_pot(high, u, v, wrap_s, wrap_t)
            } else {
                sample_nearest_pot(high, u, v, wrap_s, wrap_t)
            };
            let inv = 256 - frac256;
            [
                ((u32::from(a[0]) * inv + u32::from(b[0]) * frac256 + 128) >> 8) as u8,
                ((u32::from(a[1]) * inv + u32::from(b[1]) * frac256 + 128) >> 8) as u8,
                ((u32::from(a[2]) * inv + u32::from(b[2]) * frac256 + 128) >> 8) as u8,
                ((u32::from(a[3]) * inv + u32::from(b[3]) * frac256 + 128) >> 8) as u8,
            ]
        }
    }
}

#[inline]
pub(super) fn combine_tex_color(
    texel: [u8; 4],
    mode: TexColorMode,
    row_c: [f32; 4],
    c_dx: [f32; 4],
    fx: f32,
    w: f32,
) -> [u32; 4] {
    let [tr, tg, tb, ta] = [
        u32::from(texel[0]),
        u32::from(texel[1]),
        u32::from(texel[2]),
        u32::from(texel[3]),
    ];
    match mode {
        TexColorMode::RawTexel => [tr, tg, tb, ta],
        TexColorMode::RawRgbConstA(a) => [tr, tg, tb, u32::from(a)],
        TexColorMode::RawRgbVaryA => [tr, tg, tb, f32_to_u8((row_c[3] + c_dx[3] * fx) * w)],
        TexColorMode::ModulateConst {
            color,
            preserve_alpha,
        } => {
            let ca = u32::from(color[3]);
            [
                mul_u8(u32::from(color[0]), tr),
                mul_u8(u32::from(color[1]), tg),
                mul_u8(u32::from(color[2]), tb),
                if preserve_alpha { ca } else { mul_u8(ca, ta) },
            ]
        }
        TexColorMode::ModulateVary { preserve_alpha } => {
            let vr_q16 = (clamp01((row_c[0] + c_dx[0] * fx) * w) * 65_536.0 + 0.5) as u32;
            let vg_q16 = (clamp01((row_c[1] + c_dx[1] * fx) * w) * 65_536.0 + 0.5) as u32;
            let vb_q16 = (clamp01((row_c[2] + c_dx[2] * fx) * w) * 65_536.0 + 0.5) as u32;
            let va_f = clamp01((row_c[3] + c_dx[3] * fx) * w);
            let a = if preserve_alpha {
                (va_f * 255.0).round() as u32
            } else {
                // Single-round varying alpha so alpha-test thresholds match the float reference.
                (va_f * f32::from(texel[3])).round() as u32
            };
            [
                (vr_q16 * tr + 32_768) >> 16,
                (vg_q16 * tg + 32_768) >> 16,
                (vb_q16 * tb + 32_768) >> 16,
                a,
            ]
        }
    }
}

#[inline]
pub(super) fn resolve_pixel_lod(
    tri: &TriangleSetup<'_>,
    unit: usize,
    u: f32,
    v: f32,
    w: f32,
    tile_lods: Option<&[Option<f32>; MAX_TEX_UNITS]>,
) -> f32 {
    let tp = &tri.tex[unit];
    match tp.lod_mode {
        TexLodMode::Fixed(lod) => lod,
        TexLodMode::PerTile { extent } => tile_lods
            .and_then(|lods| lods[unit])
            .unwrap_or_else(|| perspective_lod(u, v, w, tp.s, tp.t, tri.inv_w, extent)),
        TexLodMode::Projective(_) => 0.0,
    }
}
