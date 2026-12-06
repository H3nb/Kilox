// SPDX-License-Identifier: GPL-3.0-only
//! Pixel expectations shared by software and GPU backend tests.
//! Include this module by path and pass a fresh renderer to each case.
//! Probes avoid subpixel coverage ties except for the shared-edge ownership check.

use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, Clear3d, CompareFunc, CullMode, DrawBatch3d, FilterMode,
    FogMode, FogState, PipelineState3d, Point, PrimitiveKind, Rect, RenderTarget3d, RenderTargetId,
    Renderer3d, Surface, TexEnvMode, TextureCoords3d, TextureFormat3d, TextureId, TextureKey,
    TextureUnitState, TextureUpload, Viewport3d, Winding, WrapMode,
};

const SIZE: u32 = 8;
const TARGET: RenderTarget3d = RenderTarget3d::Offscreen {
    id: RenderTargetId::LcduiImage(1),
    width: SIZE,
    height: SIZE,
};
const BLACK: u32 = 0xff00_0000;
const WHITE: u32 = 0xffff_ffff;
const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;
const TRIANGLE: [[f32; 3]; 3] = [[-1., -1., 0.], [1., -1., 0.], [-1., 1., 0.]];
const QUAD: [[f32; 3]; 4] = [[-1., -1., 0.], [1., -1., 0.], [-1., 1., 0.], [1., 1., 0.]];

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn full() -> Rect {
    rect(0, 0, SIZE, SIZE)
}

fn surface(color: u32) -> Surface {
    Surface::new(SIZE, SIZE, color).unwrap()
}

fn pixel(surface: &Surface, x: usize, y: usize) -> u32 {
    surface.pixels()[y * SIZE as usize + x]
}

fn assert_rounded(actual: u32, expected: u32) {
    // Float interpolation and fixed-point conversion can differ by one 8-bit step.
    for (got, want) in actual.to_be_bytes().into_iter().zip(expected.to_be_bytes()) {
        assert!(got.abs_diff(want) <= 1, "{actual:08x} != {expected:08x}");
    }
}

fn state() -> PipelineState3d {
    PipelineState3d {
        viewport: Viewport3d::full(SIZE, SIZE),
        depth_test: false,
        depth_write: false,
        ..PipelineState3d::default()
    }
}

fn batch(primitive: PrimitiveKind, positions: &[[f32; 3]], color: [u8; 4]) -> DrawBatch3d<'_> {
    DrawBatch3d {
        primitive,
        positions,
        position_w: None,
        normals: None,
        colors: None,
        default_color: color,
        tex_coords: [None; 2],
        indices: None,
    }
}

fn render(
    renderer: &mut dyn Renderer3d,
    state: &PipelineState3d,
    batch: &DrawBatch3d<'_>,
) -> Surface {
    let mut result = surface(BLACK);
    renderer
        .draw_into(TARGET, &mut result, None, full(), state, batch)
        .unwrap();
    result
}

