// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral fixed-function 3D rendering contract.
//!
//! This module defines the logical 3D state vocabulary shared between guest APIs
//! (JSR-184 M3G 1.1, JSR-239 OpenGL ES 1.1, and Mascot Capsule v3) and any
//! rendering backend. It describes *what* the guest asked to draw—never *how*
//! a host executes it: the default CPU backend (`kilox-3d`) rasterizes at
//! logical 1x resolution in pure safe Rust, while desktop/mobile hosts may
//! translate the exact same batches onto modern GPU APIs (Vulkan, DirectX 12,
//! Metal, OpenGL ES 3.x / `wgpu`) at HD internal resolutions with shaders.

use crate::surface::{Rect, Surface};

/// Maximum simultaneous hardware/software fixed-function lights (GLES 1.1 / M3G 1.1).
pub const MAX_LIGHTS: usize = 8;

/// Maximum simultaneous multitexture units exposed by the fixed-function contract.
pub const MAX_TEX_UNITS: usize = 2;

/// Column-major 4x4 identity matrix.
pub const IDENTITY_MATRIX: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, //
];

/// Destination of a 3D rendering pass in logical guest coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderTarget3d {
    /// Primary display surface; GPU hosts may back this with an HD render scale + MSAA.
    Screen { width: u32, height: u32 },
    /// Offscreen guest image; always resolves to exact logical 1x pixels on `end_target`.
    Offscreen {
        id: RenderTargetId,
        width: u32,
        height: u32,
    },
}

/// Identity of the VM-owned backing storage for an offscreen target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RenderTargetId {
    LcduiImage(u64),
    M3gPixels(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError3d {
    InvalidDimensions,
    TargetMismatch,
    TargetAlreadyActive,
    NoActiveTarget,
    DepthAttachmentMismatch,
    InvalidTexture,
    AllocationFailed,
    BackendFailure,
}

impl std::fmt::Display for RenderError3d {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidDimensions => "invalid 3D target dimensions",
            Self::TargetMismatch => "3D target or color attachment does not match",
            Self::TargetAlreadyActive => "a 3D target is already active",
            Self::NoActiveTarget => "there is no active 3D target",
            Self::DepthAttachmentMismatch => "3D depth attachment does not cover the target",
            Self::InvalidTexture => "invalid 3D texture dimensions, format or payload",
            Self::AllocationFailed => "could not allocate 3D renderer storage",
            Self::BackendFailure => "3D backend execution failed",
        })
    }
}

impl std::error::Error for RenderError3d {}

impl RenderTarget3d {
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Screen { width, height } | Self::Offscreen { width, height, .. } => {
                (width, height)
            }
        }
    }
}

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

/// Host-neutral 3D execution backend.
///
/// VM-owned textures can be re-uploaded after cache invalidation. A bound
/// pass owns its pending color and depth until a successful resolve or an
/// explicit discard. Returning control to the VM leaves the pass active.
pub trait Renderer3d: Send {
    /// Optional GPU-owned screen. Software and ordinary offscreen hosts use
    /// the logical attachments passed to the methods below.
    fn resident_screen(&mut self) -> Option<&mut dyn ResidentScreen> {
        None
    }

    /// Lets an embedding prefer CPU rasterization for image commands that
    /// otherwise wait for a framebuffer round trip after every batch.
    fn prefers_cpu_immediate_images(&self) -> bool {
        false
    }

    /// Begins a 3D rendering pass for `target` bounded by `clip`.
    /// `initial_color` supplies existing 2D pixels for 2D-to-3D composition.
    fn begin_target(
        &mut self,
        target: RenderTarget3d,
        clip: Rect,
        depth_enabled: bool,
        initial_color: Option<&Surface>,
    ) -> Result<(), RenderError3d>;

    /// Clears the active target within `viewport` (intersected with `scissor` and active `clip`).
    fn clear(
        &mut self,
        clear: Clear3d<'_>,
        viewport: Viewport3d,
        scissor: Option<Rect>,
    ) -> Result<(), RenderError3d>;

    /// Uploads or refreshes a texture if `(key.id, key.version)` is not already cached.
    fn sync_texture(&mut self, upload: TextureUpload<'_>) -> Result<(), RenderError3d>;

    /// Returns `true` if the exact `(key.id, key.version)` texture is already cached.
    fn has_texture(&self, _key: TextureKey) -> bool {
        false
    }

    /// Uploads caller-defined consecutive mipmap levels from signed Java byte arrays.
    ///
    /// Requires exact level payloads. Authored levels replace any previously cached
    /// version for the same identity after the complete upload succeeds.
    fn sync_texture_levels(
        &mut self,
        key: TextureKey,
        dimensions: (u32, u32),
        format: TextureFormat3d,
        mips: &[&[i8]],
    ) -> Result<(), RenderError3d>;

    /// Retains only textures whose stable owner satisfies `live(owner)` (used after VM GC).
    fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool);

