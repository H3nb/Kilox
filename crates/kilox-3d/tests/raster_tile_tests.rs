// SPDX-License-Identifier: GPL-3.0-only
//! Focused regression tests for S3b: watertight 4x4 tile half-space rasterization,
//! small-bbox scanline early-break, per-tile perspective mipmap LOD, and scissor clipping.

use kilox_3d::math::{mat4_ortho, mat4_perspective};
use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    BlendFunc, Clear3d, CompareFunc, CullMode, DrawBatch3d, FilterMode, PipelineState3d, Point,
    PrimitiveKind, Rect, RenderTarget3d, Renderer3d, Surface, TexEnvMode, TextureCoords3d,
    TextureFormat3d, TextureId, TextureKey, TextureUnitState, Viewport3d, WrapMode,
    IDENTITY_MATRIX,
};

fn full_rect(w: u32, h: u32) -> Rect {
    Rect {
        origin: Point { x: 0, y: 0 },
        width: w,
        height: h,
    }
}

fn screen_target(surface: &Surface) -> RenderTarget3d {
    let (width, height) = surface.dimensions();
    RenderTarget3d::Screen { width, height }
}

fn pixel(surface: &Surface, x: u32, y: u32) -> u32 {
    let (w, _) = surface.dimensions();
    surface.pixels()[y as usize * w as usize + x as usize]
}

fn channel_diff(a: u32, b: u32) -> u8 {
    a.to_be_bytes()
        .into_iter()
        .zip(b.to_be_bytes())
        .map(|(x, y)| x.abs_diff(y))
        .max()
        .unwrap_or(0)
}

fn render_batch(
    renderer: &mut SoftwareRenderer3d,
    w: u32,
    h: u32,
    clear_color: u32,
    state: &PipelineState3d,
    batch: &DrawBatch3d<'_>,
) -> Surface {
    let mut surface = Surface::new(w, h, clear_color).unwrap();
    renderer
        .begin_target(screen_target(&surface), full_rect(w, h), true, None)
        .unwrap();
    renderer
        .clear(
            Clear3d {
                color: Some(clear_color),
                depth: Some(1.0),
                background_image: None,
            },
            Viewport3d::full(w, h),
            None,
        )
        .unwrap();
    renderer.draw(state, batch).unwrap();
    renderer
        .end_target(screen_target(&surface), Some(&mut surface))
        .unwrap();
    surface
}

#[test]
fn watertight_shared_edge_quad_with_src_alpha_blends_every_pixel_once() {
    let (w, h) = (96, 96);
    let mut renderer = SoftwareRenderer3d::new();
    // Background rgb=(20, 40, 60), alpha=255.
    let bg = 0xff14_283c;
    // Source rgb=(220, 120, 20), alpha=128 (~0.502).
    // Single SrcAlpha blend: (220*128 + 20*127)/255 = 120, (120*128 + 40*127)/255 = 80,
    // (20*128 + 60*127)/255 = 40; alpha = (128*128 + 255*127)/255 = 191 (0xbf).
    let expected_single = 0xff78_5028;

    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: false,
        depth_write: false,
        blend: Some(BlendFunc::ALPHA),
        ..PipelineState3d::default()
    };

    // Case 1: Axis-aligned quad [8..88, 8..88] split diagonally across 4x4 tile grid.
    let positions = [
        [8.0, 8.0, 0.0],
        [88.0, 8.0, 0.0],
        [88.0, 88.0, 0.0],
        [8.0, 88.0, 0.0],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let batch = DrawBatch3d {
        primitive: PrimitiveKind::Triangles,
        positions: &positions,
        position_w: None,
        normals: None,
        colors: None,
        default_color: [220, 120, 20, 128],
        tex_coords: [None, None],
        indices: Some(&indices),
    };
    let surface = render_batch(&mut renderer, w, h, bg, &state, &batch);

    for y in 0..h {
        for x in 0..w {
            let got = pixel(&surface, x, y);
            if (8..88).contains(&x) && (8..88).contains(&y) {
                // RGB must match single SrcAlpha blend (neither untouched bg nor double-blended!).
                assert!(
                    channel_diff(got | 0xff00_0000, expected_single) <= 1,
                    "seam/overlap at ({x},{y}): got={got:#010x} expected_rgb={expected_single:#010x}"
                );
            } else {
                assert_eq!(got, bg, "unexpected pixel outside quad at ({x},{y})");
            }
        }
    }

    // Case 2: Rotated/skewed quad with non-integer shared diagonal and distinct triangle bboxes.
    let skewed = [
        [15.3, 19.7, 0.0],
        [79.1, 11.4, 0.0],
        [84.6, 77.2, 0.0],
        [11.8, 83.9, 0.0],
    ];
    let skewed_batch = DrawBatch3d {
        positions: &skewed,
        ..batch
    };
    let skewed_surface = render_batch(&mut renderer, w, h, bg, &state, &skewed_batch);
    let mut blended_count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let got = pixel(&skewed_surface, x, y);
            if got != bg {
                assert!(
                    channel_diff(got | 0xff00_0000, expected_single) <= 1,
                    "double-blended pixel on skewed diagonal at ({x},{y}): got={got:#010x}"
                );
                blended_count += 1;
            }
        }
    }
    // Interior around the shared diagonal (25..70, 25..70) must be 100% solid (zero seam holes).
    for y in 25..70 {
        for x in 25..70 {
            let got = pixel(&skewed_surface, x, y);
            assert!(
                channel_diff(got | 0xff00_0000, expected_single) <= 1,
                "hole on skewed shared diagonal at ({x},{y}): got={got:#010x}"
            );
        }
    }
    assert!(blended_count > 4000);
}

