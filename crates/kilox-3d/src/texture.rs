// SPDX-License-Identifier: GPL-3.0-only
//! Cached 3D textures, mipmap generation, texcoord generation, and fixed-function texenv combine.

use crate::math::{clamp01, mat4_mul_vec4, vec3_dot, vec3_normalize, vec3_scale, vec3_sub};
use kilox_host::{
    FilterMode, ImageKey, TexEnvMode, TextureFormat3d, TextureUnitState, TextureUpload, WrapMode,
    MAX_PIXELS,
};

#[derive(Debug, Clone)]
pub(crate) struct MipLevel {
    pub width: u32,
    pub height: u32,
    /// Row-major packed `[R, G, B, A]` pixels.
    pub rgba: Vec<[u8; 4]>,
}

/// Decoded, cache-owned texture stored inside `SoftwareRenderer3d`.
#[derive(Debug, Clone)]
pub(crate) struct CachedTexture {
    pub key: ImageKey,
    pub format: TextureFormat3d,
    pub levels: Vec<MipLevel>,
}

impl CachedTexture {
    /// Decodes a `TextureUpload` into a bounded RGBA8 texture (with optional mip chain).
    /// Returns `None` if dimensions are zero, exceed `MAX_PIXELS`, or `pixels` is truncated.
    pub fn from_upload(upload: &TextureUpload<'_>) -> Option<Self> {
        let count = u64::from(upload.width).checked_mul(u64::from(upload.height))?;
        if count == 0 || count > MAX_PIXELS as u64 {
            return None;
        }
        let pixel_count = usize::try_from(count).ok()?;
        let bpp = upload.format.bytes_per_pixel();
        let required_bytes = pixel_count.checked_mul(bpp)?;
        if upload.pixels.len() < required_bytes {
            return None;
        }

        let mut rgba = Vec::with_capacity(pixel_count);
        let src = &upload.pixels[..required_bytes];
        match upload.format {
            TextureFormat3d::Alpha8 => {
                for &a in src {
                    rgba.push([255, 255, 255, a]);
                }
            }
            TextureFormat3d::Luminance8 => {
                for &l in src {
                    rgba.push([l, l, l, 255]);
                }
            }
            TextureFormat3d::LuminanceAlpha16 => {
                for &[l, a] in src.as_chunks::<2>().0 {
                    rgba.push([l, l, l, a]);
                }
            }
            TextureFormat3d::Rgb24 => {
                for &[r, g, b] in src.as_chunks::<3>().0 {
                    rgba.push([r, g, b, 255]);
                }
            }
            TextureFormat3d::Rgba32 => {
                for &[r, g, b, a] in src.as_chunks::<4>().0 {
                    rgba.push([r, g, b, a]);
                }
            }
            TextureFormat3d::Argb32 => {
                for &[a, r, g, b] in src.as_chunks::<4>().0 {
                    rgba.push([r, g, b, a]);
                }
            }
        }

        let mut levels = vec![MipLevel {
            width: upload.width,
            height: upload.height,
            rgba,
        }];
        if upload.generate_mipmaps {
            build_mip_chain(&mut levels);
        }

        Some(Self {
            key: upload.key,
            format: upload.format,
            levels,
        })
    }

    /// Samples the texture at normalized coordinates `(u, v)` using wrap and filter state.
    pub fn sample(&self, u: f32, v: f32, unit: &TextureUnitState, lod: f32) -> [f32; 4] {
        let (level_idx, linear) = match unit.min_filter {
            FilterMode::Nearest => (0, false),
            FilterMode::Linear => (0, true),
            FilterMode::NearestMipmapNearest | FilterMode::NearestMipmapLinear => {
                (select_mip_level(self.levels.len(), lod), false)
            }
            FilterMode::LinearMipmapNearest | FilterMode::LinearMipmapLinear => {
                (select_mip_level(self.levels.len(), lod), true)
            }
        };
        let use_linear = if lod <= 0.0 {
            matches!(
                unit.mag_filter,
                FilterMode::Linear
                    | FilterMode::LinearMipmapNearest
                    | FilterMode::LinearMipmapLinear
            )
        } else {
            linear
        };
        let level = &self.levels[level_idx];
        if use_linear {
            sample_linear(level, u, v, unit.wrap_s, unit.wrap_t)
        } else {
            sample_nearest(level, u, v, unit.wrap_s, unit.wrap_t)
        }
    }
}

fn select_mip_level(level_count: usize, lod: f32) -> usize {
    if level_count <= 1 || !lod.is_finite() || lod <= 0.0 {
        return 0;
    }
    (lod.round() as usize).min(level_count - 1)
}

fn build_mip_chain(levels: &mut Vec<MipLevel>) {
    loop {
        let prev = levels.last().expect("base mip exists");
        if prev.width <= 1 && prev.height <= 1 {
            break;
        }
        let next_w = (prev.width / 2).max(1);
        let next_h = (prev.height / 2).max(1);
        let mut next = Vec::with_capacity((next_w * next_h) as usize);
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
        levels.push(MipLevel {
            width: next_w,
            height: next_h,
            rgba: next,
        });
    }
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
    let x = texel_index(u, level.width, wrap_s);
    let y = texel_index(v, level.height, wrap_t);
    rgba_u8_to_f32(level.rgba[y * level.width as usize + x])
}

fn sample_linear(level: &MipLevel, u: f32, v: f32, wrap_s: WrapMode, wrap_t: WrapMode) -> [f32; 4] {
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

    let x0 = map_axis(x0_i, level.width, wrap_s);
    let x1 = map_axis(x0_i + 1, level.width, wrap_s);
    let y0 = map_axis(y0_i, level.height, wrap_t);
    let y1 = map_axis(y0_i + 1, level.height, wrap_t);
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

/// Applies the texture unit's 4x4 texture matrix to a `(u, v)` coordinate pair.
pub(crate) fn transform_uv(matrix: &[f32; 16], uv: [f32; 2]) -> [f32; 2] {
    let out = mat4_mul_vec4(matrix, [uv[0], uv[1], 0.0, 1.0]);
    if out[3].abs() > 1e-12 && out[3] != 1.0 {
        [out[0] / out[3], out[1] / out[3]]
    } else {
        [out[0], out[1]]
    }
}

/// Computes OpenGL / Mascot v3 spherical environment-map texture coordinates
/// from eye-space vertex position and normalized eye-space surface normal.
pub(crate) fn sphere_map_uv(eye_pos: [f32; 3], eye_normal: [f32; 3]) -> [f32; 2] {
    let u = vec3_normalize(eye_pos);
    let n = vec3_normalize(eye_normal);
    let dot = vec3_dot(n, u);
    let r = vec3_sub(u, vec3_scale(n, 2.0 * dot));
    let rz_plus_1 = r[2] + 1.0;
    let m = 2.0 * (r[0] * r[0] + r[1] * r[1] + rz_plus_1 * rz_plus_1).sqrt();
    if m > 1e-12 && m.is_finite() {
        [r[0] / m + 0.5, r[1] / m + 0.5]
    } else {
        [0.5, 0.5]
    }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
