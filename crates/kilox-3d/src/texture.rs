// SPDX-License-Identifier: GPL-3.0-only
//! Cached 3D textures, mipmap generation, texcoord generation, and fixed-function texenv combine.

use crate::math::{clamp01, mat4_mul_vec4, vec3_normalize};
use kilox_host::{
    FilterMode, RenderError3d, TexEnvMode, TextureFormat3d, TextureKey, TextureUnitState,
    TextureUpload, WrapMode, MAX_PIXELS,
};

#[derive(Debug, Clone)]
pub(crate) struct MipLevel {
    pub width: u32,
    pub height: u32,
    /// `(width - 1, height - 1)` when both dimensions are powers of two.
    pub pow2_mask: Option<(usize, usize)>,
    /// Row-major packed `[R, G, B, A]` pixels.
    pub rgba: Vec<[u8; 4]>,
}

#[inline]
fn pow2_mask(width: u32, height: u32) -> Option<(usize, usize)> {
    if width.is_power_of_two() && height.is_power_of_two() {
        Some((width as usize - 1, height as usize - 1))
    } else {
        None
    }
}

/// Decoded, cache-owned texture stored inside `SoftwareRenderer3d`.
#[derive(Debug, Clone)]
pub(crate) struct CachedTexture {
    pub key: TextureKey,
    pub format: TextureFormat3d,
    pub levels: Vec<MipLevel>,
}

impl MipLevel {
    pub fn from_upload(upload: &TextureUpload<'_>) -> Result<Self, RenderError3d> {
        Self::from_components(
            upload.width,
            upload.height,
            upload.format,
            upload.pixels,
            |b| b,
        )
    }

    pub fn from_components<T: Copy>(
        width: u32,
        height: u32,
        format: TextureFormat3d,
        pixels: &[T],
        byte: impl Fn(T) -> u8,
    ) -> Result<Self, RenderError3d> {
        let count = u64::from(width) * u64::from(height);
        if count == 0 || count > MAX_PIXELS as u64 {
            return Err(RenderError3d::InvalidTexture);
        }
        let pixel_count = count as usize;
        let bpp = format.bytes_per_pixel();
        if pixels.len() != pixel_count * bpp {
            return Err(RenderError3d::InvalidTexture);
        }
        let src = pixels;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(pixel_count)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        match format {
            TextureFormat3d::Alpha8 => {
                for &a in src {
                    rgba.push([255, 255, 255, byte(a)]);
                }
            }
            TextureFormat3d::Luminance8 => {
                for &l in src {
                    let l = byte(l);
                    rgba.push([l, l, l, 255]);
                }
            }
            TextureFormat3d::LuminanceAlpha16 => {
                for &[l, a] in src.as_chunks::<2>().0 {
                    let l = byte(l);
                    rgba.push([l, l, l, byte(a)]);
                }
            }
            TextureFormat3d::Rgb24 => {
                for &[r, g, b] in src.as_chunks::<3>().0 {
                    rgba.push([byte(r), byte(g), byte(b), 255]);
                }
            }
            TextureFormat3d::Rgba32 => {
                for &[r, g, b, a] in src.as_chunks::<4>().0 {
                    rgba.push([byte(r), byte(g), byte(b), byte(a)]);
                }
            }
            TextureFormat3d::Argb32 => {
                for &[a, r, g, b] in src.as_chunks::<4>().0 {
                    rgba.push([byte(r), byte(g), byte(b), byte(a)]);
                }
            }
            _ => return Err(RenderError3d::InvalidTexture),
        }

        Ok(Self {
            width,
            height,
            pow2_mask: pow2_mask(width, height),
            rgba,
        })
    }
}

impl CachedTexture {
    /// Decodes a bounded RGBA8 texture with an optional generated mip chain.
    pub fn from_upload(upload: &TextureUpload<'_>) -> Result<Self, RenderError3d> {
        let mut levels = Vec::new();
        levels
            .try_reserve(1)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        levels.push(MipLevel::from_upload(upload)?);
        if upload.generate_mipmaps {
            build_mip_chain(&mut levels)?;
        }

        Ok(Self {
            key: upload.key,
            format: upload.format,
            levels,
        })
    }

