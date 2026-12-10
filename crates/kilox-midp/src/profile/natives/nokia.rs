// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for Nokia UI 1.1 `DirectUtils` and `DirectGraphics`,
//! backed directly by `kilox-graphics::nokia`.

pub(crate) mod device;
pub(crate) mod graphics;

pub(super) use device::{
    clipboard_copy, device_flash_lights, device_get_user_inactivity_time,
    device_reset_user_inactivity_time, device_set_lights, device_start_vibra, device_stop_vibra,
    multitouch_supported,
};
pub(in crate::profile::natives) use device::{device_backlight_level, record_user_activity};
pub(super) use graphics::{
    create_image, draw_image, draw_int_pixels, draw_short_pixels, draw_triangle, fill_polygon,
    get_alpha_component, get_int_pixels, get_short_pixels, set_argb_color,
};
