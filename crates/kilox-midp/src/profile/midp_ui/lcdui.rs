// SPDX-License-Identifier: GPL-3.0-only
//! Synchronous LCDUI image bindings on the VM-owned heap.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod call;
pub(crate) mod dispatch;
pub(crate) mod dispatch_draw;
pub(crate) mod draw;
pub(crate) mod image;

pub(crate) use call::{is_lcdui_object_class, stroke_constant, LcduiCall};
pub(super) use image::png_error;
pub(crate) use image::{
    copy_image_allocation, encoded_image_allocation, graphics_error, named_image_allocation,
    region_image_allocation,
};
use image::{int, region};
