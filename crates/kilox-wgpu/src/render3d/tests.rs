// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, CompareFunc, Point, PrimitiveKind, RenderTargetId, TextureId,
    TextureUnitState,
};

use super::*;

#[path = "../../../kilox-3d/tests/support/fixed_function.rs"]
mod fixed_function;

const TARGET: RenderTarget3d = RenderTarget3d::Screen {
    width: 8,
    height: 8,
};
const CLIP: Rect = Rect {
    origin: Point { x: 0, y: 0 },
    width: 8,
    height: 8,
};
const VIEW: Viewport3d = Viewport3d {
    x: 0,
    y: 0,
    width: 8,
    height: 8,
    min_depth: 0.,
    max_depth: 1.,
};

fn renderer() -> Option<(std::sync::MutexGuard<'static, ()>, WgpuRenderer3d)> {
    let (serial, device, queue) = crate::tests::test_device()?;
    let renderer = WgpuRenderer3d::new(device, queue).expect("compile fixed-function GPU shaders");
    Some((serial, renderer))
}

fn quad(positions: &[[f32; 3]], color: [u8; 4]) -> DrawBatch3d<'_> {
    DrawBatch3d {
        primitive: PrimitiveKind::TriangleStrip,
        positions,
        position_w: None,
        normals: None,
        colors: None,
        default_color: color,
        tex_coords: [None; 2],
        indices: None,
    }
}

fn positions(z: f32) -> [[f32; 3]; 4] {
    [[-1., -1., z], [1., -1., z], [-1., 1., z], [1., 1., z]]
}

#[test]
fn shared_fixed_function_pixels() {
    if let Some((_serial, mut gpu)) = renderer() {
        fixed_function::geometry(&mut gpu);
        fixed_function::lines(&mut gpu);
        fixed_function::fragments(&mut gpu);
        fixed_function::fog(&mut gpu);
        fixed_function::textures(&mut gpu);
        fixed_function::second_texture(&mut gpu);
        fixed_function::lights(&mut gpu);
        fixed_function::polygon_slope(&mut gpu);
        fixed_function::mascot_blending_and_colorkey(&mut gpu);
    }
}

#[test]
fn bound_color_and_depth_stay_on_the_gpu_across_draw_calls() {
    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let mut framebuffer = Surface::new(8, 8, 0x1234_5678).unwrap();
    let mut immediate = Surface::new(8, 8, 0xff11_2233).unwrap();
    let mut depth = [0.5f32.to_bits(); 56];
    let state = PipelineState3d {
        viewport: VIEW,
        ..Default::default()
    };
    let near = positions(-0.5);
    let far = positions(0.5);
    let red = quad(&near, [255, 0, 0, 255]);
    let green = quad(&far, [0, 255, 0, 255]);
    let other = RenderTarget3d::Offscreen {
        id: RenderTargetId::LcduiImage(1),
        width: 8,
        height: 8,
    };

    gpu.begin_target(TARGET, CLIP, true, Some(&framebuffer))
        .unwrap();
    gpu.clear(
        Clear3d {
            depth: Some(0.9),
            ..Default::default()
        },
        VIEW,
        None,
    )
    .unwrap();
    gpu.draw(&state, &red).unwrap();
    gpu.draw(&state, &green).unwrap();
    gpu.draw(&state, &green).unwrap();
    let resident = gpu.transfer_stats();
    assert_eq!(resident.color_uploads, 1);
    assert_eq!(resident.color_readbacks, 0);
    assert_eq!(resident.depth_uploads, 0);
    assert_eq!(resident.depth_readbacks, 0);
    assert_eq!(resident.draw_submissions, 3);
    assert_eq!(resident.draw_pipeline_creations, 1);
    eprintln!("before bound resolve or immediate draw: {resident:?}");

    gpu.draw_into(
        other,
        &mut immediate,
        Some(&mut depth),
        Rect { height: 7, ..CLIP },
        &state,
        &green,
    )
    .unwrap();
    assert!(depth.iter().all(|&d| d == 0.5f32.to_bits()));
    assert!(immediate.pixels().iter().all(|&p| p == 0xff11_2233));
    assert_eq!(
        gpu.end_target(other, None),
        Err(RenderError3d::TargetMismatch)
    );
    let mut wrong_size = Surface::new(7, 8, 0).unwrap();
    assert_eq!(
        gpu.end_target(TARGET, Some(&mut wrong_size)),
        Err(RenderError3d::TargetMismatch)
    );
    gpu.end_target(TARGET, Some(&mut framebuffer)).unwrap();
    assert!(framebuffer
        .pixels()
        .iter()
        .all(|&pixel| pixel == 0xffff_0000));
    assert!(framebuffer.is_known_opaque());
    let resolved = gpu.transfer_stats();
    assert_eq!(resolved.color_uploads, 2);
    assert_eq!(resolved.color_readbacks, 2);
    assert_eq!(resolved.depth_uploads, 1);
    assert_eq!(resolved.depth_readbacks, 1);
    eprintln!("after one immediate round trip and one bound resolve: {resolved:?}");

    gpu.begin_target(other, CLIP, false, None).unwrap();
    gpu.end_target(other, Some(&mut framebuffer)).unwrap();
    assert!(framebuffer
        .pixels()
        .iter()
        .all(|&pixel| pixel == 0xff00_0000));
    gpu.begin_target(TARGET, CLIP, false, None).unwrap();
    let reads = gpu.transfer_stats().color_readbacks;
    gpu.end_target(TARGET, None).unwrap();
    assert_eq!(gpu.transfer_stats().color_readbacks, reads);
    gpu.begin_target(TARGET, CLIP, false, None).unwrap();
    gpu.invalidate_caches();
    assert_eq!(
        gpu.end_target(TARGET, None),
        Err(RenderError3d::NoActiveTarget)
    );
}

