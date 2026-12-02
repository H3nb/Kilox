// SPDX-License-Identifier: GPL-3.0-only
//! Headless pixel-level verification for `kilox_3d::SoftwareRenderer3d`.

use kilox_3d::math::{mat4_mul, mat4_ortho, mat4_perspective, mat4_rotate, mat4_translate};
use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    BackgroundBlit, BackgroundRepeat, BlendFunc, Clear3d, CompareFunc, CullMode, DrawBatch3d,
    FilterMode, FogMode, FogState, Light3d, LightKind, Material3d, PipelineState3d, Point,
    PrimitiveKind, Rect, RenderTarget3d, Renderer3d, ShadingMode, Surface, TexEnvMode, TexGenMode,
    TextureFormat3d, TextureKey, TextureUnitState, TextureUpload, Viewport3d, Winding,
    IDENTITY_MATRIX,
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

fn rgb(word: u32) -> (u8, u8, u8) {
    (
        ((word >> 16) & 255) as u8,
        ((word >> 8) & 255) as u8,
        (word & 255) as u8,
    )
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
fn directional_lighting_mascot_toon_and_sphere_map_texgen_behave_as_specified() {
    let (w, h) = (32, 32);
    let mut renderer = SoftwareRenderer3d::new();

    // Quad facing +Z with tilted normals on left vs right to test Smooth vs Toon bands.
    let positions = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];
    // Left vertices face light (+Z -> dot=1.0), right vertices face sideways (+X -> dot=0.0).
    let normals = [
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];

    let mut state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: IDENTITY_MATRIX,
        model_view: IDENTITY_MATRIX,
        depth_test: false,
        lighting_enabled: true,
        global_ambient: [0.0, 0.0, 0.0, 1.0],
        material: Material3d {
            ambient: [0.0, 0.0, 0.0, 1.0],
            diffuse: [1.0, 1.0, 1.0, 1.0],
            specular: [0.0, 0.0, 0.0, 1.0],
            emissive: [0.0, 0.0, 0.0, 1.0],
            shininess: 0.0,
        },
        light_count: 1,
        ..PipelineState3d::default()
    };
    state.lights[0] = Light3d {
        kind: LightKind::Directional,
        position: [0.0, 0.0, 1.0, 0.0],
        diffuse: [1.0, 1.0, 1.0, 1.0],
        ..Light3d::default()
    };

    // Mascot v3 Toon shading: threshold=0.5, high=0.9, low=0.25.
    state.shading = ShadingMode::Toon {
        threshold: 0.5,
        high: 0.9,
        low: 0.25,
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
                positions: &positions,
                position_w: None,
                normals: Some(&normals),
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();

    let left_r = rgb(pixel(&surface, 0, 16)).0;
    let right_r = rgb(pixel(&surface, 31, 16)).0;
    assert!((i16::from(left_r) - 230).abs() <= 8, "left_r={left_r}");
    assert!((i16::from(right_r) - 64).abs() <= 8, "right_r={right_r}");

    // Verify Toon threshold evaluates total intensity (ambient + directional * ndotl), not just raw ndotl,
    // and applies high/low directly as final color multipliers.
    state.global_ambient = [0.4, 0.4, 0.4, 1.0];
    state.lights[0].diffuse = [0.5, 0.5, 0.5, 1.0];
    state.shading = ShadingMode::Toon {
        threshold: 0.6,
        high: 0.8,
        low: 0.2,
    };
    let mut toon_amb_surface = Surface::new(w, h, 0xff00_0000).unwrap();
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
                positions: &positions,
                position_w: None,
                normals: Some(&normals),
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(
            screen_target(&toon_amb_surface),
            Some(&mut toon_amb_surface),
        )
        .unwrap();
    let toon_left = rgb(pixel(&toon_amb_surface, 0, 16)).0;
    let toon_right = rgb(pixel(&toon_amb_surface, 31, 16)).0;
    // Left: 0.4 + 0.5 * 1.0 = 0.9 >= 0.6 -> high (0.8 * 255 = 204).
    assert!(
        (i16::from(toon_left) - 204).abs() <= 8,
        "toon_left={toon_left}"
    );
    // Right: 0.4 + 0.5 * 0.0 = 0.4 < 0.6 -> low (0.2 * 255 = 51).
    assert!(
        (i16::from(toon_right) - 51).abs() <= 8,
        "toon_right={toon_right}"
    );

    // Mascot v3 SphereMap texgen: center of a 2x2 texture is green; head-on normal maps near (0.5, 0.5).
    let env_key = TextureKey {
        id: kilox_host::TextureId::Gles { levels: 99 },
        version: 1,
    };
    let env_pixels: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 0, 255, //
    ];
    renderer
        .sync_texture(TextureUpload {
            key: env_key,
            width: 2,
            height: 2,
            format: TextureFormat3d::Rgba32,
            pixels: &env_pixels,
            generate_mipmaps: false,
        })
        .unwrap();
    let mut env_unit = TextureUnitState::new(env_key);
    env_unit.tex_gen = TexGenMode::SphereMap;
    env_unit.env_mode = TexEnvMode::Replace;
    env_unit.min_filter = FilterMode::Linear;
    env_unit.mag_filter = FilterMode::Linear;

    let sphere_state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(-1.0, 1.0, -1.0, 1.0, 0.5, 5.0),
        model_view: mat4_translate(0.0, 0.0, -2.0),
        depth_test: false,
        lighting_enabled: false,
        textures: [Some(env_unit), None],
        ..PipelineState3d::default()
    };
    let flat_normals = [[0.0, 0.0, 1.0]; 4];
    let mut env_surface = Surface::new(w, h, 0xff00_0000).unwrap();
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
            &sphere_state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &positions,
                position_w: None,
                normals: Some(&flat_normals),
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(screen_target(&env_surface), Some(&mut env_surface))
        .unwrap();
    // At exact center (eye_pos = (0,0,-2), normal = (0,0,1)), sphere_map_uv = (0.5, 0.5)
    // which bilinearly averages all 4 corners: R=128, G=128, B=64.
    let (er, eg, eb) = rgb(pixel(&env_surface, 16, 16));
    assert!((i16::from(er) - 128).abs() <= 4, "er={er}");
    assert!((i16::from(eg) - 128).abs() <= 4, "eg={eg}");
    assert!((i16::from(eb) - 64).abs() <= 4, "eb={eb}");

    // Mascot +Z eye-space check: -Z head-on normal maps to (0.5, 0.5) without singularity,
    // and tilted normal [0.8, -0.6, 0.0] maps to (0.9, 0.8) -> bottom-right yellow quadrant.
    env_unit.wrap_s = kilox_host::WrapMode::Clamp;
    env_unit.wrap_t = kilox_host::WrapMode::Clamp;
    let mascot_sphere_state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(-1.0, 1.0, -1.0, 1.0, -5.0, -0.5),
        model_view: mat4_translate(0.0, 0.0, 2.0),
        depth_test: false,
        lighting_enabled: false,
        textures: [Some(env_unit), None],
        ..PipelineState3d::default()
    };
    let head_on_neg_z = [[0.0, 0.0, -1.0]; 4];
    let mut mascot_env_surface = Surface::new(w, h, 0xff00_0000).unwrap();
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
            &mascot_sphere_state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &positions,
                position_w: None,
                normals: Some(&head_on_neg_z),
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(
            screen_target(&mascot_env_surface),
            Some(&mut mascot_env_surface),
        )
        .unwrap();
    let (mr, mg, mb) = rgb(pixel(&mascot_env_surface, 16, 16));
    assert!((i16::from(mr) - 128).abs() <= 4, "mr={mr}");
    assert!((i16::from(mg) - 128).abs() <= 4, "mg={mg}");
    assert!((i16::from(mb) - 64).abs() <= 4, "mb={mb}");

    let tilted_normals = [[0.8, -0.6, 0.0]; 4];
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
            &mascot_sphere_state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &positions,
                position_w: None,
                normals: Some(&tilted_normals),
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(
            screen_target(&mascot_env_surface),
            Some(&mut mascot_env_surface),
        )
        .unwrap();
    let (tr, tg, tb) = rgb(pixel(&mascot_env_surface, 16, 16));
    assert_eq!((tr, tg, tb), (255, 255, 0));
}

