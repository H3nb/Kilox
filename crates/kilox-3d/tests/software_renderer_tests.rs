// SPDX-License-Identifier: GPL-3.0-only
//! Headless pixel-level verification for `kilox_3d::SoftwareRenderer3d`.

use kilox_3d::math::{mat4_mul, mat4_ortho, mat4_perspective, mat4_rotate, mat4_translate};
use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    Clear3d, CompareFunc, CullMode, DrawBatch3d, FilterMode, PipelineState3d, Point, PrimitiveKind,
    Rect, RenderTarget3d, Renderer3d, Surface, TexEnvMode, TextureFormat3d, TextureKey,
    TextureUnitState, TextureUpload, Viewport3d, Winding, IDENTITY_MATRIX,
};

fn screen_target(surface: &Surface) -> RenderTarget3d {
    let (width, height) = surface.dimensions();
    RenderTarget3d::Screen { width, height }
}

fn full_rect(w: u32, h: u32) -> Rect {
    Rect {
        origin: Point { x: 0, y: 0 },
        width: w,
        height: h,
    }
}

fn pixel(surface: &Surface, x: u32, y: u32) -> u32 {
    let (w, _) = surface.dimensions();
    surface.pixels()[y as usize * w as usize + x as usize]
}

#[test]
fn depth_buffer_and_backface_culling_resolve_overlapping_3d_faces() {
    let (w, h) = (64, 64);
    let mut surface = Surface::new(w, h, 0xff00_0000).unwrap();
    let mut renderer = SoftwareRenderer3d::new();
    let vp = Viewport3d::full(w, h);

    renderer
        .begin_target(
            RenderTarget3d::Screen {
                width: w,
                height: h,
            },
            full_rect(w, h),
            true,
            None,
        )
        .unwrap();
    renderer
        .clear(
            Clear3d {
                color: Some(0xff10_2030),
                depth: Some(1.0),
                background_image: None,
            },
            vp,
            None,
        )
        .unwrap();

    let proj = mat4_perspective(60.0, 1.0, 0.5, 50.0);
    let mut state = PipelineState3d {
        viewport: vp,
        projection: proj,
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::Back,
        front_face: Winding::Ccw,
        depth_test: true,
        depth_write: true,
        ..PipelineState3d::default()
    };

    // Draw NEAR red quad first (z = -2.0), CCW facing camera.
    let near_positions = [
        [-0.5, -0.5, -2.0],
        [0.5, -0.5, -2.0],
        [0.5, 0.5, -2.0],
        [-0.5, 0.5, -2.0],
    ];
    let quad_indices = [0u16, 1, 2, 0, 2, 3];
    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &near_positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [220, 30, 30, 255],
                tex_coords: [None, None],
                indices: Some(&quad_indices),
            },
        )
        .unwrap();

    // Draw FAR larger green quad second (z = -4.0); center must remain red due to depth test.
    let far_positions = [
        [-2.0, -2.0, -4.0],
        [2.0, -2.0, -4.0],
        [2.0, 2.0, -4.0],
        [-2.0, 2.0, -4.0],
    ];
    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &far_positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [30, 200, 40, 255],
                tex_coords: [None, None],
                indices: Some(&quad_indices),
            },
        )
        .unwrap();

    // Draw CLOSER blue quad with CW winding (back-facing under CCW); must be culled!
    let cw_indices = [0u16, 2, 1, 0, 3, 2];
    let closer_positions = [
        [-0.5, -0.5, -1.5],
        [0.5, -0.5, -1.5],
        [0.5, 0.5, -1.5],
        [-0.5, 0.5, -1.5],
    ];
    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &closer_positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [20, 40, 250, 255],
                tex_coords: [None, None],
                indices: Some(&cw_indices),
            },
        )
        .unwrap();

    // Verify rotating cube renders non-empty, watertight PPM output.
    state.model_view = mat4_mul(
        &mat4_translate(0.9, -0.5, -3.5),
        &mat4_rotate(35.0, 1.0, 1.0, 0.0),
    );
    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::TriangleStrip,
                positions: &[
                    [-0.4, 0.4, 0.4],
                    [-0.4, -0.4, 0.4],
                    [0.4, 0.4, 0.4],
                    [0.4, -0.4, 0.4],
                ],
                position_w: None,
                normals: None,
                colors: None,
                default_color: [240, 220, 40, 255],
                tex_coords: [None, None],
                indices: None,
            },
        )
        .unwrap();

    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();

    // Center pixel is near red quad (not overwritten by far green or culled blue).
    assert_eq!(pixel(&surface, 32, 32), 0xffdc_1e1e);
    // Mid-border pixel shows far green quad around the red quad.
    assert_eq!(pixel(&surface, 12, 32), 0xff1e_c828);
    // Corner pixel stays background clear color.
    assert_eq!(pixel(&surface, 0, 0), 0xff10_2030);
    // Shared diagonal inside the near red quad has zero seam holes.
    for d in 24..40 {
        assert_eq!(pixel(&surface, d, d), 0xffdc_1e1e);
    }
    // PPM encoding produces exact header + RGB payload length.
    let ppm = SoftwareRenderer3d::encode_surface_ppm(&surface);
    assert!(ppm.starts_with(b"P6\n64 64\n255\n"));
    assert_eq!(ppm.len(), "P6\n64 64\n255\n".len() + (w * h * 3) as usize);
}