pub fn geometry(renderer: &mut dyn Renderer3d) {
    let mut state = state();
    let triangle = batch(PrimitiveKind::Triangles, &TRIANGLE, [255; 4]);
    for (winding, cull, visible) in [
        (Winding::Ccw, CullMode::Back, true),
        (Winding::Cw, CullMode::Back, false),
        (Winding::Ccw, CullMode::Front, false),
        (Winding::Cw, CullMode::Front, true),
        (Winding::Ccw, CullMode::Both, false),
    ] {
        state.front_face = winding;
        state.cull_mode = cull;
        let image = render(renderer, &state, &triangle);
        assert_eq!(pixel(&image, 1, 6), if visible { WHITE } else { BLACK });
        assert_eq!(pixel(&image, 6, 1), BLACK);
    }
    state.cull_mode = CullMode::None;

    // Positive homogeneous scaling leaves window geometry unchanged (§2.10–2.11).
    let tiny = 1.0 / (1u32 << 30) as f32;
    let scaled = TRIANGLE.map(|v| v.map(|p| p * tiny));
    let positive = [tiny; 3];
    let mut scaled = batch(PrimitiveKind::Triangles, &scaled, [255; 4]);
    scaled.position_w = Some(&positive);
    assert_eq!(
        render(renderer, &state, &scaled),
        render(renderer, &state, &triangle)
    );
    for invalid in [
        [0.; 3],
        [-1.; 3],
        [1., f32::NAN, 1.],
        [1., 1., f32::INFINITY],
    ] {
        let mut singular = triangle;
        singular.position_w = Some(&invalid);
        assert!(render(renderer, &state, &singular)
            .pixels()
            .iter()
            .all(|p| *p == BLACK));
    }
    let mixed = [[-0.25, -0.75, 0.], [0.25, -0.75, 0.], [0., 2., -1.]];
    let mut crossing = batch(PrimitiveKind::Triangles, &mixed, [255; 4]);
    crossing.position_w = Some(&[1., 1., -1.]);
    let image = render(renderer, &state, &crossing);
    // Near plane hits both sides 1/3 of the way to the negative-W vertex.
    // Dividing there gives an upper edge at NDC y=1/2 and x in [-1/2,1/2].
    assert_eq!(pixel(&image, 3, 3), WHITE);
    assert_eq!(pixel(&image, 3, 0), BLACK);
    assert_eq!(pixel(&image, 6, 3), BLACK);

    let ws = [1., 2., 4.];
    let positions = std::array::from_fn::<_, 3, _>(|i| TRIANGLE[i].map(|p| p * ws[i]));
    let mut colors = batch(PrimitiveKind::Triangles, &positions, [255; 4]);
    colors.position_w = Some(&ws);
    colors.colors = Some(&[[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
    state.perspective_correction = true;
    // At (1.5,6.5) screen barycentrics are (10,3,3)/16. Weight by 1/W
    // and renormalize to (40,6,3)/49 (§3.5.1 equation 3.6).
    assert_rounded(pixel(&render(renderer, &state, &colors), 1, 6), 0xffd0_1f10);

    // Vertex B is clipped at the near plane halfway across the projected
    // edge. Affine colors at the probe keep the original (10,3,3)/16 weights.
    let clipped_positions = [[-1., -1., 0.], [2., -2., -4.], [-1., 1., 0.]];
    colors.positions = &clipped_positions;
    colors.position_w = Some(&[1., 2., 1.]);
    state.perspective_correction = false;
    assert_rounded(pixel(&render(renderer, &state, &colors), 1, 6), 0xff9f_3030);
    state.perspective_correction = true;

    let mut flat = triangle;
    flat.colors = Some(&[[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
    state.shading = kilox_host::ShadingMode::Flat;
    assert_eq!(pixel(&render(renderer, &state, &flat), 1, 6), BLUE);
    state.shading = kilox_host::ShadingMode::Smooth;

    // Complementary halves own each pixel once, including their common diagonal.
    state.blend = Some(BlendFunc::simple(
        BlendFactor::One,
        BlendFactor::One,
        BlendEquation::Add,
    ));
    let quad = batch(PrimitiveKind::TriangleStrip, &QUAD, [64, 0, 0, 255]);
    assert!(render(renderer, &state, &quad)
        .pixels()
        .iter()
        .all(|p| *p == 0xff40_0000));
}

pub fn lines(renderer: &mut dyn Renderer3d) {
    let mut state = state();
    state.cull_mode = CullMode::Both;
    let line = [[-0.5, -0.125, 0.], [1., 0.125, -1.]];
    let mut line = batch(PrimitiveKind::Lines, &line, [255; 4]);
    line.position_w = Some(&[1., -1.]);
    let image = render(renderer, &state, &line);
    assert_eq!(pixel(&image, 2, 4), WHITE);
    assert_eq!(pixel(&image, 5, 4), BLACK);
    // Lines/loops use native pixel coverage; choose interior probes away from endpoints.
    let square = [
        [-0.625, 0.625, 0.],
        [0.625, 0.625, 0.],
        [0.625, -0.625, 0.],
        [-0.625, -0.625, 0.],
    ];
    let mut indexed = batch(PrimitiveKind::LineStrip, &square, [255; 4]);
    indexed.indices = Some(&[0, 1, 2, 3]);
    for primitive in [PrimitiveKind::LineStrip, PrimitiveKind::LineLoop] {
        indexed.primitive = primitive;
        let image = render(renderer, &state, &indexed);
        assert_eq!(pixel(&image, 3, 1), WHITE);
        assert_eq!(pixel(&image, 6, 3), WHITE);
        assert_eq!(pixel(&image, 3, 6), WHITE);
        assert_eq!(
            pixel(&image, 1, 3),
            if primitive == PrimitiveKind::LineLoop {
                WHITE
            } else {
                BLACK
            }
        );
    }
    let point = batch(PrimitiveKind::Points, &[[0.125, -0.125, 0.]], [255; 4]);
    let image = render(renderer, &state, &point);
    assert_eq!(pixel(&image, 4, 4), WHITE);
    assert_eq!(image.pixels().iter().filter(|&&p| p != BLACK).count(), 1);
}

pub fn fragments(renderer: &mut dyn Renderer3d) {
    let mut state = state();
    let mut image = surface(BLACK);
    renderer
        .begin_target(TARGET, full(), true, Some(&image))
        .unwrap();
    let viewport = Viewport3d {
        x: 2,
        y: 2,
        ..Viewport3d::full(4, 4)
    };
    renderer
        .clear(
            Clear3d {
                color: Some(BLUE),
                depth: Some(1.),
                ..Clear3d::default()
            },
            viewport,
            Some(rect(3, 1, 4, 3)),
        )
        .unwrap();
    renderer.end_target(TARGET, Some(&mut image)).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(
                pixel(&image, x, y),
                if (3..6).contains(&x) && (2..4).contains(&y) {
                    BLUE
                } else {
                    BLACK
                }
            );
        }
    }
    state.viewport = viewport;
    state.scissor = Some(rect(3, 1, 4, 3));
    let image = render(
        renderer,
        &state,
        &batch(PrimitiveKind::TriangleStrip, &QUAD, [255; 4]),
    );
    assert_eq!(pixel(&image, 3, 2), WHITE);
    assert_eq!(pixel(&image, 2, 2), BLACK);
    assert_eq!(pixel(&image, 3, 4), BLACK);
    state.viewport = Viewport3d::full(SIZE, SIZE);
    state.scissor = None;

    let near = QUAD.map(|[x, y, _]| [x, y, -0.5]);
    let far = QUAD.map(|[x, y, _]| [x, y, 0.5]);
    let mut color = surface(BLACK);
    let mut depth = [1.0f32.to_bits(); (SIZE * SIZE) as usize];
    let mut draw = |state: &PipelineState3d, batch: &DrawBatch3d<'_>| {
        renderer
            .draw_into(TARGET, &mut color, Some(&mut depth), full(), state, batch)
            .unwrap();
        pixel(&color, 3, 4)
    };
    state.depth_test = true;
    state.depth_func = CompareFunc::Less;
    state.depth_write = true;
    state.alpha_test = Some((CompareFunc::Greater, 0.5));
    assert_eq!(
        draw(
            &state,
            &batch(PrimitiveKind::TriangleStrip, &near, [255, 0, 0, 127])
        ),
        BLACK
    );
    state.alpha_test = None;
    assert_eq!(
        draw(
            &state,
            &batch(PrimitiveKind::TriangleStrip, &far, [0, 0, 255, 255])
        ),
        BLUE
    );
    state.depth_write = false;
    assert_eq!(
        draw(
            &state,
            &batch(PrimitiveKind::TriangleStrip, &near, [255, 0, 0, 255])
        ),
        RED
    );
    let far_green = batch(PrimitiveKind::TriangleStrip, &far, [0, 255, 0, 255]);
    assert_eq!(draw(&state, &far_green), RED);
    state.polygon_offset_units = -4.;
    assert_eq!(draw(&state, &far_green), GREEN);
    state.polygon_offset_units = 0.;
    state.depth_func = CompareFunc::Gequal;
    state.color_write_mask = [false, true, true, false];
    assert_eq!(
        draw(
            &state,
            &batch(PrimitiveKind::TriangleStrip, &far, [255, 0, 255, 128])
        ),
        BLUE
    );
    assert_eq!(depth[35], 0.75f32.to_bits());

    state.depth_test = false;
    state.color_write_mask = [true; 4];
    state.alpha_test = Some((CompareFunc::Equal, 0.5));
    let alpha_half = batch(PrimitiveKind::TriangleStrip, &QUAD, [255, 255, 255, 128]);
    assert_eq!(
        pixel(&render(renderer, &state, &alpha_half), 3, 4),
        0x80ff_ffff
    );
    state.alpha_test = None;
    state.color_write_mask = [true, false, true, false];
    state.blend = Some(BlendFunc::ALPHA);
    let mut mixed = surface(0x4014_2850);
    renderer
        .draw_into(
            TARGET,
            &mut mixed,
            None,
            full(),
            &state,
            &batch(PrimitiveKind::TriangleStrip, &QUAD, [200, 160, 40, 128]),
        )
        .unwrap();
    // Source and destination weighted by 128/255 and 127/255 respectively.
    assert_rounded(pixel(&mixed, 3, 4), 0x406e_283c);
}

pub fn fog(renderer: &mut dyn Renderer3d) {
    let mut state = state();
    let at_z_two = QUAD.map(|[x, y, _]| [x, y, -2.]);
    state.projection[10] = 0.;
    for (mode, factor) in [
        (FogMode::Linear { start: 1., end: 3. }, 0.5),
        (FogMode::Exp { density: 0.5 }, (-1.0f64).exp()),
        (FogMode::Exp2 { density: 0.25 }, (-0.25f64).exp()),
    ] {
        state.fog = Some(FogState {
            mode,
            color: [0., 0., 1., 0.],
        });
        let image = render(
            renderer,
            &state,
            &batch(
                PrimitiveKind::TriangleStrip,
                &at_z_two,
                [255, 255, 255, 128],
            ),
        );
        let channel = (factor * 255.).round() as u32;
        assert_rounded(
            pixel(&image, 3, 4),
            0x8000_00ff | channel << 16 | channel << 8,
        );
    }
    state.fog = Some(FogState {
        mode: FogMode::Linear {
            start: 0.,
            end: 2e-13,
        },
        color: [0., 0., 1., 0.],
    });
    let near_eye = QUAD.map(|[x, y, _]| [x, y, -1e-13]);
    let white = batch(PrimitiveKind::TriangleStrip, &near_eye, [255; 4]);
    assert_rounded(pixel(&render(renderer, &state, &white), 3, 4), 0xff80_80ff);
}

pub fn textures(renderer: &mut dyn Renderer3d) {
    let key = TextureKey {
        id: TextureId::Gles { levels: 1 },
        version: 0,
    };
    renderer
        .sync_texture(TextureUpload {
            key,
            width: 2,
            height: 1,
            format: TextureFormat3d::Rgba32,
            pixels: &[255, 0, 0, 255, 0, 0, 255, 255],
            generate_mipmaps: false,
        })
        .unwrap();
    let mut unit = TextureUnitState::new(key);
    unit.env_mode = TexEnvMode::Replace;
    let mut state = state();
    let mut quad = batch(PrimitiveKind::TriangleStrip, &QUAD, [255, 0, 0, 128]);
    for (wrap, filter, u, expected) in [
        (WrapMode::Repeat, FilterMode::Nearest, -0.125, BLUE),
        (WrapMode::Clamp, FilterMode::Nearest, -0.125, RED),
        (WrapMode::Repeat, FilterMode::Linear, 0.0, 0xff80_0080),
        (WrapMode::Clamp, FilterMode::Linear, 0.0, RED),
    ] {
        unit.wrap_s = wrap;
        unit.mag_filter = filter;
        state.textures[0] = Some(unit);
        quad.tex_coords[0] = Some(TextureCoords3d::Constant([u, 0.5, 1.]));
        assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), expected);
    }

    let key = TextureKey { version: 1, ..key };
    renderer
        .sync_texture(TextureUpload {
            key,
            width: 1,
            height: 1,
            format: TextureFormat3d::Rgba32,
            pixels: &[0, 255, 0, 128],
            generate_mipmaps: false,
        })
        .unwrap();
    unit.texture = key;
    for (mode, expected) in [
        (TexEnvMode::Replace, 0x8000_ff00),
        (TexEnvMode::Modulate, 0x4000_0000),
        (TexEnvMode::Decal, 0x807f_8000),
        (TexEnvMode::Blend, 0x40ff_0000),
        (TexEnvMode::Add, 0x40ff_ff00),
    ] {
        unit.env_mode = mode;
        state.textures[0] = Some(unit);
        assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), expected);
    }

    let key = TextureKey { version: 2, ..key };
    quad.default_color = [255; 4];
    let base = [-1i8, 0, 0].repeat(16);
    let level1 = [0i8, -1, 0].repeat(8);
    let level2 = [0i8, 0, -1].repeat(4);
    let level3 = [-1i8, -1, 0].repeat(2);
    let level4 = [-1i8, -1, -1];
    renderer
        .sync_texture_levels(
            key,
            (16, 1),
            TextureFormat3d::Rgb24,
            &[&base, &level1, &level2, &level3, &level4],
        )
        .unwrap();
    unit = TextureUnitState::new(key);
    unit.env_mode = TexEnvMode::Replace;
    unit.min_filter = FilterMode::NearestMipmapNearest;
    // Q depends on the third input coordinate. For f=x/8, s'/q' =
    // 2.5f/(1+3f). Equation 3.14 gives rho=5/(1+3f)^2.
    unit.matrix[11] = 3.;
    state.textures[0] = Some(unit);
    quad.tex_coords[0] = Some(TextureCoords3d::Uvr(&[
        [0., 0., 0.],
        [2.5, 0., 1.],
        [0., 0., 0.],
        [2.5, 0., 1.],
    ]));
    let image = render(renderer, &state, &quad);
    assert_eq!(pixel(&image, 0, 4), BLUE);
    assert_eq!(pixel(&image, 6, 4), RED);

    // Affine rho=2 and 4 select authored levels 1 and 2 exactly.
    unit.matrix[11] = 0.;
    state.textures[0] = Some(unit);
    for (u, expected) in [(1., GREEN), (2., BLUE)] {
        let coords = [[0., 0.], [u, 0.], [0., 0.], [u, 0.]];
        let affine = DrawBatch3d {
            tex_coords: [Some(TextureCoords3d::Uv(&coords)), None],
            ..quad
        };
        assert_eq!(pixel(&render(renderer, &state, &affine), 3, 4), expected);
    }

    // A horizontal line spans six pixels with ds=1, so rho=16/6 and
    // nearest mip filtering selects level 1 away from endpoint coverage.
    let mut line = batch(
        PrimitiveKind::Lines,
        &[[-0.75, 0.125, 0.], [0.75, 0.125, 0.]],
        [255; 4],
    );
    line.tex_coords[0] = Some(TextureCoords3d::Uv(&[[0., 0.], [1., 0.]]));
    assert_eq!(pixel(&render(renderer, &state, &line), 3, 3), GREEN);
}

