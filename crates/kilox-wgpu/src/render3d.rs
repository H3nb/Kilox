// SPDX-License-Identifier: MPL-2.0

mod draw;
mod geometry;
mod mipmap;
mod renderer;
mod rescale;
mod resident;
mod scale;
mod target;
mod target_ops;
mod textures;
mod uniform;

#[cfg(test)]
use kilox_host::{
    Clear3d, DrawBatch3d, PipelineState3d, Rect, RenderError3d, RenderTarget3d, Renderer3d,
    Surface, TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};
#[cfg(test)]
mod hd_tests;
#[cfg(test)]
mod resident_2d_ext_tests;
#[cfg(test)]
mod resident_2d_tests;
#[cfg(test)]
mod resident_sprite_tests;
#[cfg(test)]
mod resident_tests;
#[cfg(test)]
mod sdk_tests;
#[cfg(test)]
mod tests;

use crate::checked;
use renderer::{uniform_entry, upload_color};

pub(super) use renderer::Gpu;
#[allow(unused_imports)]
pub(crate) use renderer::{block_on, embedded_outline_slices};
pub use renderer::{TransferStats3d, WgpuRenderer3d};
pub use resident::PublishedScreen;
pub use scale::GPU_3D_ATTACHMENT_BUDGET_BYTES;