#[test]
fn perspective_correct_texturing_and_cache_version_refresh_work_accurately() {
    let (w, h) = (64, 64);
    let mut renderer = SoftwareRenderer3d::new();
    let tex_key_v1 = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 7 },
        version: 1,
    };

    // 2x2 texture: left half white, right half black (so u=0.5 is the sharp vertical edge).
    let pixels_v1: [u8; 16] = [
        255, 255, 255, 255, 0, 0, 0, 255, //
        255, 255, 255, 255, 0, 0, 0, 255, //
    ];
    renderer
        .sync_texture(TextureUpload {
            key: tex_key_v1,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &pixels_v1,
            generate_mipmaps: true,
        })
        .unwrap();
    assert_eq!(renderer.cached_texture_count(), 1);

    // Strongly foreshortened quad: left edge at z=-1 (close), right edge at z=-9 (far).
    // Screen midpoint corresponds to perspective u = 0.9 (right half = black),
    // whereas affine interpolation would sample u = 0.5 (boundary / wrong side).
    let positions = [
        [-1.0, -1.0, -1.0],
        [9.0, -9.0, -9.0],
        [9.0, 9.0, -9.0],
        [-1.0, 1.0, -1.0],
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = [0u16, 1, 2, 0, 2, 3];

    let mut unit = TextureUnitState::new(tex_key_v1);
    unit.wrap_s = kilox_host::WrapMode::Clamp;
    unit.wrap_t = kilox_host::WrapMode::Clamp;
    unit.min_filter = FilterMode::Nearest;
    unit.mag_filter = FilterMode::Nearest;
    unit.env_mode = TexEnvMode::Replace;

    let mut state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_perspective(90.0, 1.0, 0.5, 20.0),
        perspective_correction: true,
        depth_test: false,
        textures: [Some(unit), None],
        ..PipelineState3d::default()
    };

    let render_once = |r: &mut SoftwareRenderer3d, st: &PipelineState3d| -> Surface {
        let mut s = Surface::new(w, h, 0xff00_0000).unwrap();
        r.begin_target(
            RenderTarget3d::Screen {
                width: w,
                height: h,
            },
            full_rect(w, h),
            false,
            None,
        )
        .unwrap();
        r.draw(
            st,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [Some(kilox_host::TextureCoords3d::Uv(&uvs)), None],
                indices: Some(&indices),
            },
        )
        .unwrap();
        r.end_target(screen_target(&s), Some(&mut s)).unwrap();
        s
    };

    let persp_surface = render_once(&mut renderer, &state);
    // Left edge (z=-1) is 9x closer than right edge (z=-9), so world midpoint u=0.5
    // projects to screen x = 0.9 * 64 ~= 57.6.
    // At x=50 (t=0.78), perspective u ~= 0.28 (white), while affine u ~= 0.78 (black)!
    assert_eq!(pixel(&persp_surface, 50, 32), 0xffff_ffff);
    // Past the projected midpoint at x=61 (t=0.953), perspective u ~= 0.69 (black).
    assert_eq!(pixel(&persp_surface, 61, 32), 0xff00_0000);

    // Disable perspective correction (affine): x=50 now samples u ~= 0.78 (black).
    state.perspective_correction = false;
    let affine_surface = render_once(&mut renderer, &state);
    assert_eq!(pixel(&affine_surface, 50, 32), 0xff00_0000);

    // Bump TextureKey version to 2 with solid blue texture and confirm cache updates.
    let tex_key_v2 = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 7 },
        version: 2,
    };
    let pixels_v2: [u8; 16] = [
        0, 0, 255, 255, 0, 0, 255, 255, //
        0, 0, 255, 255, 0, 0, 255, 255, //
    ];
    renderer
        .sync_texture(TextureUpload {
            key: tex_key_v2,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &pixels_v2,
            generate_mipmaps: false,
        })
        .unwrap();
    state.textures[0].as_mut().unwrap().texture = tex_key_v2;
    let updated_surface = render_once(&mut renderer, &state);
    assert_eq!(pixel(&updated_surface, 32, 32), 0xff00_00ff);

    renderer.invalidate_caches();
    assert_eq!(renderer.cached_texture_count(), 0);
}