/// Independently calculated lighting and toon results shared by both backends.
pub fn lights(renderer: &mut dyn Renderer3d) {
    use kilox_host::{Light3d, LightKind, Material3d, ShadingMode};

    let mut state = state();
    state.lighting_enabled = true;
    state.global_ambient = [0.; 4];
    state.material = Material3d {
        diffuse: [1., 0., 0., 0.8],
        ..Default::default()
    };
    let p = [[0.25, -0.25, -1.]];
    let mut point = batch(PrimitiveKind::Points, &p, [0, 255, 0, 127]);
    point.position_w = Some(&[2.]);
    let draw_point = |renderer: &mut dyn Renderer3d, state: &PipelineState3d| {
        pixel(&render(renderer, state, &point), 4, 4)
    };

    // Cartesian eye point (.125,-.125,-.5) and positional light (.125,-.125,1).
    // At distance 1.5 the attenuation denominator is .5 + 1.5 + 2*1.5^2 = 6.5.
    state.light_count = 1;
    state.lights[0] = Light3d {
        kind: LightKind::Point,
        position: [0.25, -0.25, 2., 2.],
        attenuation: [0.5, 1., 2.],
        ..Light3d::default()
    };
    assert_rounded(draw_point(renderer, &state), 0xcc27_0000);
    state.lights[0].kind = LightKind::Spot;
    state.lights[0].spot_direction = [3.0f32.sqrt() * 0.5, 0., -0.5];
    state.lights[0].spot_cutoff_deg = 89.;
    state.lights[0].spot_exponent = 2.;
    // cos(60 degrees)^2 is one quarter, applied after distance attenuation.
    assert_rounded(draw_point(renderer, &state), 0xcc0a_0000);
    state.lights[0].spot_cutoff_deg = 45.;
    assert_eq!(draw_point(renderer, &state), 0xcc00_0000);
    state.lights[0].kind = LightKind::Directional;
    assert_eq!(draw_point(renderer, &state), 0xcc00_0000);

    // Pass zero, one, and eight contributions through the same uniform layout.
    state.lights.fill(Light3d {
        kind: LightKind::Ambient,
        ambient: [0.125, 0., 0., 1.],
        ..Default::default()
    });
    state.material.ambient = [0.5, 0., 0., 1.];
    state.material.emissive = [0., 0., 0.25, 1.];
    state.light_count = 8;
    assert_rounded(draw_point(renderer, &state), 0xcc80_0040);
    state.color_material = true;
    state.global_ambient = [0., 0.5, 0., 1.];
    assert_rounded(draw_point(renderer, &state), 0x7f00_8040);

    state.color_material = false;
    state.global_ambient = [0.; 4];
    state.material = Material3d {
        diffuse: [1., 0., 0., 1.],
        specular: [0., 1., 0., 1.],
        shininess: 4.,
        ..Default::default()
    };
    state.light_count = 1;
    state.lights[0] = Light3d::default();
    assert_rounded(draw_point(renderer, &state), 0xffff_ff00);
    state.local_viewer = true;
    // cos(half angle)^4 = ((1 + normal dot V) / 2)^2.
    let cos_eye = 0.5f32 / (0.5f32 * 0.5 + 2.0 * 0.125 * 0.125).sqrt();
    let spec = (((1.0 + cos_eye) * 0.5).powi(2) * 255.0).round() as u32;
    assert_rounded(draw_point(renderer, &state), 0xffff_0000 | (spec << 8));

    state.local_viewer = false;
    state.material.specular = [0.; 4];
    let mut quad = batch(PrimitiveKind::TriangleStrip, &QUAD, [255; 4]);
    quad.normals = Some(&[[0., 0., 0.5]; 4]);
    state.normalize_normals = false;
    assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), 0xff80_0000);
    state.normalize_normals = true;
    assert_eq!(pixel(&render(renderer, &state, &quad), 3, 4), RED);
    state.two_sided_lighting = true;
    state.front_face = Winding::Cw;
    assert_eq!(pixel(&render(renderer, &state, &quad), 3, 4), BLACK);
    state.front_face = Winding::Ccw;

    state.shading = ShadingMode::Toon {
        threshold: 0.75,
        high: 0.8,
        low: 0.2,
    };
    assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), 0xffcc_0000);
    state.normalize_normals = false;
    assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), 0xff33_0000);
}

