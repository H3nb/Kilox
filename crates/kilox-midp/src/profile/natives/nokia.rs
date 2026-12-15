// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for Nokia UI 1.1 `DirectUtils` and `DirectGraphics`,
//! backed directly by `kilox-graphics::nokia`.

pub(crate) mod device;
pub(crate) mod graphics;

pub(super) use device::{
    clipboard_copy, device_flash_lights, device_get_user_inactivity_time,
    device_reset_user_inactivity_time, device_set_lights, device_start_vibra, device_stop_vibra,
    frame_animator_now_millis, frame_animator_schedule_tick, lcdui_is_display_active,
    lcdui_is_foreground_available, multitouch_supported, orientation_get_display,
    orientation_set_app, overlay_get_parent_viewport, overlay_get_screen_size,
    overlay_is_parent_shown, overlay_request_repaint, overlay_set_active, schedule_gesture_timer,
    tactile_direct_feedback, tactile_is_supported,
};
pub(crate) use device::{device_backlight_level, record_user_activity};
pub(super) use graphics::{
    create_image, create_image_from_bytes, draw_byte_pixels, draw_image, draw_int_pixels,
    draw_polygon, draw_short_pixels, draw_triangle, fill_polygon, get_alpha_component,
    get_byte_pixels, get_font, get_int_pixels, get_short_pixels, set_argb_color,
};