    /// Samples the texture at normalized coordinates `(u, v)` using wrap and filter state.
    pub fn sample(&self, u: f32, v: f32, unit: &TextureUnitState, lod: f32) -> [f32; 4] {
        let sample = |level: usize, linear: bool| {
            if linear {
                sample_linear(&self.levels[level], u, v, unit.wrap_s, unit.wrap_t)
            } else {
                sample_nearest(&self.levels[level], u, v, unit.wrap_s, unit.wrap_t)
            }
        };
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
            return sample(0, unit.mag_filter == FilterMode::Linear);
        }
        let lod = lod.min((self.levels.len() - 1) as f32);
        match unit.min_filter {
            FilterMode::Nearest => sample(0, false),
            FilterMode::Linear => sample(0, true),
            // ES 1.1 equation 3.19 selects the lower level at an exact tie.
            FilterMode::NearestMipmapNearest => sample((lod - 0.5).ceil() as usize, false),
            FilterMode::LinearMipmapNearest => sample((lod - 0.5).ceil() as usize, true),
            FilterMode::NearestMipmapLinear | FilterMode::LinearMipmapLinear => {
                let linear = unit.min_filter == FilterMode::LinearMipmapLinear;
                let low = lod as usize;
                let first = sample(low, linear);
                let fraction = lod.fract();
                if fraction == 0.0 {
                    return first;
                }
                let second = sample(low + 1, linear);
                std::array::from_fn(|c| first[c] + (second[c] - first[c]) * fraction)
            }
        }
    }
}

fn build_mip_chain(levels: &mut Vec<MipLevel>) -> Result<(), RenderError3d> {
    while let Some(prev) = levels.last() {
        if prev.width <= 1 && prev.height <= 1 {
            break;
        }
        let next_w = (prev.width / 2).max(1);
        let next_h = (prev.height / 2).max(1);
        let mut next = Vec::new();
        next.try_reserve_exact((next_w * next_h) as usize)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        let pw = prev.width as usize;
        let ph = prev.height as usize;
        for y in 0..next_h as usize {
            let y0 = (y * 2).min(ph - 1);
            let y1 = (y0 + 1).min(ph - 1);
            for x in 0..next_w as usize {
                let x0 = (x * 2).min(pw - 1);
                let x1 = (x0 + 1).min(pw - 1);
                let p00 = prev.rgba[y0 * pw + x0];
                let p10 = prev.rgba[y0 * pw + x1];
                let p01 = prev.rgba[y1 * pw + x0];
                let p11 = prev.rgba[y1 * pw + x1];
                let mut avg = [0u8; 4];
                for c in 0..4 {
                    let sum = u16::from(p00[c])
                        + u16::from(p10[c])
                        + u16::from(p01[c])
                        + u16::from(p11[c]);
                    avg[c] = ((sum + 2) >> 2) as u8;
                }
                next.push(avg);
            }
        }
        levels
            .try_reserve(1)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        levels.push(MipLevel {
            width: next_w,
            height: next_h,
            pow2_mask: pow2_mask(next_w, next_h),
            rgba: next,
        });
    }
    Ok(())
}

#[inline]
fn wrap_coord(coord: f32, mode: WrapMode) -> f32 {
    if !coord.is_finite() {
        return 0.0;
    }
    match mode {
        WrapMode::Repeat => coord.rem_euclid(1.0),
        WrapMode::Clamp => coord.clamp(0.0, 1.0),
    }
}

#[inline]
fn texel_index(coord: f32, extent: u32, mode: WrapMode) -> usize {
    let w = wrap_coord(coord, mode);
    let idx = (w * extent as f32).floor() as i64;
    match mode {
        WrapMode::Repeat => idx.rem_euclid(i64::from(extent)) as usize,
        WrapMode::Clamp => idx.clamp(0, i64::from(extent) - 1) as usize,
    }
}

#[inline]
pub(crate) fn texel_index_pot(coord: f32, extent: u32, mask: usize, mode: WrapMode) -> usize {
    if !coord.is_finite() {
        return 0;
    }
    match mode {
        WrapMode::Repeat => {
            let scaled = coord * extent as f32;
            if scaled.abs() < 2_147_483_520.0 {
                (scaled.floor() as i32 as usize) & mask
            } else {
                (((coord - coord.floor()) * extent as f32).floor() as i32 as usize) & mask
            }
        }
        WrapMode::Clamp => (coord * extent as f32)
            .floor()
            .clamp(0.0, (extent - 1) as f32) as usize,
    }
}