pub fn second_texture(renderer: &mut dyn Renderer3d) {
    use kilox_host::TexGenMode;
    let base = TextureKey {
        id: TextureId::Gles { levels: 10 },
        version: 0,
    };
    let sphere = TextureKey {
        id: TextureId::Mascot {
            bitmap: 11,
            color_key: false,
        },
        version: 0,
    };
    for (key, width, pixels) in [
        (base, 1, &[255, 0, 0, 128][..]),
        (sphere, 2, &[0, 255, 0, 255, 0, 0, 255, 255][..]),
    ] {
        renderer
            .sync_texture(TextureUpload {
                key,
                width,
                height: 1,
                pixels,
                format: TextureFormat3d::Rgba32,
                generate_mipmaps: false,
            })
            .unwrap();
    }
    let mut unit0 = TextureUnitState::new(base);
    unit0.env_mode = TexEnvMode::Replace;
    let mut unit1 = TextureUnitState::new(sphere);
    unit1.tex_gen = TexGenMode::SphereMap;
    unit1.wrap_s = WrapMode::Clamp;
    unit1.env_color = [0., 1., 1., 1.];
    let mut state = state();
    let mut quad = batch(PrimitiveKind::TriangleStrip, &QUAD, [255; 4]);
    quad.normals = Some(&[[1., 0., 0.]; 4]);
    quad.tex_coords[1] = Some(TextureCoords3d::Constant([0., 0., 1.])); // ignored by texgen
    for (mode, expected) in [
        (TexEnvMode::Replace, BLUE),
        (TexEnvMode::Decal, 0x8000_00ff),
        (TexEnvMode::Modulate, 0x8000_0000),
        (TexEnvMode::Add, 0x80ff_00ff),
        (TexEnvMode::Blend, 0x80ff_00ff),
    ] {
        unit1.env_mode = mode;
        state.textures = [Some(unit0), Some(unit1)];
        assert_rounded(pixel(&render(renderer, &state, &quad), 3, 4), expected);
    }
    // Reversing S maps the +X normal to the first texel. Unit one can act alone.
    unit1.env_mode = TexEnvMode::Replace;
    unit1.matrix[0] = -1.;
    unit1.matrix[12] = 1.;
    state.textures = [None, Some(unit1)];
    assert_eq!(pixel(&render(renderer, &state, &quad), 3, 4), GREEN);
}

