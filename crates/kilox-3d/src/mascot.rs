// SPDX-License-Identifier: GPL-3.0-only
//! Data and rendering inputs for Mascot Capsule Micro3D.

mod bitmap;
mod primitive;

pub use bitmap::Bitmap;
pub use primitive::{prepare, PreparedPrimitives, PrimitiveArrays, PrimitiveTexture};