#[inline]
pub(crate) fn linear_axis_pot(
    coord: f32,
    extent: u32,
    mask: usize,
    mode: WrapMode,
) -> (usize, usize, f32) {
    let w = if !coord.is_finite() {
        0.0
    } else {
        match mode {
            WrapMode::Repeat => coord - coord.floor(),
            WrapMode::Clamp => coord.clamp(0.0, 1.0),
        }
    };
    let f = w * extent as f32 - 0.5;
    let i0 = f.floor() as i32;
    let frac = f - i0 as f32;
    match mode {
        WrapMode::Repeat => (
            (i0 as usize) & mask,
            (i0.wrapping_add(1) as usize) & mask,
            frac,
        ),
        WrapMode::Clamp => {
            let max_i = extent as i32 - 1;
            (
                i0.clamp(0, max_i) as usize,
                (i0 + 1).clamp(0, max_i) as usize,
                frac,
            )
        }
    }
}

#[inline]
fn rgba_u8_to_f32(px: [u8; 4]) -> [f32; 4] {
    const INV_255: f32 = 1.0 / 255.0;
    [
        f32::from(px[0]) * INV_255,
        f32::from(px[1]) * INV_255,
        f32::from(px[2]) * INV_255,
        f32::from(px[3]) * INV_255,
    ]
}

fn sample_nearest(
    level: &MipLevel,
    u: f32,
    v: f32,
    wrap_s: WrapMode,
    wrap_t: WrapMode,
) -> [f32; 4] {
    let (x, y) = if let Some((mask_x, mask_y)) = level.pow2_mask {
        (
            texel_index_pot(u, level.width, mask_x, wrap_s),
            texel_index_pot(v, level.height, mask_y, wrap_t),
        )
    } else {
        (
            texel_index(u, level.width, wrap_s),
            texel_index(v, level.height, wrap_t),
        )
    };
    rgba_u8_to_f32(level.rgba[y * level.width as usize + x])
}

fn sample_linear(level: &MipLevel, u: f32, v: f32, wrap_s: WrapMode, wrap_t: WrapMode) -> [f32; 4] {
    let (x0, x1, frac_x, y0, y1, frac_y) = if let Some((mask_x, mask_y)) = level.pow2_mask {
        let (x0, x1, frac_x) = linear_axis_pot(u, level.width, mask_x, wrap_s);
        let (y0, y1, frac_y) = linear_axis_pot(v, level.height, mask_y, wrap_t);
        (x0, x1, frac_x, y0, y1, frac_y)
    } else {
        let fx = wrap_coord(u, wrap_s) * level.width as f32 - 0.5;
        let fy = wrap_coord(v, wrap_t) * level.height as f32 - 0.5;
        let x0_i = fx.floor() as i64;
        let y0_i = fy.floor() as i64;
        let frac_x = fx - x0_i as f32;
        let frac_y = fy - y0_i as f32;

        let map_axis = |i: i64, extent: u32, mode: WrapMode| -> usize {
            match mode {
                WrapMode::Repeat => i.rem_euclid(i64::from(extent)) as usize,
                WrapMode::Clamp => i.clamp(0, i64::from(extent) - 1) as usize,
            }
        };

        (
            map_axis(x0_i, level.width, wrap_s),
            map_axis(x0_i + 1, level.width, wrap_s),
            frac_x,
            map_axis(y0_i, level.height, wrap_t),
            map_axis(y0_i + 1, level.height, wrap_t),
            frac_y,
        )
    };
    let stride = level.width as usize;

    let c00 = rgba_u8_to_f32(level.rgba[y0 * stride + x0]);
    let c10 = rgba_u8_to_f32(level.rgba[y0 * stride + x1]);
    let c01 = rgba_u8_to_f32(level.rgba[y1 * stride + x0]);
    let c11 = rgba_u8_to_f32(level.rgba[y1 * stride + x1]);

    let w00 = (1.0 - frac_x) * (1.0 - frac_y);
    let w10 = frac_x * (1.0 - frac_y);
    let w01 = (1.0 - frac_x) * frac_y;
    let w11 = frac_x * frac_y;

    [
        c00[0] * w00 + c10[0] * w10 + c01[0] * w01 + c11[0] * w11,
        c00[1] * w00 + c10[1] * w10 + c01[1] * w01 + c11[1] * w11,
        c00[2] * w00 + c10[2] * w10 + c01[2] * w01 + c11[2] * w11,
        c00[3] * w00 + c10[3] * w10 + c01[3] * w01 + c11[3] * w11,
    ]
}