#[test]
fn background_border_and_repeat_keep_clear_alpha_and_logical_origin() {
    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let mut bg = Surface::new(2, 2, 0).unwrap();
    bg.pixels_mut()
        .copy_from_slice(&[0x12ff_0000, 0x3400_ff00, 0x5600_00ff, 0x78ff_ffff]);
    let mut dst = Surface::new(8, 8, 0).unwrap();
    gpu.begin_target(TARGET, CLIP, true, None).unwrap();
    gpu.clear(
        Clear3d {
            color: Some(0x9a12_3456),
            depth: Some(0.5),
            background_image: Some(BackgroundBlit {
                image: &bg,
                crop_x: -1,
                crop_y: -1,
                crop_width: 4,
                crop_height: 4,
                mode_x: BackgroundRepeat::Repeat,
                mode_y: BackgroundRepeat::Border,
            }),
        },
        Viewport3d {
            x: 2,
            y: 2,
            ..Viewport3d::full(4, 4)
        },
        None,
    )
    .unwrap();
    gpu.end_target(TARGET, Some(&mut dst)).unwrap();
    let pixel = |x: usize, y: usize| dst.pixels()[y * 8 + x];
    assert_eq!(pixel(1, 3), 0xff00_0000);
    assert_eq!(pixel(2, 2), 0x9a12_3456);
    assert_eq!(pixel(2, 3), 0x3400_ff00);
    assert_eq!(pixel(3, 3), 0x12ff_0000);
    assert_eq!(pixel(3, 4), 0x5600_00ff);
    assert_eq!(pixel(5, 4), 0x5600_00ff);
    assert_eq!(pixel(3, 5), 0x9a12_3456);
    assert!(!dst.is_known_opaque());
}