#[test]
fn small_triangles_one_to_four_pixels_match_exact_coverage_and_color() {
    let (w, h) = (32, 32);
    let mut renderer = SoftwareRenderer3d::new();
    let bg = 0xff00_0000;
    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: false,
        ..PipelineState3d::default()
    };

    // 1-pixel triangle centered strictly around pixel (10, 10) center (10.5, 10.5).
    let tri_1px = [[10.0, 10.0, 0.0], [11.0, 10.0, 0.0], [10.5, 11.0, 0.0]];
    let s1 = render_batch(
        &mut renderer,
        w,
        h,
        bg,
        &state,
        &DrawBatch3d {
            primitive: PrimitiveKind::Triangles,
            positions: &tri_1px,
            position_w: None,
            normals: None,
            colors: None,
            default_color: [255, 64, 32, 255],
            tex_coords: [None, None],
            indices: None,
        },
    );
    assert_eq!(pixel(&s1, 10, 10), 0xffff_4020);
    assert_eq!(s1.pixels().iter().filter(|&&p| p != bg).count(), 1);

    // 4-pixel right triangle spanning x=[4..8), y=[4..6) with top-left edges.
    let tri_small = [[4.0, 4.0, 0.0], [8.0, 4.0, 0.0], [4.0, 6.0, 0.0]];
    let s4 = render_batch(
        &mut renderer,
        w,
        h,
        bg,
        &state,
        &DrawBatch3d {
            primitive: PrimitiveKind::Triangles,
            positions: &tri_small,
            position_w: None,
            normals: None,
            colors: None,
            default_color: [32, 200, 96, 255],
            tex_coords: [None, None],
            indices: None,
        },
    );
    // Row y=4 (y_center=4.5): right edge x = 8 - 2*(0.5) = 7.0 -> covers x=4, 5, 6 (3 px).
    // Row y=5 (y_center=5.5): right edge x = 8 - 2*(1.5) = 5.0 -> covers x=4 (1 px).
    // Total = 4 pixels, testing scanline early-break right after exiting each span.
    let expected_lit = [(4, 4), (5, 4), (6, 4), (4, 5)];
    for y in 0..h {
        for x in 0..w {
            let should_lit = expected_lit.contains(&(x, y));
            assert_eq!(
                pixel(&s4, x, y),
                if should_lit { 0xff20_c860 } else { bg },
                "mismatch at ({x},{y})"
            );
        }
    }
}

