// SPDX-License-Identifier: GPL-3.0-only
//! Data and rendering inputs for Mascot Capsule Micro3D.

mod bitmap;
mod model;
mod primitive;

pub use bitmap::Bitmap;
pub use model::Mbac;
pub use primitive::{
    prepare, prepare_model, PreparedPrimitives, PrimitiveArrays, PrimitiveTexture,
};
