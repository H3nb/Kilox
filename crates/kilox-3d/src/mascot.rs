// SPDX-License-Identifier: GPL-3.0-only
//! Data and rendering inputs for Mascot Capsule Micro3D.

mod action;
mod bitmap;
mod model;
mod primitive;

pub use action::{evaluate_action_bones, evaluate_action_posture, Mtra};
pub use bitmap::Bitmap;
pub use model::{
    Mbac, BONE_WORDS, MODEL_FLAG_FLAT_MATERIALS, MODEL_FLAG_POLY_MATERIALS, MODEL_HEADER_WORDS,
};
pub use primitive::{
    prepare, prepare_model, ModelPosture, PreparedPrimitives, PrimitiveArrays, PrimitiveTexture,
};
