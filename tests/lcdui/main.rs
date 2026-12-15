// SPDX-License-Identifier: GPL-3.0-only

mod alert_runtime_tests;
mod arc_drawing_tests;
mod bitmap_text_tests;
mod canvas_lifecycle_tests;
mod canvas_mode_tests;
mod canvas_pointer_tests;
mod canvas_runtime_tests;
mod canvas_size_dispatch_tests;
mod choice_group_tests;
mod device_lights_guest_tests;
mod form_command_tests;
mod form_runtime_tests;
mod game_canvas_tests;
mod graphics_blit_guest_tests;
mod graphics_drawing_guest_tests;
mod graphics_state_guest_tests;
mod graphics_tests;
mod image_drawing_tests;
mod image_region_factory_tests;
mod image_stream_tests;
mod lcdui_command_tests;
mod lcdui_guest_tests;
mod lcdui_widgets_tests;
mod line_drawing_tests;
mod midp_constants_tests;
mod midp_font_tests;
mod midp_list_tests;
mod named_image_tests;
mod nokia_category_tactile_tests;
mod nokia_font_tests;
mod nokia_graphics_tests;
mod nokia_text_editor_tests;
mod nokia_ui16_tests;
mod nokia_ui20_tests;
mod png_guest_tests;
mod png_image_tests;
mod presentation_tests;
mod raster_image_tests;
mod serial_thread_tests;
mod sprite_collision_tests;
mod sprite_layer_tests;
mod surface_tests;
mod text_field_runtime_tests;
mod triangle_drawing_tests;

fn midp_fixture_bundles() -> [kilox::execution::ClasslibBundle; 2] {
    [
        kilox::execution::ClasslibBundle::Cldc,
        kilox::midp_profile_bundle(),
    ]
}
