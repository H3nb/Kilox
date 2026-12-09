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

mod pipeline;
mod texture;
mod traits;

pub use pipeline::{
    BackgroundBlit, BackgroundRepeat, BlendEquation, BlendFactor, BlendFunc, Clear3d, CompareFunc,
    CullMode, DrawBatch3d, FogMode, FogState, Light3d, LightKind, Material3d, PipelineState3d,
    PrimitiveKind, ShadingMode, Winding,
};
pub use texture::{
    FilterMode, TexEnvMode, TexGenMode, TextureCoords3d, TextureFormat3d, TextureId, TextureKey,
    TextureUnitState, TextureUpload, Viewport3d, WrapMode,
};
pub use traits::{Renderer3d, ResidentScreen};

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
