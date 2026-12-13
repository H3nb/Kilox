// SPDX-License-Identifier: GPL-3.0-only
//! Focused fixed-point/integer fast paths for common J2ME 3D triangle states.
//!
//! State is classified once per triangle without combinatorial const-generic bloat:
//! - Fast Path 1: `OpaqueTextured` (1 non-projective PoT texture, Modulate/Replace, no blend/alpha-test/fog)
//! - Fast Path 2: `AlphaBlendedTextured` (same 1-tex guards + byte alpha-test, standard Alpha/Additive blend, optional Linear fog)
//! - Fast Path 3: `UntexturedGouraud` (0 textures, flat/Gouraud colors, optional Linear fog and SrcAlpha blend)
//!
//! All rare states fall back cleanly to S3b's generic reference rasterizer.

mod gouraud;
mod pixel;
mod sample;
mod textured;

use self::gouraud::UntexturedGouraudKernel;
use self::pixel::{
    apply_linear_fog_u8, blend_argb, f32_to_u8, mul_u8, pack_argb, test_alpha, test_depth_px,
    test_depth_row, FastAlphaTest, FastBlend, FastDepthTest, FastLinearFog,
};
use self::textured::{AlphaBlendedTexturedKernel, OpaqueTexturedKernel};
use super::tile::rasterize_tiled_with;
use super::triangle::{rasterize_small_scanline_with, TriangleSetup, SMALL_BBOX_AREA_THRESHOLD};
use super::RasterTarget;
use crate::math::clamp01;
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, FogMode, FogState, TexEnvMode,
    TextureFormat3d,
};

/// Per-triangle vertex-color modulation strategy for 1-texture fast paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TexColorMode {
    RawTexel,
    RawRgbConstA(u8),
    RawRgbVaryA,
    ModulateConst {
        color: [u8; 4],
        preserve_alpha: bool,
    },
    ModulateVary {
        preserve_alpha: bool,
    },
}

impl TexColorMode {
    #[inline]
    fn needs_vary_rgb(self) -> bool {
        matches!(self, Self::ModulateVary { .. })
    }

    #[inline]
    fn needs_vary_alpha(self) -> bool {
        matches!(self, Self::RawRgbVaryA | Self::ModulateVary { .. })
    }
}

fn classify_depth(tri: &TriangleSetup<'_>, has_depth: bool) -> Option<FastDepthTest> {
    if !tri.state.depth_test || !has_depth {
        return Some(FastDepthTest::None);
    }
    match tri.state.depth_func {
        CompareFunc::Always => Some(FastDepthTest::None),
        CompareFunc::Less => Some(FastDepthTest::Less),
        CompareFunc::Lequal => Some(FastDepthTest::Lequal),
        _ => None,
    }
}

fn classify_fog(fog: Option<FogState>) -> Option<Option<FastLinearFog>> {
    let Some(fog) = fog else {
        return Some(None);
    };
    let FogMode::Linear { start, end } = fog.mode else {
        return None;
    };
    if !start.is_finite()
        || !end.is_finite()
        || !fog.color[0..3].iter().all(|c| (0.0..=1.0).contains(c))
    {
        return None;
    }
    let denom = end - start;
    let inv_denom = if denom == 0.0 { 0.0 } else { 1.0 / denom };
    if !inv_denom.is_finite() {
        return None;
    }
    Some(Some(FastLinearFog {
        end,
        inv_denom,
        color_fp8: [
            (fog.color[0] * (255.0 * 256.0) + 0.5) as u32,
            (fog.color[1] * (255.0 * 256.0) + 0.5) as u32,
            (fog.color[2] * (255.0 * 256.0) + 0.5) as u32,
        ],
    }))
}

fn classify_alpha_test(alpha_test: Option<(CompareFunc, f32)>) -> Option<FastAlphaTest> {
    let Some((func, reference)) = alpha_test else {
        return Some(FastAlphaTest::None);
    };
    let ref_u8 = (clamp01(reference) * 255.0).round() as u8;
    match func {
        CompareFunc::Greater => Some(FastAlphaTest::Greater(ref_u8)),
        CompareFunc::Gequal => Some(FastAlphaTest::Gequal(ref_u8)),
        CompareFunc::Notequal => Some(FastAlphaTest::Notequal(ref_u8)),
        _ => None,
    }
}

fn classify_blend(blend: Option<BlendFunc>, allow_additive: bool) -> Option<FastBlend> {
    const ADDITIVE_ONE: BlendFunc =
        BlendFunc::simple(BlendFactor::One, BlendFactor::One, BlendEquation::Add);
    match blend {
        None => Some(FastBlend::None),
        Some(b) if b == BlendFunc::ALPHA => Some(FastBlend::Alpha),
        Some(b) if allow_additive && b == BlendFunc::ALPHA_ADD => Some(FastBlend::AlphaAdd),
        Some(b) if allow_additive && b == ADDITIVE_ONE => Some(FastBlend::AdditiveOne),
        _ => None,
    }
}