/// Keeps the texture Q until after interpolation and clipping.
pub(crate) fn transform_uv(matrix: &[f32; 16], [s, t, r]: [f32; 3]) -> [f32; 3] {
    let [s, t, _, q] = mat4_mul_vec4(matrix, [s, t, r, 1.0]);
    [s, t, q]
}

/// Computes Mascot Capsule Micro3D v3 spherical environment-map texture coordinates
/// from the normalized eye-space surface normal (`u = 0.5 * nx + 0.5`, `v = -0.5 * ny + 0.5`).
pub(crate) fn sphere_map_uv(eye_normal: [f32; 3]) -> [f32; 2] {
    let n = vec3_normalize(eye_normal);
    [0.5 * n[0] + 0.5, -0.5 * n[1] + 0.5]
}

/// Combines incoming fragment color `prev` with sampled texel `tex` using `mode`
/// and the texture's base internal format (per OpenGL ES 1.1 / JSR-184 Table 3.19).
pub(crate) fn apply_tex_env(
    prev: [f32; 4],
    tex: [f32; 4],
    format: TextureFormat3d,
    mode: TexEnvMode,
    env_color: [f32; 4],
) -> [f32; 4] {
    match format {
        TextureFormat3d::Alpha8 => match mode {
            TexEnvMode::Replace => [prev[0], prev[1], prev[2], tex[3]],
            TexEnvMode::Modulate | TexEnvMode::Blend | TexEnvMode::Add => {
                [prev[0], prev[1], prev[2], prev[3] * tex[3]]
            }
            TexEnvMode::Decal => prev,
        },
        TextureFormat3d::Rgb24 | TextureFormat3d::Luminance8 => match mode {
            TexEnvMode::Replace | TexEnvMode::Decal => [tex[0], tex[1], tex[2], prev[3]],
            TexEnvMode::Modulate => [
                prev[0] * tex[0],
                prev[1] * tex[1],
                prev[2] * tex[2],
                prev[3],
            ],
            TexEnvMode::Blend => [
                prev[0] * (1.0 - tex[0]) + env_color[0] * tex[0],
                prev[1] * (1.0 - tex[1]) + env_color[1] * tex[1],
                prev[2] * (1.0 - tex[2]) + env_color[2] * tex[2],
                prev[3],
            ],
            TexEnvMode::Add => [
                clamp01(prev[0] + tex[0]),
                clamp01(prev[1] + tex[1]),
                clamp01(prev[2] + tex[2]),
                prev[3],
            ],
        },
        TextureFormat3d::Rgba32 | TextureFormat3d::Argb32 | TextureFormat3d::LuminanceAlpha16 => {
            match mode {
                TexEnvMode::Modulate => [
                    prev[0] * tex[0],
                    prev[1] * tex[1],
                    prev[2] * tex[2],
                    prev[3] * tex[3],
                ],
                TexEnvMode::Replace => tex,
                TexEnvMode::Decal => {
                    let a = tex[3];
                    let inv = 1.0 - a;
                    [
                        prev[0] * inv + tex[0] * a,
                        prev[1] * inv + tex[1] * a,
                        prev[2] * inv + tex[2] * a,
                        prev[3],
                    ]
                }
                TexEnvMode::Blend => [
                    prev[0] * (1.0 - tex[0]) + env_color[0] * tex[0],
                    prev[1] * (1.0 - tex[1]) + env_color[1] * tex[1],
                    prev[2] * (1.0 - tex[2]) + env_color[2] * tex[2],
                    prev[3] * tex[3],
                ],
                TexEnvMode::Add => [
                    clamp01(prev[0] + tex[0]),
                    clamp01(prev[1] + tex[1]),
                    clamp01(prev[2] + tex[2]),
                    prev[3] * tex[3],
                ],
            }
        }
        _ => prev,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_mipmap_selects_the_lower_level_at_half_integer_lod() {
        let key = TextureKey {
            id: kilox_host::TextureId::Gles { levels: 1 },
            version: 0,
        };
        let mut unit = TextureUnitState::new(key);
        unit.min_filter = FilterMode::NearestMipmapNearest;
        let texture = CachedTexture {
            key,
            format: TextureFormat3d::Rgba32,
            levels: vec![
                MipLevel {
                    width: 2,
                    height: 1,
                    pow2_mask: pow2_mask(2, 1),
                    rgba: vec![[255, 0, 0, 255]; 2],
                },
                MipLevel {
                    width: 1,
                    height: 1,
                    pow2_mask: pow2_mask(1, 1),
                    rgba: vec![[0, 0, 255, 255]],
                },
            ],
        };
        assert_eq!(texture.sample(0.25, 0.5, &unit, 0.5), [1., 0., 0., 1.]);
        assert_eq!(texture.sample(0.25, 0.5, &unit, 0.51), [0., 0., 1., 1.]);
    }

    #[test]
    fn tex_env_respects_texture_format_channel_rules() {
        let frag = [0.2, 0.4, 0.6, 0.5];
        let tex = [1.0, 0.5, 0.25, 0.25];
        let env = [0.0, 0.0, 0.0, 1.0];

        // RGB + Replace must preserve fragment alpha.
        let rgb_rep = apply_tex_env(
            frag,
            [1.0, 0.5, 0.25, 1.0],
            TextureFormat3d::Rgb24,
            TexEnvMode::Replace,
            env,
        );
        assert_eq!(rgb_rep, [1.0, 0.5, 0.25, 0.5]);

        // Alpha8 + Replace must preserve fragment RGB and take texture alpha.
        let a_rep = apply_tex_env(
            frag,
            [1.0, 1.0, 1.0, 0.25],
            TextureFormat3d::Alpha8,
            TexEnvMode::Replace,
            env,
        );
        assert_eq!(a_rep, [0.2, 0.4, 0.6, 0.25]);

        // Alpha8 + Modulate must preserve fragment RGB and multiply alpha.
        let a_mod = apply_tex_env(
            frag,
            [1.0, 1.0, 1.0, 0.5],
            TextureFormat3d::Alpha8,
            TexEnvMode::Modulate,
            env,
        );
        assert_eq!(a_mod, [0.2, 0.4, 0.6, 0.25]);

        // RGBA + Replace replaces all 4 channels.
        let rgba_rep = apply_tex_env(frag, tex, TextureFormat3d::Rgba32, TexEnvMode::Replace, env);
        assert_eq!(rgba_rep, tex);
    }

    #[test]
    fn pot_wrap_matches_reference_for_negative_large_and_non_finite_uvs() {
        let rgba: Vec<[u8; 4]> = (0..16u8)
            .map(|i| [i * 15, 255 - i * 12, i.wrapping_mul(29), 200 + i * 3])
            .collect();
        let pot = MipLevel {
            width: 4,
            height: 4,
            pow2_mask: pow2_mask(4, 4),
            rgba: rgba.clone(),
        };
        let reference = MipLevel {
            width: 4,
            height: 4,
            pow2_mask: None,
            rgba,
        };
        let coords = [
            0.0,
            -0.0,
            0.25,
            0.999,
            1.0,
            1.25,
            -0.01,
            -0.25,
            -1.0,
            -1.25,
            100.3,
            -100.7,
            1e8,
            -1e8,
            1e20,
            -1e20,
            f32::MAX,
            -f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        for wrap_s in [WrapMode::Repeat, WrapMode::Clamp] {
            for wrap_t in [WrapMode::Repeat, WrapMode::Clamp] {
                for &u in &coords {
                    for &v in &coords {
                        assert_eq!(
                            sample_nearest(&pot, u, v, wrap_s, wrap_t),
                            sample_nearest(&reference, u, v, wrap_s, wrap_t),
                            "nearest mismatch u={u} v={v} wrap=({wrap_s:?},{wrap_t:?})"
                        );
                        assert_eq!(
                            sample_linear(&pot, u, v, wrap_s, wrap_t),
                            sample_linear(&reference, u, v, wrap_s, wrap_t),
                            "linear mismatch u={u} v={v} wrap=({wrap_s:?},{wrap_t:?})"
                        );
                    }
                }
            }
        }
    }
}