#[test]
fn indexed_fan_reverse_depth_and_texture_retention() {
    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let mut dst = Surface::new(8, 8, 0xff00_0000).unwrap();
    let key = TextureKey {
        id: TextureId::Gles { levels: 9 },
        version: 1,
    };
    let other_api = TextureKey {
        id: TextureId::M3g {
            pixels: 9,
            mipmaps: true,
        },
        ..key
    };
    let upload = TextureUpload {
        key,
        width: 2,
        height: 2,
        format: TextureFormat3d::Rgb24,
        pixels: &[200, 0, 0, 0, 0, 200, 200, 0, 0, 0, 0, 200],
        generate_mipmaps: true,
    };
    gpu.sync_texture(upload).unwrap();
    gpu.sync_texture(TextureUpload {
        key: other_api,
        pixels: &[255; 12],
        ..upload
    })
    .unwrap();
    let invalid = TextureKey { version: 2, ..key };
    assert_eq!(
        gpu.sync_texture_levels(
            invalid,
            (2, 2),
            TextureFormat3d::Rgb24,
            &[&[0; 12], &[0; 2]]
        ),
        Err(RenderError3d::InvalidTexture)
    );
    assert!(gpu.has_texture(key));
    assert!(gpu.has_texture(other_api));
    assert!(!gpu.has_texture(invalid));
    gpu.retain_textures(&mut |owner| owner == 9);
    assert!(gpu.has_texture(key) && gpu.has_texture(other_api));

    let points = positions(0.5);
    let indices = [0, 1, 3, 2];
    let source = [[0., 0., 2.], [64., 0., 2.], [0., 64., 2.], [64., 64., 2.]];
    let mut textured = quad(&points, [255; 4]);
    textured.primitive = PrimitiveKind::TriangleFan;
    textured.indices = Some(&indices);
    textured.tex_coords[0] = Some(kilox_host::TextureCoords3d::Projective(&source));
    let mut unit = TextureUnitState::new(key);
    unit.min_filter = kilox_host::FilterMode::NearestMipmapNearest;
    let mut state = PipelineState3d {
        viewport: Viewport3d {
            min_depth: 1.,
            max_depth: 0.,
            ..VIEW
        },
        depth_test: false,
        textures: [Some(unit), None],
        ..Default::default()
    };
    let mut depth = [1.0f32.to_bits(); 64];
    gpu.draw_into(TARGET, &mut dst, Some(&mut depth), CLIP, &state, &textured)
        .unwrap();
    assert!(dst.pixels().iter().all(|&p| p == 0xff64_0064));
    assert!(depth.iter().all(|&d| d == 0.25f32.to_bits()));

    state.depth_test = true;
    state.depth_func = CompareFunc::Greater;
    state.depth_write = false;
    state.textures = [None; 2];
    let red = positions(-0.5);
    gpu.draw_into(
        TARGET,
        &mut dst,
        Some(&mut depth),
        CLIP,
        &state,
        &quad(&red, [255, 0, 0, 255]),
    )
    .unwrap();
    assert!(dst.pixels().iter().all(|&p| p == 0xffff_0000));
    assert!(depth.iter().all(|&d| d == 0.25f32.to_bits()));
    gpu.retain_textures(&mut |owner| owner != 9);
    assert!(!gpu.has_texture(key) && !gpu.has_texture(other_api));
}

#[test]
fn gpu_validation_and_device_loss_return_typed_errors() {
    let Some((_serial, device, queue)) = crate::tests::fresh_test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::new(device, queue).expect("compile fixed-function GPU shaders");
    let p = positions(0.);
    let triangle = quad(&p, [255; 4]);
    let base = PipelineState3d {
        viewport: VIEW,
        ..Default::default()
    };
    gpu.begin_target(TARGET, CLIP, false, None).unwrap();
    assert_eq!(gpu.transfer_stats().draw_submissions, 0);
    assert!(matches!(
        gpu.gpu
            .checked(|| gpu.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: gpu.gpu.device.limits().max_buffer_size + 1,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            })),
        Err(RenderError3d::BackendFailure),
    ));
    gpu.gpu.device.destroy();
    assert_eq!(
        gpu.draw(&base, &triangle),
        Err(RenderError3d::BackendFailure)
    );
    gpu.invalidate_caches();
}