    /// Renders one fixed-function primitive batch.
    fn draw(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d>;

    /// Renders a single immediate-mode batch directly into a VM-owned logical framebuffer
    /// and optional IEEE-754 float-bit depth attachment (used by GLES 1.1 and Mascot Capsule).
    ///
    /// Load and store the supplied color and depth for this target. Depth rows
    /// have the color stride and cover the effective target clip. A screen
    /// can have extra color rows reserved for LCDUI. An independent bound pass
    /// remains active throughout this operation.
    fn draw_into(
        &mut self,
        target: RenderTarget3d,
        surface: &mut Surface,
        depth: Option<&mut [u32]>,
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d>;

    /// Ends the active 3D pass, optionally resolving logical 1x pixels into `dst_logical`.
    /// The target must match the active pass. A mismatched target or destination
    /// leaves the pass active for the correct resolve. `None` explicitly discards it.
    fn end_target(
        &mut self,
        target: RenderTarget3d,
        dst_logical: Option<&mut Surface>,
    ) -> Result<(), RenderError3d>;

    /// Discards all cached textures and any unresolved pass (e.g. checkpoint restore or GPU reset).
    fn invalidate_caches(&mut self);
}

/// Ordered operations on a screen whose authoritative color lives on the host.
/// All coordinates and input rasters are logical. The host keeps its published
/// frame separate from the raster modified by the guest.
pub trait ResidentScreen: Send {
    /// Opts in to command submission. The VM keeps CPU layers batched when
    /// this is false, and otherwise flushes them before offering a command.
    fn supports_2d_commands(&self) -> bool {
        false
    }

    /// Applies a logical command to the working raster. `cpu` supplies initial
    /// pixels if the host raster is invalid. `Ok(false)` leaves both working
    /// and published pixels unchanged so the caller can rasterize on the CPU.
    fn submit_2d(
        &mut self,
        _cpu: &Surface,
        _command: &crate::DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Applies a logical 2D command to a mutable offscreen image's HD GPU mirror.
    /// `cpu` seeds the mirror if not yet resident. `Ok(false)` leaves state valid
    /// so the caller can fall back to CPU rasterization.
    fn submit_offscreen_2d(
        &mut self,
        _owner: u64,
        _cpu: &Surface,
        _command: &crate::DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Composites a CPU-rasterized logical layer onto an HD offscreen image mirror.
    fn compose_offscreen(
        &mut self,
        _owner: u64,
        _cpu: &Surface,
        _layer: &Surface,
        _area: Rect,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }

    /// Blits a region of a resident HD offscreen image onto the HD working screen.
    fn blit_offscreen_to_screen(
        &mut self,
        _cpu: &Surface,
        _source_owner: u64,
        _source: Rect,
        _transform: crate::ImageTransform2d,
        _top_left: crate::Point,
        _clip: Rect,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Blits a region of one resident HD offscreen image onto another HD offscreen image.
    #[allow(clippy::too_many_arguments)]
    fn blit_offscreen_to_offscreen(
        &mut self,
        _dst_owner: u64,
        _dst_cpu: &Surface,
        _src_owner: u64,
        _source: Rect,
        _transform: crate::ImageTransform2d,
        _top_left: crate::Point,
        _clip: Rect,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Copies a `GameCanvas` HD backing surface directly onto the HD screen on GPU.
    fn flush_hd_game_buffer(
        &mut self,
        _cpu: &Surface,
        _owner: u64,
        _area: Rect,
        _during_paint: bool,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Resolves a resident HD offscreen surface back to its logical 1x CPU pixels.
    fn read_offscreen(
        &mut self,
        _owner: u64,
        _output: &mut Surface,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Discards the GPU HD mirror for a mutable offscreen image (CPU now owns it).
    fn invalidate_offscreen(&mut self, _owner: u64) {}

    /// Drops GPU HD mirrors for offscreen images reclaimed by VM GC.
    fn retain_offscreen(&mut self, _live: &mut dyn FnMut(u64) -> bool) {}

    fn compose(&mut self, cpu: &Surface, layer: &Surface, area: Rect) -> Result<(), RenderError3d>;
    fn flush_game_buffer(
        &mut self,
        cpu: &Surface,
        buffer: &Surface,
        area: Rect,
        during_paint: bool,
    ) -> Result<(), RenderError3d>;
    fn clear_color(
        &mut self,
        cpu: &Surface,
        area: Rect,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d>;
    fn clear_depth(&mut self, owner: u64, area: Rect, value: f32) -> Result<(), RenderError3d>;
    fn publish(&mut self, cpu: &Surface) -> Result<(), RenderError3d>;
    /// Returns false until the requested raster has been initialized.
    fn read(&mut self, output: &mut Surface, published: bool) -> Result<bool, RenderError3d>;
    /// Preserves a depth buffer before its GPU attachment is reused for a different owner.
    fn read_depth(&mut self, owner: u64, output: &mut [u32]) -> Result<(), RenderError3d>;
    /// CPU writes now own the working raster. The prior published frame remains valid.
    fn invalidate_color(&mut self);
    fn begin_3d(&mut self, cpu: &Surface, clip: Rect, depth: bool) -> Result<(), RenderError3d>;
    fn end_3d(&mut self, screen: RenderTarget3d) -> Result<(), RenderError3d>;
    fn draw_3d(
        &mut self,
        cpu: &Surface,
        depth: (u64, &[u32]),
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_func_and_defaults_match_fixed_function_expectations() {
        assert!(CompareFunc::Less.test_f32(0.4, 0.5));
        assert!(!CompareFunc::Less.test_f32(0.5, 0.5));
        assert!(CompareFunc::Lequal.test_f32(0.5, 0.5));
        assert!(!CompareFunc::Never.test_f32(0.0, 1.0));
        assert!(CompareFunc::Always.test_f32(1.0, 0.0));

        let state = PipelineState3d::default();
        assert_eq!(state.projection, IDENTITY_MATRIX);
        assert_eq!(state.model_view, IDENTITY_MATRIX);
        assert!(state.depth_test);
        assert!(state.depth_write);
        assert_eq!(state.depth_func, CompareFunc::Less);
        assert_eq!(state.color_write_mask, [true, true, true, true]);
        assert_eq!(state.light_count, 0);
        assert!(state.textures.iter().all(Option::is_none));
    }
}