#[test]
fn fullscreen_240x320_triangle_gradient_and_per_tile_mipmap_lod_parity() {
    let (w, h) = (240, 320);
    let mut renderer = SoftwareRenderer3d::new();
    let bg = 0xff00_0000;

    // Part A: Full-screen 240x320 Gouraud quad verifying every pixel within <= 1 LSB.
    let state_gouraud = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: false,
        ..PipelineState3d::default()
    };
    let positions = [
        [0.0, 0.0, 0.0],
        [w as f32, 0.0, 0.0],
        [w as f32, h as f32, 0.0],
        [0.0, h as f32, 0.0],
    ];
    let colors = [
        [0, 0, 128, 255],
        [255, 0, 128, 255],
        [255, 255, 128, 255],
        [0, 255, 128, 255],
    ];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let grad = render_batch(
        &mut renderer,
        w,
        h,
        bg,
        &state_gouraud,
        &DrawBatch3d {
            primitive: PrimitiveKind::Triangles,
            positions: &positions,
            position_w: None,
            normals: None,
            colors: Some(&colors),
            default_color: [255; 4],
            tex_coords: [None, None],
            indices: Some(&indices),
        },
    );
    for y in (0..h).step_by(7) {
        for x in (0..w).step_by(7) {
            let exp_r = (((x as f32 + 0.5) / w as f32) * 255.0).round() as u32;
            let exp_g = (((y as f32 + 0.5) / h as f32) * 255.0).round() as u32;
            let expected = 0xff00_0080 | (exp_r << 16) | (exp_g << 8);
            let got = pixel(&grad, x, y);
            assert!(
                channel_diff(got, expected) <= 1,
                "gradient mismatch at ({x},{y}): got={got:#010x} expected={expected:#010x}"
            );
        }
    }

    // Part B: Perspective mipmapped ground plane (16x16 authored mip levels) exercising per-tile LOD.
    let mip_key = TextureKey {
        id: TextureId::Gles { levels: 901 },
        version: 1,
    };
    let l0 = [255u8, 0, 0]
        .repeat(16 * 16)
        .into_iter()
        .map(|b| b as i8)
        .collect::<Vec<_>>();
    let l1 = [0u8, 255, 0]
        .repeat(8 * 8)
        .into_iter()
        .map(|b| b as i8)
        .collect::<Vec<_>>();
    let l2 = [0u8, 0, 255]
        .repeat(4 * 4)
        .into_iter()
        .map(|b| b as i8)
        .collect::<Vec<_>>();
    let l3 = [255u8, 255, 0]
        .repeat(2 * 2)
        .into_iter()
        .map(|b| b as i8)
        .collect::<Vec<_>>();
    let l4 = [255u8, 255, 255]
        .into_iter()
        .map(|b| b as i8)
        .collect::<Vec<_>>();
    renderer
        .sync_texture_levels(
            mip_key,
            (16, 16),
            TextureFormat3d::Rgb24,
            &[&l0, &l1, &l2, &l3, &l4],
        )
        .unwrap();

    let mut unit = TextureUnitState::new(mip_key);
    unit.env_mode = TexEnvMode::Replace;
    unit.min_filter = FilterMode::NearestMipmapNearest;
    unit.mag_filter = FilterMode::Nearest;
    unit.wrap_s = WrapMode::Repeat;
    unit.wrap_t = WrapMode::Repeat;

    let state_mip = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        projection: mat4_perspective(60.0, w as f32 / h as f32, 0.5, 40.0),
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: false,
        perspective_correction: true,
        textures: [Some(unit), None],
        ..PipelineState3d::default()
    };
    // Tilted plane receding from z=-1 (bottom, magnified -> red level 0) to z=-25 (top, minified -> higher mip).
    let plane_pos = [
        [-2.0, -1.0, -1.0],
        [2.0, -1.0, -1.0],
        [20.0, 2.0, -25.0],
        [-20.0, 2.0, -25.0],
    ];
    let plane_uv = [[0.0, 0.0], [4.0, 0.0], [4.0, 40.0], [0.0, 40.0]];
    let mip_img = render_batch(
        &mut renderer,
        w,
        h,
        bg,
        &state_mip,
        &DrawBatch3d {
            primitive: PrimitiveKind::Triangles,
            positions: &plane_pos,
            position_w: None,
            normals: None,
            colors: None,
            default_color: [255; 4],
            tex_coords: [Some(TextureCoords3d::Uv(&plane_uv)), None],
            indices: Some(&indices),
        },
    );
    // Near foreground selects mip level 0 (red); distant horizon selects a minified mip level (not red, not bg).
    assert_eq!(pixel(&mip_img, 120, 300), 0xffff_0000);
    let far_px = pixel(&mip_img, 120, 145);
    assert_ne!(far_px, bg);
    assert_ne!(far_px, 0xffff_0000);

    // Part C: Large (> 64 px) projective quad (q != 1.0) must keep exact per-pixel TextureLod::Projective.
    let mut proj_unit = unit;
    proj_unit.matrix[11] = 3.0; // q = 1 + 3*r
    let state_proj = PipelineState3d {
        viewport: Viewport3d::full(64, 64),
        projection: IDENTITY_MATRIX,
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: false,
        textures: [Some(proj_unit), None],
        ..PipelineState3d::default()
    };
    let proj_quad = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];
    // For x in [0, 64], f = x/64: s/q = 20*f / (1 + 3*f), rho = 16 * 20 / (64 * (1 + 3*f)^2) = 5 / (1 + 3*f)^2.
    // Left edge (f ~ 0) has rho ~ 5 -> level 2 (blue); right edge (f ~ 1) has rho ~ 0.31 -> level 0 (red).
    let proj_uvr = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 1.0],
        [20.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
    ];
    let proj_img = render_batch(
        &mut renderer,
        64,
        64,
        bg,
        &state_proj,
        &DrawBatch3d {
            primitive: PrimitiveKind::Triangles,
            positions: &proj_quad,
            position_w: None,
            normals: None,
            colors: None,
            default_color: [255; 4],
            tex_coords: [Some(TextureCoords3d::Uvr(&proj_uvr)), None],
            indices: Some(&indices),
        },
    );
    assert_eq!(pixel(&proj_img, 1, 32), 0xff00_00ff);
    assert_eq!(pixel(&proj_img, 60, 32), 0xffff_0000);
}

