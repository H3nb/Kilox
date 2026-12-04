// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral 2D CPU graphics rasterizer, PNG decoder, bitmap text, and Nokia graphics.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub(crate) use kilox_host::surface;

pub mod graphics;
pub use graphics::*;
