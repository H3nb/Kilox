// SPDX-License-Identifier: GPL-3.0-only
//! Synchronous LCDUI image bindings on the VM-owned heap.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod call;
pub(crate) mod dispatch;
pub(crate) mod dispatch_draw;
pub(crate) mod draw;
pub(crate) mod image;

pub(crate) use call::{is_lcdui_object_class, LcduiCall};
pub(crate) use image::{
    copy_image_allocation, encoded_image_allocation, encoded_image_dimensions,
    encoded_image_source, graphics_error, named_image_allocation, png_error,
    region_image_allocation,
};
use image::{int, region};
