// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room, pure-Rust 3D software rasterizer and fixed-function math for Kilox.
//!
//! `SoftwareRenderer3d` is the default, deterministic, `#![forbid(unsafe_code)]`
//! implementation of [`kilox_host::Renderer3d`]. Desktop and mobile hosts can
//! swap in GPU backends (`wgpu`, Vulkan, DX12, Metal, OpenGL ES 3.x) implementing
//! the exact same trait for HD internal resolutions and post-processing shaders.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod clip;
mod lighting;
pub mod mascot;
pub mod math;
mod raster;
mod software;
mod texture;

pub use software::SoftwareRenderer3d;