pub fn polygon_slope(renderer: &mut dyn Renderer3d) {
    let mut state = state();
    state.depth_test = true;
    state.depth_write = true;
    let mut depth = [1.0f32.to_bits(); (SIZE * SIZE) as usize];
    let mut image = surface(BLACK);
    let tilted = QUAD.map(|[x, y, _]| [x, y, if x < 0. { 0. } else { 0.5 }]);
    let quad = batch(PrimitiveKind::TriangleStrip, &tilted, [255, 0, 0, 255]);
    state.polygon_offset_factor = -2.;
    renderer
        .draw_into(TARGET, &mut image, Some(&mut depth), full(), &state, &quad)
        .unwrap();
    assert_eq!(pixel(&image, 3, 4), RED);
    // Fragment center x=3.5, slope 1/32 and bias -1/16.
    let expected = 0.5 + 3.5 / 32.0 - 1.0 / 16.0;
    assert!((f32::from_bits(depth[35]) - expected).abs() < 1e-6);
}

pub fn mascot_blending_and_colorkey(renderer: &mut dyn Renderer3d) {
    let tex_a = TextureKey {
        id: TextureId::Mascot {
            bitmap: 201,
            color_key: true,
        },
        version: 0,
    };
    let tex_b = TextureKey {
        id: TextureId::Mascot {
            bitmap: 202,
            color_key: false,
        },
        version: 0,
    };
    // 2x1 color-key texture: left texel transparent (alpha 0), right texel solid red.
    renderer
        .sync_texture(TextureUpload {
            key: tex_a,
            width: 2,
            height: 1,
            pixels: &[0, 0, 0, 0, 200, 0, 0, 255],
            format: TextureFormat3d::Rgba32,
            generate_mipmaps: false,
        })
        .unwrap();
    // 1x1 opaque green texture for additive/subtractive blending.
    renderer
        .sync_texture(TextureUpload {
            key: tex_b,
            width: 1,
            height: 1,
            pixels: &[0, 100, 0, 255],
            format: TextureFormat3d::Rgba32,
            generate_mipmaps: false,
        })
        .unwrap();

    let mut image = surface(0xff10_2040);
    let mut depth = [1.0f32.to_bits(); (SIZE * SIZE) as usize];
    let uv = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]];
    let mut quad = batch(PrimitiveKind::TriangleStrip, &QUAD, [255; 4]);
    quad.tex_coords[0] = Some(TextureCoords3d::Uv(&uv));

    // Pass 1: Color-keyed quad — left half keeps background 0xff10_2040, right half draws red.
    let mut st = state();
    st.depth_test = true;
    st.depth_write = true;
    st.alpha_test = Some((CompareFunc::Greater, 0.0));
    let mut u0 = TextureUnitState::new(tex_a);
    u0.wrap_s = WrapMode::Clamp;
    u0.wrap_t = WrapMode::Clamp;
    st.textures = [Some(u0), None];
    renderer
        .draw_into(TARGET, &mut image, Some(&mut depth), full(), &st, &quad)
        .unwrap();
    assert_eq!(pixel(&image, 1, 4), 0xff10_2040);
    assert_eq!(pixel(&image, 6, 4), 0xffc8_0000);

    // Pass 2: Additive blend (PATTR_BLEND_ADD) with depth_write=false adds green onto both halves.
    st.alpha_test = None;
    st.depth_write = false;
    st.depth_func = CompareFunc::Lequal;
    st.textures = [Some(TextureUnitState::new(tex_b)), None];
    st.blend = Some(BlendFunc {
        src_alpha: BlendFactor::Zero,
        dst_alpha: BlendFactor::One,
        ..BlendFunc::simple(BlendFactor::One, BlendFactor::One, BlendEquation::Add)
    });
    renderer
        .draw_into(TARGET, &mut image, Some(&mut depth), full(), &st, &quad)
        .unwrap();
    assert_rounded(pixel(&image, 1, 4), 0xff10_8440);
    assert_rounded(pixel(&image, 6, 4), 0xffc8_6400);

    // Pass 3: Subtractive blend (PATTR_BLEND_SUB = ReverseSubtract) subtracts green back out.
    st.blend = Some(BlendFunc {
        src_alpha: BlendFactor::Zero,
        dst_alpha: BlendFactor::One,
        ..BlendFunc::simple(
            BlendFactor::One,
            BlendFactor::One,
            BlendEquation::ReverseSubtract,
        )
    });
    renderer
        .draw_into(TARGET, &mut image, Some(&mut depth), full(), &st, &quad)
        .unwrap();
    assert_rounded(pixel(&image, 1, 4), 0xff10_2040);
    assert_rounded(pixel(&image, 6, 4), 0xffc8_0000);
}