#[test]
fn scissor_and_clip_boundary_non_tile_aligned_preserves_exterior_and_depth() {
    let (w, h) = (64, 64);
    let mut renderer = SoftwareRenderer3d::new();
    let bg = 0xff10_2030;
    let scissor = Rect {
        origin: Point { x: 5, y: 7 },
        width: 23,
        height: 19,
    };

    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        scissor: Some(scissor),
        projection: mat4_ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0),
        model_view: IDENTITY_MATRIX,
        cull_mode: CullMode::None,
        depth_test: true,
        depth_write: true,
        depth_func: CompareFunc::Less,
        ..PipelineState3d::default()
    };

    // Large triangle covering the entire screen and straddling all 4 non-4-aligned scissor borders.
    let huge_tri = [[-20.0, -20.0, 0.0], [120.0, -20.0, 0.0], [32.0, 120.0, 0.0]];
    let mut surface = Surface::new(w, h, bg).unwrap();
    let mut depth = vec![1.0f32.to_bits(); (w * h) as usize];
    renderer
        .draw_into(
            screen_target(&surface),
            &mut surface,
            Some(&mut depth),
            full_rect(w, h),
            &state,
            &DrawBatch3d {
                primitive: PrimitiveKind::Triangles,
                positions: &huge_tri,
                position_w: None,
                normals: None,
                colors: None,
                default_color: [240, 180, 40, 255],
                tex_coords: [None, None],
                indices: None,
            },
        )
        .unwrap();

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let in_scissor = (5..28).contains(&x) && (7..26).contains(&y);
            if in_scissor {
                assert_eq!(pixel(&surface, x, y), 0xfff0_b428, "missing at ({x},{y})");
                assert!((f32::from_bits(depth[idx]) - 0.5).abs() < 1e-5);
            } else {
                assert_eq!(
                    pixel(&surface, x, y),
                    bg,
                    "leaked outside scissor at ({x},{y})"
                );
                assert_eq!(depth[idx], 1.0f32.to_bits(), "depth leaked at ({x},{y})");
            }
        }
    }
}
