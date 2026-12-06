// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/fixed_function.rs"]
mod fixed_function;

use kilox_3d::SoftwareRenderer3d;

#[test]
fn homogeneous_clipping_winding_and_interpolation() {
    fixed_function::geometry(&mut SoftwareRenderer3d::new());
    fixed_function::lines(&mut SoftwareRenderer3d::new());
}

#[test]
fn viewport_scissor_clear_and_fragment_operations() {
    fixed_function::fragments(&mut SoftwareRenderer3d::new());
    fixed_function::fog(&mut SoftwareRenderer3d::new());
    fixed_function::polygon_slope(&mut SoftwareRenderer3d::new());
}

#[test]
fn sampler_and_projective_mipmaps() {
    fixed_function::textures(&mut SoftwareRenderer3d::new());
    fixed_function::second_texture(&mut SoftwareRenderer3d::new());
}

#[test]
fn vertex_lighting_and_toon_bands() {
    fixed_function::lights(&mut SoftwareRenderer3d::new());
    fixed_function::mascot_blending_and_colorkey(&mut SoftwareRenderer3d::new());
}

/// ES 1.1 section 3.4.1 uses half-open segments. The strip's shared
/// pixel must see the additive blend exactly once.
#[test]
fn software_line_strip_owns_shared_endpoint_once() {
    use kilox_host::{
        BlendEquation, BlendFactor, BlendFunc, DrawBatch3d, PipelineState3d, Point, PrimitiveKind,
        Rect, RenderTarget3d, Renderer3d, Surface, Viewport3d,
    };
    let mut image = Surface::new(8, 8, 0xff00_0000).unwrap();
    let target = RenderTarget3d::Screen {
        width: 8,
        height: 8,
    };
    let clip = Rect {
        origin: Point { x: 0, y: 0 },
        width: 8,
        height: 8,
    };
    let state = PipelineState3d {
        viewport: Viewport3d::full(8, 8),
        blend: Some(BlendFunc::simple(
            BlendFactor::One,
            BlendFactor::One,
            BlendEquation::Add,
        )),
        ..Default::default()
    };
    let batch = DrawBatch3d {
        primitive: PrimitiveKind::LineStrip,
        positions: &[[-0.625, 0.625, 0.], [0.625, 0.625, 0.], [0.625, -0.625, 0.]],
        position_w: None,
        normals: None,
        colors: None,
        default_color: [64, 0, 0, 255],
        tex_coords: [None; 2],
        indices: None,
    };
    SoftwareRenderer3d::new()
        .draw_into(target, &mut image, None, clip, &state, &batch)
        .unwrap();
    assert_eq!(image.pixels()[8 + 6], 0xff40_0000);
    assert_eq!(image.pixels()[6 * 8 + 6], 0xff00_0000);
    assert_eq!(
        image.pixels().iter().filter(|&&p| p == 0xff40_0000).count(),
        10
    );
}