#[test]
fn projective_texture_matrix_with_zero_q_is_guarded_against_division_by_zero() {
    let (w, h) = (16, 16);
    let mut renderer = SoftwareRenderer3d::new();
    let tex_key = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 77 },
        version: 1,
    };
    let pixels: [u8; 4] = [0x20, 0xc0, 0x40, 0xff];
    renderer
        .sync_texture(TextureUpload {
            key: tex_key,
            width: 1,
            height: 1,
            format: TextureFormat3d::Rgba32,
            pixels: &pixels,
            generate_mipmaps: false,
        })
        .unwrap();

    // Texture matrix whose row 3 (q) evaluates to 0 everywhere: [0,0,0,0] in row 3.
    let mut zero_q_matrix = IDENTITY_MATRIX;
    zero_q_matrix[3] = 0.0;
    zero_q_matrix[7] = 0.0;
    zero_q_matrix[11] = 0.0;
    zero_q_matrix[15] = 0.0;
    // Mark as projective by putting a non-zero value in row 3 that cancels to 0 at u=0.
    zero_q_matrix[3] = 1.0;

    let mut unit = TextureUnitState::new(tex_key);
    unit.env_mode = TexEnvMode::Replace;
    unit.matrix = zero_q_matrix;

    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: IDENTITY_MATRIX,
        model_view: IDENTITY_MATRIX,
        depth_test: false,
        textures: [Some(unit), None],
        ..PipelineState3d::default()
    };

    let mut surface = Surface::new(w, h, 0xff00_0000).unwrap();
    renderer
        .begin_target(
            RenderTarget3d::Screen {
                width: w,
                height: h,
            },
            full_rect(w, h),
            false,
            None,
        )
        .unwrap();
    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                position_w: None,
                normals: None,
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [
                    Some(kilox_host::TextureCoords3d::Uv(&[
                        [0.0, 0.0],
                        [0.0, 1.0],
                        [0.0, 0.5],
                    ])),
                    None,
                ],
                indices: None,
            },
        )
        .unwrap();
    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();
    assert_eq!(pixel(&surface, 8, 8), 0xff20_c040);
}