fn classify_tex_color_mode(
    env_mode: TexEnvMode,
    format: TextureFormat3d,
    const_color: Option<[u8; 4]>,
) -> Option<TexColorMode> {
    let preserve_alpha = matches!(format, TextureFormat3d::Rgb24 | TextureFormat3d::Luminance8);
    match env_mode {
        TexEnvMode::Replace => Some(if !preserve_alpha {
            TexColorMode::RawTexel
        } else if let Some(c) = const_color {
            if c[3] == 255 {
                TexColorMode::RawTexel
            } else {
                TexColorMode::RawRgbConstA(c[3])
            }
        } else {
            TexColorMode::RawRgbVaryA
        }),
        TexEnvMode::Modulate => Some(if let Some(c) = const_color {
            if c == [255, 255, 255, 255] {
                TexColorMode::RawTexel
            } else {
                TexColorMode::ModulateConst {
                    color: c,
                    preserve_alpha,
                }
            }
        } else {
            TexColorMode::ModulateVary { preserve_alpha }
        }),
        _ => None,
    }
}

#[inline]
fn dispatch_kernel<K: super::tile::TileKernel>(
    kernel: &K,
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
    bbox_area: i64,
) {
    if bbox_area <= SMALL_BBOX_AREA_THRESHOLD {
        rasterize_small_scanline_with(kernel, target, tri);
    } else {
        rasterize_tiled_with(kernel, target, tri);
    }
}

/// Classifies `tri` once and dispatches to one of the 3 integer fast paths if eligible.
/// Returns `true` if rasterized via a fast path, `false` to fall back to the generic path.
pub(super) fn rasterize_fast(
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
    bbox_area: i64,
) -> bool {
    let state = tri.state;
    if state.color_write_mask != [true; 4] {
        return false;
    }
    let has_depth = target.depth.is_some();
    let (Some(depth_test), Some(fog)) = (classify_depth(tri, has_depth), classify_fog(state.fog))
    else {
        return false;
    };
    let depth_write = state.depth_write && has_depth;

    if tri.active_tex_mask == 0 {
        let Some(blend) = state
            .alpha_test
            .is_none()
            .then(|| classify_blend(state.blend, false))
            .flatten()
        else {
            return false;
        };
        let kernel = UntexturedGouraudKernel {
            depth_test,
            depth_write,
            blend,
            fog,
        };
        dispatch_kernel(&kernel, target, tri, bbox_area);
        return true;
    }

    if tri.active_tex_mask.count_ones() != 1 {
        return false;
    }
    let unit = tri.active_tex_mask.trailing_zeros() as usize;
    let Some((unit_state, tex)) = tri.bound_textures[unit] else {
        return false;
    };
    let supported_fmt = matches!(
        tex.format,
        TextureFormat3d::Rgb24
            | TextureFormat3d::Rgba32
            | TextureFormat3d::Argb32
            | TextureFormat3d::Luminance8
    );
    if tri.tex[unit].projective
        || !supported_fmt
        || !tex.levels.iter().all(|l| l.pow2_mask.is_some())
    {
        return false;
    }
    let Some(color_mode) =
        classify_tex_color_mode(unit_state.env_mode, tex.format, tri.const_color)
    else {
        return false;
    };

    if state.blend.is_none() && state.alpha_test.is_none() && fog.is_none() {
        let kernel = OpaqueTexturedKernel {
            unit,
            unit_state,
            tex,
            depth_test,
            depth_write,
            color_mode,
        };
        dispatch_kernel(&kernel, target, tri, bbox_area);
        return true;
    }

    let (Some(alpha_test), Some(blend)) = (
        classify_alpha_test(state.alpha_test),
        classify_blend(state.blend, true),
    ) else {
        return false;
    };
    let kernel = AlphaBlendedTexturedKernel {
        unit,
        unit_state,
        tex,
        depth_test,
        depth_write,
        color_mode,
        alpha_test,
        blend,
        fog,
    };
    dispatch_kernel(&kernel, target, tri, bbox_area);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_u8_matches_exact_rounded_div255_for_all_byte_pairs() {
        for a in 0..=255u32 {
            for b in 0..=255u32 {
                let exact = ((a * b) as f64 / 255.0).round() as u32;
                assert_eq!(mul_u8(a, b), exact, "mismatch for ({a}, {b})");
            }
        }
    }

    #[test]
    fn classifiers_accept_fast_states_and_reject_rare_states() {
        assert_eq!(classify_blend(None, false), Some(FastBlend::None));
        assert_eq!(
            classify_blend(Some(BlendFunc::ALPHA), false),
            Some(FastBlend::Alpha)
        );
        assert_eq!(classify_blend(Some(BlendFunc::ALPHA_ADD), false), None);
        assert_eq!(
            classify_blend(Some(BlendFunc::ALPHA_ADD), true),
            Some(FastBlend::AlphaAdd)
        );
        assert_eq!(classify_blend(Some(BlendFunc::MODULATE), true), None);
        assert_eq!(
            classify_alpha_test(Some((CompareFunc::Greater, 0.5))),
            Some(FastAlphaTest::Greater(128))
        );
        assert_eq!(classify_alpha_test(Some((CompareFunc::Less, 0.5))), None);
        assert!(classify_fog(Some(FogState {
            mode: FogMode::Linear {
                start: 1.0,
                end: 10.0,
            },
            color: [0.2, 0.4, 0.6, 1.0],
        }))
        .is_some());
        assert!(classify_fog(Some(FogState {
            mode: FogMode::Exp { density: 0.2 },
            color: [0.2, 0.4, 0.6, 1.0],
        }))
        .is_none());
        assert_eq!(
            classify_tex_color_mode(
                TexEnvMode::Modulate,
                TextureFormat3d::Rgb24,
                Some([255, 255, 255, 255]),
            ),
            Some(TexColorMode::RawTexel)
        );
        assert_eq!(
            classify_tex_color_mode(TexEnvMode::Decal, TextureFormat3d::Rgba32, None),
            None
        );
    }
}
