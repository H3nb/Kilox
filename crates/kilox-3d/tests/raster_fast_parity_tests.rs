// SPDX-License-Identifier: GPL-3.0-only
//! Differential parity tests for S3c's 3 integer/fixed-point triangle fast paths
//! (`OpaqueTextured`, `AlphaBlendedTextured`, `UntexturedGouraud`) against the
//! generic S3b reference rasterizer.

use kilox_3d::math::{mat4_ortho, mat4_perspective};
use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, DrawBatch3d, FilterMode, FogMode,
    FogState, PipelineState3d, Point, PrimitiveKind, Rect, RenderTarget3d, Renderer3d, ShadingMode,
    Surface, TexEnvMode, TextureCoords3d, TextureFormat3d, TextureId, TextureKey, TextureUnitState,
    TextureUpload, Viewport3d, WrapMode, IDENTITY_MATRIX,
};

fn full_rect(w: u32, h: u32) -> Rect {
    Rect {
        origin: Point { x: 0, y: 0 },
        width: w,
        height: h,
    }
}

fn tex_key(levels: u64) -> TextureKey {
    TextureKey {
        id: TextureId::Gles { levels },
        version: 1,
    }
}

fn unit_with(
    key: TextureKey,
    min_f: FilterMode,
    mag_f: FilterMode,
    wrap: WrapMode,
    env: TexEnvMode,
) -> TextureUnitState {
    let mut u = TextureUnitState::new(key);
    u.min_filter = min_f;
    u.mag_filter = mag_f;
    u.wrap_s = wrap;
    u.wrap_t = wrap;
    u.env_mode = env;
    u
}

fn ortho_state(w: u32, h: u32, base: &PipelineState3d) -> PipelineState3d {
    PipelineState3d {
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        scissor: None,
        ..*base
    }
}

fn channel_diff(a: u32, b: u32) -> u8 {
    a.to_be_bytes()
        .into_iter()
        .zip(b.to_be_bytes())
        .map(|(x, y)| x.abs_diff(y))
        .max()
        .unwrap_or(0)
}

fn upload_test_texture(
    renderer: &mut SoftwareRenderer3d,
    id: u64,
    (w, h): (u32, u32),
    format: TextureFormat3d,
    generate_mipmaps: bool,
) -> TextureKey {
    let key = tex_key(id);
    let mut pixels = Vec::with_capacity((w * h) as usize * format.bytes_per_pixel());
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 29 + y * 11 + 17) & 255) as u8;
            let g = ((x * 13 + y * 37 + 41) & 255) as u8;
            let b = ((x * 43 + y * 19 + 73) & 255) as u8;
            let a = [0u8, 96, 180, 255][((x + y) % 4) as usize];
            match format {
                TextureFormat3d::Rgb24 => pixels.extend_from_slice(&[r, g, b]),
                TextureFormat3d::Rgba32 => pixels.extend_from_slice(&[r, g, b, a]),
                TextureFormat3d::Argb32 => pixels.extend_from_slice(&[a, r, g, b]),
                TextureFormat3d::Luminance8 => pixels.push(r),
                TextureFormat3d::Alpha8 => pixels.push(a),
                TextureFormat3d::LuminanceAlpha16 => pixels.extend_from_slice(&[r, a]),
                _ => {}
            }
        }
    }
    let upload = TextureUpload {
        key,
        width: w,
        height: h,
        format,
        pixels: &pixels,
        generate_mipmaps,
    };
    renderer.sync_texture(upload).unwrap();
    key
}

fn batch_for<'a>(
    positions: &'a [[f32; 3]],
    colors: Option<&'a [[u8; 4]]>,
    default_color: [u8; 4],
    tex_coords: [Option<TextureCoords3d<'a>>; 2],
    indices: Option<&'a [u16]>,
) -> DrawBatch3d<'a> {
    DrawBatch3d {
        primitive: PrimitiveKind::Triangles,
        positions,
        position_w: None,
        normals: None,
        colors,
        default_color,
        tex_coords,
        indices,
    }
}