#[test]
fn uniform_state_and_offset_values_reuse_pipelines() {
    use kilox_host::{FogMode, FogState, Light3d, ShadingMode};

    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let vertices = positions(0.);
    let triangle = quad(&vertices, [255, 0, 0, 255]);
    let key = TextureKey {
        id: TextureId::Gles { levels: 17 },
        version: 0,
    };
    gpu.sync_texture(TextureUpload {
        key,
        width: 1,
        height: 1,
        format: TextureFormat3d::Rgba32,
        pixels: &[255; 4],
        generate_mipmaps: false,
    })
    .unwrap();
    let mut state = PipelineState3d {
        viewport: VIEW,
        depth_func: CompareFunc::Always,
        ..Default::default()
    };
    let mut dst = Surface::new(8, 8, 0).unwrap();
    gpu.begin_target(TARGET, CLIP, true, None).unwrap();
    let mut cold = std::time::Duration::ZERO;
    let mut warm = std::time::Duration::ZERO;
    for i in 0..16 {
        let started = std::time::Instant::now();
        state.lighting_enabled = i % 2 == 0;
        state.light_count = 1;
        state.lights[0] = Light3d::default();
        state.shading = if i % 2 == 0 {
            ShadingMode::Toon {
                threshold: 0.5,
                high: 1.,
                low: 0.5,
            }
        } else {
            ShadingMode::Flat
        };
        state.perspective_correction = i % 2 != 0;
        state.fog = (i % 3 != 0).then_some(FogState {
            mode: FogMode::Exp2 {
                density: i as f32 * 0.125,
            },
            color: [0., 0., 1., 1.],
        });
        state.textures[1] = (i % 4 == 0).then_some(TextureUnitState::new(key));
        state.polygon_offset_units = 0.;
        gpu.draw(&state, &triangle).unwrap();
        state.polygon_offset_units = 1.0 + i as f32 * 0.5;
        gpu.draw(&state, &triangle).unwrap();
        let points = DrawBatch3d {
            primitive: PrimitiveKind::Points,
            positions: &[[0.125, -0.125, 0.]],
            ..triangle
        };
        gpu.draw(&state, &points).unwrap();
        let lines = DrawBatch3d {
            primitive: PrimitiveKind::Lines,
            positions: &[[-0.625, 0.625, 0.], [0.625, 0.625, 0.]],
            ..triangle
        };
        gpu.draw(&state, &lines).unwrap();
        if i == 0 {
            cold = started.elapsed();
        } else {
            warm += started.elapsed();
        }
    }
    let stats = gpu.transfer_stats();
    assert_eq!(stats.draw_submissions, 64);
    assert_eq!(stats.draw_pipeline_creations, 4);
    assert_eq!(stats.color_uploads, 0);
    assert_eq!(stats.color_readbacks, 0);
    eprintln!(
        "F.4 cache: 64 draws, 4 created, 60 reused (93.75%); CPU submit (4 draws) cold {:.3} ms, warm mean {:.3} ms",
        cold.as_secs_f64() * 1_000.0,
        warm.as_secs_f64() * 1_000.0 / 15.0,
    );
    gpu.end_target(TARGET, Some(&mut dst)).unwrap();
    assert!(dst.pixels().iter().all(|&p| p == 0xffff_0000));
}

