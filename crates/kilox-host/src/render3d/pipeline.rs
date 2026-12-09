// SPDX-License-Identifier: GPL-3.0-only
use crate::surface::{Rect, Surface};

use super::{
    TextureCoords3d, TextureUnitState, Viewport3d, IDENTITY_MATRIX, MAX_LIGHTS, MAX_TEX_UNITS,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CullMode {
    #[default]
    None,
    Back,
    Front,
    /// OpenGL ES FRONT_AND_BACK. Points and lines remain unaffected.
    Both,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Winding {
    #[default]
    Ccw,
    Cw,
}

/// Polygon shading model (Gouraud/Flat plus Mascot v3 two-band toon quantization).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ShadingMode {
    Flat,
    #[default]
    Smooth,
    Toon {
        threshold: f32,
        high: f32,
        low: f32,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CompareFunc {
    Never,
    #[default]
    Less,
    Equal,
    Lequal,
    Greater,
    Notequal,
    Gequal,
    Always,
}

impl CompareFunc {
    pub fn test_f32(self, incoming: f32, reference: f32) -> bool {
        match self {
            Self::Never => false,
            Self::Less => incoming < reference,
            Self::Equal => incoming == reference,
            Self::Lequal => incoming <= reference,
            Self::Greater => incoming > reference,
            Self::Notequal => incoming != reference,
            Self::Gequal => incoming >= reference,
            Self::Always => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    SrcAlphaSaturate,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlendEquation {
    #[default]
    Add,
    Subtract,
    ReverseSubtract,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlendFunc {
    pub src_rgb: BlendFactor,
    pub dst_rgb: BlendFactor,
    pub src_alpha: BlendFactor,
    pub dst_alpha: BlendFactor,
    pub equation: BlendEquation,
}

impl BlendFunc {
    pub const fn simple(src: BlendFactor, dst: BlendFactor, equation: BlendEquation) -> Self {
        Self {
            src_rgb: src,
            dst_rgb: dst,
            src_alpha: src,
            dst_alpha: dst,
            equation,
        }
    }

    pub const ALPHA: Self = Self::simple(
        BlendFactor::SrcAlpha,
        BlendFactor::OneMinusSrcAlpha,
        BlendEquation::Add,
    );

    pub const ALPHA_ADD: Self =
        Self::simple(BlendFactor::SrcAlpha, BlendFactor::One, BlendEquation::Add);

    pub const MODULATE: Self =
        Self::simple(BlendFactor::DstColor, BlendFactor::Zero, BlendEquation::Add);

    pub const MODULATE_X2: Self = Self::simple(
        BlendFactor::DstColor,
        BlendFactor::SrcColor,
        BlendEquation::Add,
    );

    pub const REVERSE_SUBTRACT: Self = Self::simple(
        BlendFactor::SrcAlpha,
        BlendFactor::One,
        BlendEquation::ReverseSubtract,
    );
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum FogMode {
    Linear { start: f32, end: f32 },
    Exp { density: f32 },
    Exp2 { density: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogState {
    pub mode: FogMode,
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LightKind {
    #[default]
    Ambient,
    Directional,
    Point,
    Spot,
}

/// Eye-space fixed-function light description.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light3d {
    pub kind: LightKind,
    /// Homogeneous eye-space position for point/spot lights, with Cartesian
    /// coordinates `(x/w, y/w, z/w)`, or `(x, y, z, 0.0)` toward a directional light.
    pub position: [f32; 4],
    pub spot_direction: [f32; 3],
    pub spot_exponent: f32,
    pub spot_cutoff_deg: f32,
    pub ambient: [f32; 4],
    pub diffuse: [f32; 4],
    pub specular: [f32; 4],
    /// `(constant, linear, quadratic)` distance attenuation factors.
    pub attenuation: [f32; 3],
}

impl Default for Light3d {
    fn default() -> Self {
        Self {
            kind: LightKind::Directional,
            position: [0.0, 0.0, 1.0, 0.0],
            spot_direction: [0.0, 0.0, -1.0],
            spot_exponent: 0.0,
            spot_cutoff_deg: 180.0,
            ambient: [0.0, 0.0, 0.0, 1.0],
            diffuse: [1.0, 1.0, 1.0, 1.0],
            specular: [1.0, 1.0, 1.0, 1.0],
            attenuation: [1.0, 0.0, 0.0],
        }
    }
}

/// Fixed-function surface material coefficients in `[0.0, 1.0]` RGBA.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material3d {
    pub ambient: [f32; 4],
    pub diffuse: [f32; 4],
    pub specular: [f32; 4],
    pub emissive: [f32; 4],
    pub shininess: f32,
}

impl Default for Material3d {
    fn default() -> Self {
        Self {
            ambient: [0.2, 0.2, 0.2, 1.0],
            diffuse: [0.8, 0.8, 0.8, 1.0],
            specular: [0.0, 0.0, 0.0, 1.0],
            emissive: [0.0, 0.0, 0.0, 1.0],
            shininess: 0.0,
        }
    }
}

/// Complete self-contained fixed-function state for a single `Renderer3d::draw` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineState3d {
    pub viewport: Viewport3d,
    pub scissor: Option<Rect>,

    /// Column-major 4x4 projection matrix (OpenGL / M3G clip space).
    pub projection: [f32; 16],
    /// Column-major 4x4 model-view matrix.
    pub model_view: [f32; 16],

    pub cull_mode: CullMode,
    pub front_face: Winding,
    pub shading: ShadingMode,
    pub polygon_offset_factor: f32,
    pub polygon_offset_units: f32,
    pub perspective_correction: bool,

    pub depth_test: bool,
    pub depth_write: bool,
    pub depth_func: CompareFunc,
    pub alpha_test: Option<(CompareFunc, f32)>,
    pub blend: Option<BlendFunc>,
    /// Per-channel write mask: `[R, G, B, A]`.
    pub color_write_mask: [bool; 4],

    pub fog: Option<FogState>,

    pub lighting_enabled: bool,
    pub two_sided_lighting: bool,
    pub local_viewer: bool,
    pub normalize_normals: bool,
    pub color_material: bool,
    pub global_ambient: [f32; 4],
    pub material: Material3d,
    pub light_count: u8,
    pub lights: [Light3d; MAX_LIGHTS],

    pub textures: [Option<TextureUnitState>; MAX_TEX_UNITS],
}

impl Default for PipelineState3d {
    fn default() -> Self {
        Self {
            viewport: Viewport3d::default(),
            scissor: None,
            projection: IDENTITY_MATRIX,
            model_view: IDENTITY_MATRIX,
            cull_mode: CullMode::None,
            front_face: Winding::Ccw,
            shading: ShadingMode::Smooth,
            polygon_offset_factor: 0.0,
            polygon_offset_units: 0.0,
            perspective_correction: true,
            depth_test: true,
            depth_write: true,
            depth_func: CompareFunc::Less,
            alpha_test: None,
            blend: None,
            color_write_mask: [true, true, true, true],
            fog: None,
            lighting_enabled: false,
            two_sided_lighting: false,
            local_viewer: false,
            normalize_normals: true,
            color_material: false,
            global_ambient: [0.2, 0.2, 0.2, 1.0],
            material: Material3d::default(),
            light_count: 0,
            lights: [Light3d::default(); MAX_LIGHTS],
            textures: [None; MAX_TEX_UNITS],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimitiveKind {
    Points,
    Lines,
    LineStrip,
    LineLoop,
    Triangles,
    TriangleStrip,
    TriangleFan,
}

/// Borrowed vertex and index slices in normalized `f32`/`u8` layout.
#[derive(Debug, Clone, Copy)]
pub struct DrawBatch3d<'a> {
    pub primitive: PrimitiveKind,
    pub positions: &'a [[f32; 3]],
    /// Optional homogeneous W coordinate. Positions without it have W=1.
    pub position_w: Option<&'a [f32]>,
    pub normals: Option<&'a [[f32; 3]]>,
    /// Per-vertex `[R, G, B, A]` bytes.
    pub colors: Option<&'a [[u8; 4]]>,
    /// Fallback `[R, G, B, A]` when `colors` is `None`.
    pub default_color: [u8; 4],
    pub tex_coords: [Option<TextureCoords3d<'a>>; MAX_TEX_UNITS],
    pub indices: Option<&'a [u16]>,
}

/// Boundary mode for M3G `Background` image clears.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BackgroundRepeat {
    #[default]
    Border,
    Repeat,
}

/// M3G `Background` image blit parameters for `Clear3d`.
#[derive(Debug, Clone, Copy)]
pub struct BackgroundBlit<'a> {
    pub image: &'a Surface,
    pub crop_x: i32,
    pub crop_y: i32,
    pub crop_width: u32,
    pub crop_height: u32,
    pub mode_x: BackgroundRepeat,
    pub mode_y: BackgroundRepeat,
}

/// Color, depth, and optional background image clear parameters.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clear3d<'a> {
    /// Clear color as `0xAARRGGBB`.
    pub color: Option<u32>,
    /// Clear depth value (typically `1.0`).
    pub depth: Option<f32>,
    pub background_image: Option<BackgroundBlit<'a>>,
}