fn assert_parity(
    label: &str,
    (w, h): (u32, u32),
    bg: u32,
    setup_textures: impl Fn(&mut SoftwareRenderer3d),
    draws: &[(&PipelineState3d, &DrawBatch3d<'_>)],
    max_allowed_diff: u8,
) {
    let (mut fast, mut reference) = (SoftwareRenderer3d::new(), SoftwareRenderer3d::new());
    reference.set_force_reference_raster(true);
    setup_textures(&mut fast);
    setup_textures(&mut reference);

    let (mut fast_s, mut ref_s) = (
        Surface::new(w, h, bg).unwrap(),
        Surface::new(w, h, bg).unwrap(),
    );
    let mut fast_d = vec![1.0f32.to_bits(); (w * h) as usize];
    let mut ref_d = vec![1.0f32.to_bits(); (w * h) as usize];
    let target = RenderTarget3d::Screen {
        width: w,
        height: h,
    };
    let clip = full_rect(w, h);

    for &(state, batch) in draws {
        fast.draw_into(target, &mut fast_s, Some(&mut fast_d), clip, state, batch)
            .unwrap();
        reference
            .draw_into(target, &mut ref_s, Some(&mut ref_d), clip, state, batch)
            .unwrap();
    }

    if fast_d != ref_d {
        for i in 0..(w * h) as usize {
            if fast_d[i] != ref_d[i] {
                let (x, y) = (i as u32 % w, i as u32 / w);
                panic!(
                    "{label}: depth mismatch at ({x},{y}) fast_z={} ref_z={} fast_c={:#010x} ref_c={:#010x}",
                    f32::from_bits(fast_d[i]),
                    f32::from_bits(ref_d[i]),
                    fast_s.pixels()[i],
                    ref_s.pixels()[i],
                );
            }
        }
    }

    let (mut changed, mut max_diff, mut worst) = (0usize, 0u8, (0u32, 0u32, 0u32, 0u32));
    for i in 0..(w * h) as usize {
        let (a, b) = (fast_s.pixels()[i], ref_s.pixels()[i]);
        if b != bg {
            changed += 1;
        }
        let diff = channel_diff(a, b);
        if diff > max_diff {
            max_diff = diff;
            worst = (i as u32 % w, i as u32 / w, a, b);
        }
    }
    assert!(changed > 0, "{label}: test rendered zero visible pixels");
    assert!(
        max_diff <= max_allowed_diff,
        "{label}: diff {max_diff} > {max_allowed_diff} at ({},{}) fast={:#010x} ref={:#010x}",
        worst.0,
        worst.1,
        worst.2,
        worst.3
    );
}

#[test]
fn opaque_textured_parity_across_formats_filters_wraps_env_unit1_and_small_tris() {
    let (w, h, bg) = (64, 64, 0xff10_2030);
    let formats = [
        TextureFormat3d::Rgb24,
        TextureFormat3d::Rgba32,
        TextureFormat3d::Argb32,
        TextureFormat3d::Luminance8,
    ];
    let quad = [
        [-1.8, -1.2, -1.2],
        [1.9, -1.1, -1.6],
        [3.6, 1.8, -4.8],
        [-3.4, 1.7, -4.4],
    ];
    let uv = [[-0.35, -0.25], [2.4, -0.2], [2.8, 3.1], [-0.4, 2.9]];
    let colors = [
        [255, 190, 120, 200],
        [120, 240, 180, 140],
        [180, 130, 255, 220],
        [240, 220, 160, 110],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let small_pos = [[6.2, 6.4, -0.5], [11.8, 6.7, -0.3], [7.9, 11.9, -0.1]];
    let small_uv = [[0.1, 0.1], [0.9, 0.2], [0.4, 0.9]];
    let filters = [
        (FilterMode::Nearest, FilterMode::Nearest, false),
        (FilterMode::Linear, FilterMode::Linear, false),
        (FilterMode::LinearMipmapLinear, FilterMode::Linear, true),
    ];

    for (fi, &format) in formats.iter().enumerate() {
        for &perspective in &[true, false] {
            for &(min_f, mag_f, mips) in &filters {
                for &wrap in &[WrapMode::Repeat, WrapMode::Clamp] {
                    for &(env, vary, slot) in &[
                        (TexEnvMode::Modulate, true, 0),
                        (TexEnvMode::Replace, false, 1),
                    ] {
                        let unit = unit_with(tex_key(100 + fi as u64), min_f, mag_f, wrap, env);
                        let (mut textures, mut tc, mut small_tc) =
                            ([None, None], [None, None], [None, None]);
                        textures[slot] = Some(unit);
                        tc[slot] = Some(TextureCoords3d::Uv(&uv));
                        small_tc[slot] = Some(TextureCoords3d::Uv(&small_uv));

                        let state = PipelineState3d {
                            viewport: Viewport3d::full(w, h),
                            projection: mat4_perspective(60.0, 1.0, 0.5, 20.0),
                            model_view: IDENTITY_MATRIX,
                            cull_mode: CullMode::None,
                            perspective_correction: perspective,
                            depth_func: CompareFunc::Lequal,
                            textures,
                            ..PipelineState3d::default()
                        };
                        let small_state = ortho_state(w, h, &state);
                        let def = [220, 200, 180, 175];
                        let batch =
                            batch_for(&quad, vary.then_some(&colors), def, tc, Some(&indices));
                        let small_batch = batch_for(
                            &small_pos,
                            vary.then_some(&colors[..3]),
                            def,
                            small_tc,
                            None,
                        );
                        let label = format!(
                            "opaque {format:?} p={perspective} {min_f:?} {wrap:?} {env:?} u{slot}"
                        );
                        assert_parity(
                            &label,
                            (w, h),
                            bg,
                            |r| {
                                upload_test_texture(r, 100 + fi as u64, (16, 16), format, mips);
                            },
                            &[(&state, &batch), (&small_state, &small_batch)],
                            1,
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn alpha_blended_textured_parity_for_alpha_test_blends_and_linear_fog() {
    let (w, h, bg) = (64, 64, 0xff28_4058);
    let quad = [
        [-1.6, -1.2, -1.5],
        [1.7, -1.1, -1.8],
        [3.1, 1.6, -5.0],
        [-3.0, 1.5, -4.6],
    ];
    let uv = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
    let colors = [
        [240, 200, 160, 220],
        [160, 240, 200, 180],
        [200, 160, 240, 140],
        [255, 255, 255, 255],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let small_pos = [[8.3, 9.1, -0.5], [13.7, 9.4, -0.2], [10.1, 14.5, -0.1]];
    let small_uv = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    let fog = Some(FogState {
        mode: FogMode::Linear {
            start: 1.4,
            end: 4.8,
        },
        color: [0.35, 0.45, 0.55, 1.0],
    });
    let add_one = BlendFunc::simple(BlendFactor::One, BlendFactor::One, BlendEquation::Add);
    let cases = [
        (
            "at_gt_rgba",
            TextureFormat3d::Rgba32,
            FilterMode::Nearest,
            Some((CompareFunc::Greater, 0.5)),
            None,
            None,
        ),
        (
            "at_ge_argb",
            TextureFormat3d::Argb32,
            FilterMode::Nearest,
            Some((CompareFunc::Gequal, 96.0 / 255.0)),
            Some(BlendFunc::ALPHA),
            fog,
        ),
        (
            "at_ne_rgb",
            TextureFormat3d::Rgb24,
            FilterMode::Nearest,
            Some((CompareFunc::Notequal, 0.0)),
            Some(BlendFunc::ALPHA),
            fog,
        ),
        (
            "blend_fog_bilin",
            TextureFormat3d::Rgba32,
            FilterMode::Linear,
            None,
            Some(BlendFunc::ALPHA),
            fog,
        ),
        (
            "add_bilin_lum8",
            TextureFormat3d::Luminance8,
            FilterMode::Linear,
            None,
            Some(BlendFunc::ALPHA_ADD),
            fog,
        ),
        (
            "add1_argb",
            TextureFormat3d::Argb32,
            FilterMode::Nearest,
            None,
            Some(add_one),
            None,
        ),
    ];

    for (idx, &(label, format, filter, alpha_test, blend, fog_opt)) in cases.iter().enumerate() {
        let tex_id = 300 + idx as u64;
        let unit = unit_with(
            tex_key(tex_id),
            filter,
            filter,
            WrapMode::Repeat,
            TexEnvMode::Modulate,
        );
        let state = PipelineState3d {
            viewport: Viewport3d::full(w, h),
            projection: mat4_perspective(60.0, 1.0, 0.5, 20.0),
            alpha_test,
            blend,
            fog: fog_opt,
            textures: [Some(unit), None],
            ..PipelineState3d::default()
        };
        let small_state = ortho_state(w, h, &state);
        let batch = batch_for(
            &quad,
            Some(&colors),
            [255; 4],
            [Some(TextureCoords3d::Uv(&uv)), None],
            Some(&indices),
        );
        let small_batch = batch_for(
            &small_pos,
            Some(&colors[..3]),
            [255; 4],
            [Some(TextureCoords3d::Uv(&small_uv)), None],
            None,
        );
        assert_parity(
            label,
            (w, h),
            bg,
            |r| {
                upload_test_texture(r, tex_id, (16, 16), format, false);
            },
            &[(&state, &batch), (&small_state, &small_batch)],
            1,
        );
    }
}

#[test]
fn untextured_gouraud_and_flat_parity_with_fog_blend_depth_and_clipping() {
    let (w, h, bg) = (72, 72, 0xff18_2430);
    let fog = Some(FogState {
        mode: FogMode::Linear {
            start: 1.0,
            end: 6.0,
        },
        color: [0.6, 0.7, 0.8, 1.0],
    });
    let large_tri = [[-4.0, -3.5, -1.4], [4.5, -2.5, -2.2], [0.4, 4.2, -5.5]];
    let large_colors = [[240, 40, 60, 190], [50, 230, 80, 140], [70, 90, 250, 210]];
    let small_tri = [[12.2, 14.3, 0.2], [17.8, 14.7, 0.4], [14.1, 19.6, 0.6]];
    let small_colors = [
        [255, 200, 40, 180],
        [40, 255, 200, 120],
        [200, 40, 255, 240],
    ];
    let scissor = Rect {
        origin: Point { x: 7, y: 9 },
        width: 55,
        height: 51,
    };
    let configs = [
        (ShadingMode::Smooth, None, None, CompareFunc::Less),
        (
            ShadingMode::Smooth,
            Some(BlendFunc::ALPHA),
            fog,
            CompareFunc::Lequal,
        ),
        (
            ShadingMode::Flat,
            Some(BlendFunc::ALPHA),
            fog,
            CompareFunc::Always,
        ),
        (ShadingMode::Flat, None, None, CompareFunc::Less),
    ];

    for &perspective in &[true, false] {
        for &(shading, blend, fog_opt, depth_func) in &configs {
            let state_large = PipelineState3d {
                viewport: Viewport3d::full(w, h),
                scissor: Some(scissor),
                projection: mat4_perspective(65.0, 1.0, 0.5, 20.0),
                shading,
                perspective_correction: perspective,
                depth_func,
                blend,
                fog: fog_opt,
                ..PipelineState3d::default()
            };
            let state_small = ortho_state(w, h, &state_large);
            let def = [200, 120, 80, 180];
            let b_large = batch_for(&large_tri, Some(&large_colors), def, [None, None], None);
            let b_small = batch_for(&small_tri, Some(&small_colors), def, [None, None], None);
            let label = format!("gouraud p={perspective} {shading:?} {depth_func:?}");
            assert_parity(
                &label,
                (w, h),
                bg,
                |_| {},
                &[(&state_large, &b_large), (&state_small, &b_small)],
                1,
            );
        }
    }
}

#[test]
fn rare_states_fall_back_to_generic_reference_with_zero_diff() {
    let (w, h, bg) = (48, 48, 0xff20_3040);
    let quad = [
        [4.0, 4.0, 0.0],
        [44.0, 4.0, 0.0],
        [44.0, 44.0, 0.0],
        [4.0, 44.0, 0.0],
    ];
    let uv = [[0.0, 0.0], [1.5, 0.0], [1.5, 1.5], [0.0, 1.5]];
    let proj_uv = [
        [0.0, 0.0, 1.0],
        [2.0, 0.0, 2.0],
        [2.0, 2.0, 2.0],
        [0.0, 2.0, 1.0],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let (k_pot, k_npot, k_a8) = (tex_key(500), tex_key(501), tex_key(502));
    let base = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        depth_test: false,
        ..PipelineState3d::default()
    };
    let setup = |r: &mut SoftwareRenderer3d| {
        upload_test_texture(r, 500, (8, 8), TextureFormat3d::Rgba32, false);
        upload_test_texture(r, 501, (6, 10), TextureFormat3d::Rgba32, false);
        upload_test_texture(r, 502, (8, 8), TextureFormat3d::Alpha8, false);
    };
    let def = [220, 180, 140, 200];

    let s_two = PipelineState3d {
        textures: [Some(TextureUnitState::new(k_pot)); 2],
        ..base
    };
    let uv_tc = Some(TextureCoords3d::Uv(&uv));
    let b_two = batch_for(&quad, None, def, [uv_tc, uv_tc], Some(&indices));
    assert_parity("fallback_2tex", (w, h), bg, setup, &[(&s_two, &b_two)], 0);

    let s_proj = PipelineState3d {
        textures: [Some(TextureUnitState::new(k_pot)), None],
        ..base
    };
    let b_proj = batch_for(
        &quad,
        None,
        def,
        [Some(TextureCoords3d::Projective(&proj_uv)), None],
        Some(&indices),
    );
    assert_parity("fallback_proj", (w, h), bg, setup, &[(&s_proj, &b_proj)], 0);

    let u_decal = unit_with(
        k_npot,
        FilterMode::Nearest,
        FilterMode::Nearest,
        WrapMode::Repeat,
        TexEnvMode::Decal,
    );
    let s_npot = PipelineState3d {
        textures: [Some(u_decal), None],
        fog: Some(FogState {
            mode: FogMode::Exp2 { density: 0.4 },
            color: [0.5, 0.5, 0.5, 1.0],
        }),
        color_write_mask: [true, false, true, true],
        blend: Some(BlendFunc::MODULATE),
        ..base
    };
    let b_one = batch_for(&quad, None, def, [uv_tc, None], Some(&indices));
    assert_parity("fallback_npot", (w, h), bg, setup, &[(&s_npot, &b_one)], 0);

    let s_a8 = PipelineState3d {
        textures: [Some(TextureUnitState::new(k_a8)), None],
        ..base
    };
    assert_parity("fallback_a8", (w, h), bg, setup, &[(&s_a8, &b_one)], 0);
}