#[test]
fn batched_draws_share_render_pass_and_preserve_pixel_parity() {
    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let full = positions(0.0);
    let mut dst = Surface::new(8, 8, 0).unwrap();
    gpu.begin_target(TARGET, CLIP, true, None).unwrap();
    gpu.clear(
        Clear3d {
            color: Some(0xff00_0000),
            depth: Some(1.0),
            ..Default::default()
        },
        VIEW,
        None,
    )
    .unwrap();
    let mut expected = [0u32; 64];
    for y in 0..8u32 {
        for x in 0..8u32 {
            let idx = (y * 8 + x) as usize;
            let r = (x * 32 + 15) as u8;
            let g = (y * 32 + 15) as u8;
            let b = ((x ^ y) * 32 + 15) as u8;
            expected[idx] = u32::from_be_bytes([255, r, g, b]);
            let use_uniform_color = idx % 2 == 1;
            let mut state = PipelineState3d {
                viewport: VIEW,
                scissor: Some(Rect {
                    origin: Point {
                        x: x as i32,
                        y: y as i32,
                    },
                    width: 1,
                    height: 1,
                }),
                depth_func: if use_uniform_color {
                    CompareFunc::Always
                } else {
                    CompareFunc::Lequal
                },
                lighting_enabled: use_uniform_color,
                light_count: 0,
                global_ambient: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            };
            let vertex_color = if use_uniform_color {
                state.material.ambient = [0.0, 0.0, 0.0, 1.0];
                state.material.diffuse = [0.0, 0.0, 0.0, 1.0];
                state.material.emissive = [
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    1.0,
                ];
                [0, 0, 0, 255]
            } else {
                [r, g, b, 255]
            };
            gpu.draw(&state, &quad(&full, vertex_color)).unwrap();
        }
    }
    gpu.end_target(TARGET, Some(&mut dst)).unwrap();
    let stats = gpu.transfer_stats();
    assert_eq!(stats.draw_submissions, 64);
    assert!(
        stats.queue_submits <= 2,
        "expected <= 2 queue submits for 64 batched draws, got {}",
        stats.queue_submits
    );
    assert_eq!(stats.queue_submits, 1);
    assert_eq!(dst.pixels(), &expected);

    // Overflow the 256-slot uniform ring inside a single target pass and verify
    // it flushes automatically and continues recording into a fresh batch.
    gpu.begin_target(TARGET, CLIP, false, None).unwrap();
    let before_submits = gpu.transfer_stats().queue_submits;
    let before_draws = gpu.transfer_stats().draw_submissions;
    let base_state = PipelineState3d {
        viewport: VIEW,
        ..Default::default()
    };
    for i in 0..260u32 {
        let color = [((i + 1) & 0xff) as u8, 0x40, 0x80, 0xff];
        gpu.draw(&base_state, &quad(&full, color)).unwrap();
    }
    gpu.end_target(TARGET, Some(&mut dst)).unwrap();
    let after = gpu.transfer_stats();
    assert_eq!(after.draw_submissions - before_draws, 260);
    assert_eq!(after.queue_submits - before_submits, 2);
    assert!(dst.pixels().iter().all(|&p| p == 0xff04_4080));
}

#[test]
fn draw_clear_draw_flushes_in_exact_order() {
    let Some((_serial, mut gpu)) = renderer() else {
        return;
    };
    let near = positions(-0.5);
    let mid = positions(0.0);
    let mut dst = Surface::new(8, 8, 0).unwrap();
    gpu.begin_target(TARGET, CLIP, true, None).unwrap();
    gpu.clear(
        Clear3d {
            color: Some(0xff00_0000),
            depth: Some(1.0),
            ..Default::default()
        },
        VIEW,
        None,
    )
    .unwrap();
    let state = PipelineState3d {
        viewport: VIEW,
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    // First draw covers the entire 8x8 target with near red (z = -0.5 -> depth 0.25).
    gpu.draw(&state, &quad(&near, [255, 0, 0, 255])).unwrap();
    // Clear only the right half (x = 4..8) to blue and depth = 1.0.
    // This must flush the red draw first so left half keeps red color + 0.25 depth.
    gpu.clear(
        Clear3d {
            color: Some(0xff00_00ff),
            depth: Some(1.0),
            ..Default::default()
        },
        VIEW,
        Some(Rect {
            origin: Point { x: 4, y: 0 },
            width: 4,
            height: 8,
        }),
    )
    .unwrap();
    // Second draw covers the bottom half (y = 4..8) at mid depth (z = 0.0 -> depth 0.5).
    // Left half fails depth test (0.5 !< 0.25 -> stays red); right half passes (0.5 < 1.0 -> green).
    let bottom_state = PipelineState3d {
        scissor: Some(Rect {
            origin: Point { x: 0, y: 4 },
            width: 8,
            height: 4,
        }),
        ..state
    };
    gpu.draw(&bottom_state, &quad(&mid, [0, 255, 0, 255]))
        .unwrap();
    gpu.end_target(TARGET, Some(&mut dst)).unwrap();

    let stats = gpu.transfer_stats();
    assert_eq!(stats.draw_submissions, 2);
    assert_eq!(stats.queue_submits, 2);
    for y in 0..8usize {
        for x in 0..8usize {
            let expected = match (x >= 4, y >= 4) {
                (false, _) => 0xffff_0000, // first draw survived clear and blocked second draw
                (true, false) => 0xff00_00ff, // clear overwrote first draw
                (true, true) => 0xff00_ff00, // second draw rendered on top of clear
            };
            assert_eq!(dst.pixels()[y * 8 + x], expected, "pixel ({x}, {y})");
        }
    }
}