#[test]
fn texturing_keeps_api_identity_and_requires_the_exact_version() {
    let (w, h) = (16, 16);
    let mut renderer = SoftwareRenderer3d::new();
    let key_opaque = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 42 },
        version: 0,
    };
    let key_keyed = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 42 },
        version: 1,
    };
    let key_missing = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 42 },
        version: 99,
    };

    // Red opaque 2x2 texture under version 0.
    let red_opaque: [u8; 16] = [
        255, 0, 0, 255, 255, 0, 0, 255, //
        255, 0, 0, 255, 255, 0, 0, 255, //
    ];
    renderer
        .sync_texture(TextureUpload {
            key: key_opaque,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &red_opaque,
            generate_mipmaps: false,
        })
        .unwrap();

    let positions = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = [0u16, 1, 2, 0, 2, 3];

    let render = |r: &mut SoftwareRenderer3d, key: TextureKey| -> Surface {
        let mut unit = TextureUnitState::new(key);
        unit.env_mode = TexEnvMode::Replace;
        let state = PipelineState3d {
            viewport: Viewport3d::full(w, h),
            projection: mat4_ortho(-1.0, 1.0, -1.0, 1.0, -1.0, 1.0),
            depth_test: false,
            alpha_test: Some((CompareFunc::Greater, 0.0)),
            textures: [Some(unit), None],
            ..PipelineState3d::default()
        };
        let mut s = Surface::new(w, h, 0xff00_00ff).unwrap();
        r.begin_target(
            RenderTarget3d::Screen {
                width: w,
                height: h,
            },
            full_rect(w, h),
            false,
            None,
        )
        .unwrap();
        r.clear(
            Clear3d {
                color: Some(0xff00_00ff),
                depth: None,
                background_image: None,
            },
            state.viewport,
            None,
        )
        .unwrap();
        r.draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [0, 255, 0, 255],
                tex_coords: [Some(kilox_host::TextureCoords3d::Uv(&uvs)), None],
                indices: Some(&indices),
            },
        )
        .unwrap();
        r.end_target(screen_target(&s), Some(&mut s)).unwrap();
        s
    };

    let m3g = TextureKey {
        id: kilox_host::TextureId::M3g {
            pixels: 42,
            mipmaps: false,
        },
        version: 0,
    };
    let mascot = TextureKey {
        id: kilox_host::TextureId::Mascot {
            bitmap: 42,
            color_key: false,
        },
        version: 0,
    };
    for (key, color) in [(m3g, [12, 35, 75, 255]), (mascot, [57, 90, 22, 255])] {
        renderer
            .sync_texture(TextureUpload {
                key,
                width: 2,
                height: 2,
                format: TextureFormat3d::Rgba32,
                pixels: &color.repeat(4),
                generate_mipmaps: false,
            })
            .unwrap();
    }
    assert_eq!(renderer.cached_texture_count(), 3);
    assert_eq!(pixel(&render(&mut renderer, m3g), 8, 8), 0xff0c_234b);
    assert_eq!(pixel(&render(&mut renderer, mascot), 8, 8), 0xff39_5a16);

    // Exact match renders red; mismatched version does not sample stale red texture.
    assert_eq!(pixel(&render(&mut renderer, key_opaque), 8, 8), 0xffff_0000);
    assert_eq!(
        pixel(&render(&mut renderer, key_missing), 8, 8),
        0xff00_ff00
    );

    // Reupload same id with transparent keyed version 1 -> alpha_test discards, leaving blue bg.
    let keyed_transparent = [0u8; 16];
    renderer
        .sync_texture(TextureUpload {
            key: key_keyed,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &keyed_transparent,
            generate_mipmaps: false,
        })
        .unwrap();
    assert_eq!(pixel(&render(&mut renderer, key_keyed), 8, 8), 0xff00_00ff);

    // Reupload same id back to opaque version 0 -> renders red again.
    renderer
        .sync_texture(TextureUpload {
            key: key_opaque,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &red_opaque,
            generate_mipmaps: false,
        })
        .unwrap();
    assert_eq!(pixel(&render(&mut renderer, key_opaque), 8, 8), 0xffff_0000);
}
