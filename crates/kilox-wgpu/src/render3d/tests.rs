// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, CompareFunc, FogMode, FogState, Point, PrimitiveKind,
    RenderTargetId, ShadingMode, TexGenMode, TextureId, TextureUnitState,
};

use super::*;

#[allow(
    dead_code,
    reason = "the same suite has explicit software-only F.4 cases"
)]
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

fn renderer() -> Option<WgpuRenderer3d> {
    let (device, queue) = crate::tests::test_device()?;
    Some(WgpuRenderer3d::new(device, queue).expect("compile fixed-function GPU shaders"))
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
    if let Some(mut gpu) = renderer() {
        fixed_function::geometry(&mut gpu);
        fixed_function::fragments(&mut gpu, false);
        fixed_function::textures(&mut gpu);
    }
}

#[test]
fn bound_color_and_depth_stay_on_the_gpu_across_draw_calls() {
    let Some(mut gpu) = renderer() else { return };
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
    let Some(mut gpu) = renderer() else { return };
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
    let Some(mut gpu) = renderer() else { return };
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
fn unsupported_state_and_gpu_validation_return_typed_errors() {
    let Some(mut gpu) = renderer() else { return };
    let p = positions(0.);
    let triangle = quad(&p, [255; 4]);
    let base = PipelineState3d {
        viewport: VIEW,
        ..Default::default()
    };
    let key = TextureKey {
        id: TextureId::Gles { levels: 1 },
        version: 0,
    };
    let unit = TextureUnitState::new(key);
    gpu.begin_target(TARGET, CLIP, false, None).unwrap();
    for state in [
        PipelineState3d {
            lighting_enabled: true,
            ..base
        },
        PipelineState3d {
            fog: Some(FogState {
                mode: FogMode::Exp { density: 1. },
                color: [0.; 4],
            }),
            ..base
        },
        PipelineState3d {
            textures: [None, Some(unit)],
            ..base
        },
        PipelineState3d {
            textures: [
                Some(TextureUnitState {
                    tex_gen: TexGenMode::SphereMap,
                    ..unit
                }),
                None,
            ],
            ..base
        },
        PipelineState3d {
            shading: ShadingMode::Toon {
                threshold: 0.5,
                high: 1.,
                low: 0.,
            },
            ..base
        },
        PipelineState3d {
            polygon_offset_units: 1.,
            ..base
        },
    ] {
        assert_eq!(
            gpu.draw(&state, &triangle),
            Err(RenderError3d::BackendFailure)
        );
    }
    for primitive in [
        PrimitiveKind::Points,
        PrimitiveKind::Lines,
        PrimitiveKind::LineStrip,
        PrimitiveKind::LineLoop,
    ] {
        assert_eq!(
            gpu.draw(
                &base,
                &DrawBatch3d {
                    primitive,
                    ..triangle
                }
            ),
            Err(RenderError3d::BackendFailure)
        );
    }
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