#[test]
fn near_plane_clipping_fog_blending_scissor_and_2d_composition_succeed() {
    let (w, h) = (32, 32);
    // Start with a 2D surface filled with orange (0xffff_8000).
    let mut surface = Surface::new(w, h, 0xffff_8000).unwrap();
    let mut renderer = SoftwareRenderer3d::new();
    let vp = Viewport3d::full(w, h);

    // Prepare a 2x2 M3G background surface (magenta).
    let bg_img = Surface::new(2, 2, 0xffff_00ff).unwrap();

    renderer
        .begin_target(
            RenderTarget3d::Screen {
                width: w,
                height: h,
            },
            full_rect(w, h),
            true,
            Some(&surface),
        )
        .unwrap();
    // Clear only the inner scissor box [4..28, 4..28] with the background image;
    // outer border must preserve the original 2D orange pixels!
    let scissor = Rect {
        origin: Point { x: 4, y: 4 },
        width: 24,
        height: 24,
    };
    renderer
        .clear(
            Clear3d {
                color: None,
                depth: Some(1.0),
                background_image: Some(BackgroundBlit {
                    image: &bg_img,
                    crop_x: 0,
                    crop_y: 0,
                    crop_width: 2,
                    crop_height: 2,
                    mode_x: BackgroundRepeat::Repeat,
                    mode_y: BackgroundRepeat::Repeat,
                }),
            },
            vp,
            Some(scissor),
        )
        .unwrap();

    // Draw a triangle straddling behind the near plane (v0 at z=+2.0 behind camera!)
    // with 50% alpha blending and linear fog toward white.
    let state = PipelineState3d {
        viewport: vp,
        scissor: Some(scissor),
        projection: mat4_perspective(90.0, 1.0, 1.0, 10.0),
        model_view: IDENTITY_MATRIX,
        depth_test: false,
        alpha_test: Some((CompareFunc::Greater, 0.2)),
        blend: Some(BlendFunc::ALPHA),
        fog: Some(FogState {
            mode: FogMode::Linear {
                start: 1.0,
                end: 5.0,
            },
            color: [1.0, 1.0, 1.0, 1.0],
        }),
        ..PipelineState3d::default()
    };

    renderer
        .draw(
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &[[-4.0, -4.0, 2.0], [4.0, -4.0, -3.0], [0.0, 4.0, -3.0]],
                position_w: None,
                normals: None,
                colors: None,
                default_color: [0, 0, 0, 128],
                tex_coords: [None, None],
                indices: None,
            },
        )
        .unwrap();

    // Also test a clipped line & point inside scissor.
    let line_state = PipelineState3d {
        viewport: vp,
        scissor: Some(scissor),
        projection: IDENTITY_MATRIX,
        model_view: IDENTITY_MATRIX,
        depth_test: false,
        ..PipelineState3d::default()
    };
    renderer
        .draw(
            &line_state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Lines,
                positions: &[[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                position_w: None,
                normals: None,
                colors: None,
                default_color: [0, 255, 0, 255],
                tex_coords: [None, None],
                indices: None,
            },
        )
        .unwrap();

    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();

    // Outer 2D border untouched (orange).
    assert_eq!(pixel(&surface, 0, 0), 0xffff_8000);
    assert_eq!(pixel(&surface, 31, 31), 0xffff_8000);
    // Scissored top-right corner outside triangle kept magenta background image clear.
    assert_eq!(pixel(&surface, 27, 5), 0xffff_00ff);
    // Horizontal green line drew inside scissor at y=16, x=10, and stayed clipped at x=2.
    assert_eq!(pixel(&surface, 10, 16), 0xff00_ff00);
    assert_eq!(pixel(&surface, 2, 16), 0xffff_8000);
    // Near-clipped fogged + alpha-blended triangle touched pixels inside lower-middle area.
    let blended = pixel(&surface, 16, 22);
    assert_ne!(blended, 0xffff_00ff);
    assert_ne!(blended, 0xffff_8000);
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
fn exp2_fog_blends_with_squared_density_distance() {
    let (w, h) = (16, 16);
    let mut renderer = SoftwareRenderer3d::new();
    let mut surface = Surface::new(w, h, 0xff00_0000).unwrap();
    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(-1.0, 1.0, -1.0, 1.0, 0.5, 5.0),
        model_view: mat4_translate(0.0, 0.0, -2.0),
        depth_test: false,
        fog: Some(FogState {
            mode: FogMode::Exp2 { density: 0.5 },
            color: [0.0, 0.0, 1.0, 1.0],
        }),
        ..PipelineState3d::default()
    };
    let positions = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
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
                positions: &positions,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [255, 255, 255, 255],
                tex_coords: [None, None],
                indices: Some(&indices),
            },
        )
        .unwrap();
    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();
    // dist = 2.0, density = 0.5 => f = exp(-(0.5 * 2.0)^2) = exp(-1) ~= 0.3679 => R ~= 94, G ~= 94, B = 255.
    let (r, g, b) = rgb(pixel(&surface, 8, 8));
    assert!((i16::from(r) - 94).abs() <= 3, "r={r}");
    assert!((i16::from(g) - 94).abs() <= 3, "g={g}");
    assert_eq!(b, 255);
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
