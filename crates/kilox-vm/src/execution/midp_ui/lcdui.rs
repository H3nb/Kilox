// SPDX-License-Identifier: GPL-3.0-only
//! Synchronous LCDUI image bindings on the VM-owned heap.

mod call;
mod dispatch;
mod draw;
mod image;

pub(in crate::execution) use call::{
    is_lcdui_object_class, stroke_constant, LcduiCall, LcduiFault,
};
pub(super) use image::png_error;
pub(in crate::execution) use image::{
    copy_image_allocation, encoded_image_allocation, graphics_error, named_image_allocation,
    region_image_allocation,
};
use image::{int, region};
