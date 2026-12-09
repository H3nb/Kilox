// SPDX-License-Identifier: GPL-3.0-only
use super::IDENTITY_MATRIX;

/// Stable owner and representation of a cached texture. IDs are scoped to one renderer session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum TextureId {
    M3g { pixels: u64, mipmaps: bool },
    Gles { levels: u64 },
    Mascot { bitmap: u64, color_key: bool },
}

impl TextureId {
    /// Heap identity of the backing data. The renderer holds a weak reference to it.
    pub fn owner(self) -> u64 {
        match self {
            Self::M3g { pixels, .. } => pixels,
            Self::Gles { levels } => levels,
            Self::Mascot { bitmap, .. } => bitmap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureKey {
    pub id: TextureId,
    pub version: u64,
}

/// 3D viewport in top-left surface coordinates (matching `Rect` and M3G `setViewport`).
///
/// Frontends using bottom-left viewport coordinates (such as JSR-239 `glViewport`)
/// flip `y` to `target_height - gl_y - height` before submitting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport3d {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub min_depth: f32,
    pub max_depth: f32,
}

impl Viewport3d {
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
            min_depth: 0.0,
            max_depth: 1.0,
        }
    }
}

impl Default for Viewport3d {
    fn default() -> Self {
        Self::full(0, 0)
    }
}

/// Source pixel encoding for 3D texture uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextureFormat3d {
    Alpha8,
    Luminance8,
    LuminanceAlpha16,
    Rgb24,
    Rgba32,
    /// Packed `[A, R, G, B]` bytes per pixel (matches `0xAARRGGBB_u32.to_be_bytes()`).
    Argb32,
}

impl TextureFormat3d {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Alpha8 | Self::Luminance8 => 1,
            Self::LuminanceAlpha16 => 2,
            Self::Rgb24 => 3,
            Self::Rgba32 | Self::Argb32 => 4,
        }
    }
}

/// Borrowed pixel payload uploaded into a renderer's texture cache.
#[derive(Debug, Clone, Copy)]
pub struct TextureUpload<'a> {
    pub key: TextureKey,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat3d,
    pub pixels: &'a [u8],
    pub generate_mipmaps: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WrapMode {
    #[default]
    Repeat,
    Clamp,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FilterMode {
    #[default]
    Nearest,
    Linear,
    NearestMipmapNearest,
    LinearMipmapNearest,
    NearestMipmapLinear,
    LinearMipmapLinear,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TexEnvMode {
    #[default]
    Modulate,
    Decal,
    Blend,
    Replace,
    Add,
}

/// Texture coordinate source (standard explicit UVs plus Mascot v3 sphere mapping).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TexGenMode {
    #[default]
    ExplicitUv,
    SphereMap,
}

/// Vertex texture coordinates in the form used by each guest API.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum TextureCoords3d<'a> {
    /// Untransformed `(s, t)`, with r=0 and q=1.
    Uv(&'a [[f32; 2]]),
    /// Untransformed `(s, t, r)`, with q=1.
    Uvr(&'a [[f32; 3]]),
    /// Already transformed `(s, t, q)`, divided by q after interpolation.
    Projective(&'a [[f32; 3]]),
    /// Already transformed constant `(s, t, q)`.
    Constant([f32; 3]),
}

/// Per-unit texture binding and sampling state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureUnitState {
    pub texture: TextureKey,
    pub matrix: [f32; 16],
    pub wrap_s: WrapMode,
    pub wrap_t: WrapMode,
    pub min_filter: FilterMode,
    pub mag_filter: FilterMode,
    pub env_mode: TexEnvMode,
    pub env_color: [f32; 4],
    pub tex_gen: TexGenMode,
}

impl TextureUnitState {
    pub fn new(texture: TextureKey) -> Self {
        Self {
            texture,
            matrix: IDENTITY_MATRIX,
            wrap_s: WrapMode::Repeat,
            wrap_t: WrapMode::Repeat,
            min_filter: FilterMode::Nearest,
            mag_filter: FilterMode::Nearest,
            env_mode: TexEnvMode::Modulate,
            env_color: [0.0, 0.0, 0.0, 0.0],
            tex_gen: TexGenMode::ExplicitUv,
        }
    }
}
