// SPDX-License-Identifier: GPL-3.0-only
//! GPU presentation and fixed-function rendering for logical and HD targets.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod geometry;
mod render3d;

pub use geometry::Viewport;
#[cfg(test)]
use kilox_host::Surface;
pub use render3d::{
    PublishedScreen, TransferStats3d, WgpuRenderer3d, GPU_3D_ATTACHMENT_BUDGET_BYTES,
};
pub use wgpu;

/// Decompressed subsetted Fira Sans Regular and Fira Mono Regular TTF slices
/// (SIL OFL 1.1) shared with desktop UI frontends so `egui` avoids pulling in
/// `epaint_default_fonts` (`Ubuntu-font-1.0`).
pub fn embedded_ui_fonts() -> Option<(&'static [u8], &'static [u8])> {
    let slices = render3d::embedded_outline_slices()?;
    Some((slices[0], slices[4]))
}

mod presenter;
use presenter::{checked, SOURCE_FORMAT};
#[cfg(test)]
mod tests;
pub use presenter::{
    create_instance, create_instance_with, request_device, supports_format, Effect,
    PresentationError, Presenter, Sampling,
};
