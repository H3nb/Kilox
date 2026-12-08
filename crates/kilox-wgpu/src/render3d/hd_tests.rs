// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, CompareFunc, CullMode, Point, PrimitiveKind, RenderTargetId,
};

use super::*;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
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

#[test]
fn bound_screen_resolves_subpixel_coverage_and_preserves_logical_clip() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let screen = RenderTarget3d::Screen {
        width: 240,
        height: 320,
    };
    let initial = Surface::new(240, 320, 0x7f10_2030).unwrap();
    let mut background = Surface::new(2, 1, 0xffa0_2030).unwrap();
    background.pixels_mut()[1] = 0x8040_b060;
    for scale in [1, 2, 3, 4] {
        let mut renderer =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        renderer
            .begin_target(screen, rect(118, 40, 4, 200), true, Some(&initial))
            .unwrap();
        renderer
            .clear(
                Clear3d {
                    background_image: Some(BackgroundBlit {
                        image: &background,
                        crop_x: 0,
                        crop_y: 0,
                        crop_width: 2,
                        crop_height: 1,
                        mode_x: BackgroundRepeat::Border,
                        mode_y: BackgroundRepeat::Border,
                    }),
                    ..Default::default()
                },
                Viewport3d {
                    x: 118,
                    y: 42,
                    ..Viewport3d::full(2, 1)
                },
                None,
            )
            .unwrap();
        renderer
            .clear(
                Clear3d {
                    color: Some(0xff00_0000),
                    depth: Some(1.0),
                    ..Default::default()
                },
                Viewport3d::full(240, 320),
                Some(rect(119, 80, 4, 140)),
            )
            .unwrap();
        let state = PipelineState3d {
            viewport: Viewport3d {
                x: 60,
                ..Viewport3d::full(120, 320)
            },
            scissor: Some(rect(119, 100, 4, 100)),
            ..PipelineState3d::default()
        };
        // The left edge falls inside logical pixel 120. At 4x one sample
        // falls to its left and three to its right.
        let x = 0.3 / 60.0;
        let quad = [
            [x, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [x, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        renderer
            .draw(
                &state,
                &batch(PrimitiveKind::TriangleStrip, &quad, [255, 0, 0, 255]),
            )
            .unwrap();
        let hd = renderer.screen_color_attachment().unwrap();
        assert_eq!((hd.width(), hd.height()), (240 * scale, 320 * scale));
        if scale == 4 {
            assert!(hd.width() as usize * hd.height() as usize > kilox_host::MAX_PIXELS);
            let raw = crate::tests::readback(&device, &queue, hd);
            let row = 110 * 4 * hd.width() as usize;
            assert_eq!(
                &raw[row + 480..row + 484],
                &[
                    [0, 0, 0, 255],
                    [255, 0, 0, 255],
                    [255, 0, 0, 255],
                    [255, 0, 0, 255],
                ]
            );
        }
        let mut logical = Surface::new(240, 320, 0).unwrap();
        renderer.end_target(screen, Some(&mut logical)).unwrap();
        assert_eq!(logical.dimensions(), (240, 320));
        let get = |x, y| logical.pixels()[y * 240 + x];
        let red = [255, 128, 170, 191][(scale - 1) as usize];
        assert_eq!(get(120usize, 110usize), 0xff00_0000 | red << 16);
        assert_eq!(get(121, 110), 0xffff_0000);
        assert_eq!(get(120, 99), 0xff00_0000);
        assert_eq!(get(118, 110), 0x7f10_2030);
        assert_eq!(get(122, 110), 0x7f10_2030);
        assert_eq!(get(118, 42), 0xffa0_2030);
        assert_eq!(get(119, 42), 0x8040_b060);
        assert_eq!(get(120, 42), 0x7f10_2030);
        assert_eq!(
            renderer.screen_color_attachment().unwrap().width(),
            240 * scale
        );
        assert_eq!(renderer.transfer_stats().color_uploads, 1);
        assert_eq!(renderer.transfer_stats().color_readbacks, 1);
    }
}

#[test]
fn immediate_screen_pairs_color_and_depth_and_offscreen_stays_logical() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let screen = RenderTarget3d::Screen {
        width: 8,
        height: 8,
    };
    let offscreen = RenderTarget3d::Offscreen {
        id: RenderTargetId::LcduiImage(1),
        width: 8,
        height: 8,
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 4).unwrap();
    let clip = rect(0, 0, 8, 6);
    let state = PipelineState3d {
        viewport: Viewport3d::full(8, 8),
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    let near_edge = [
        [0.15, -1., -0.5],
        [1., -1., -0.5],
        [0.15, 1., -0.5],
        [1., 1., -0.5],
    ];
    let far = [
        [-1., -1., 0.5],
        [1., -1., 0.5],
        [-1., 1., 0.5],
        [1., 1., 0.5],
    ];
    let near = batch(PrimitiveKind::TriangleStrip, &near_edge, [255, 0, 0, 255]);
    let far = batch(PrimitiveKind::TriangleStrip, &far, [0, 255, 0, 255]);
    let mut image = Surface::new(8, 8, 0x7f10_2030).unwrap();
    let mut depth = [1.0f32.to_bits(); 48];
    gpu.begin_target(offscreen, clip, true, None).unwrap();
    assert_eq!(gpu.active.as_ref().unwrap().attachments.color.width(), 8);
    assert!(gpu.screen_color_attachment().is_none());
    gpu.draw_into(screen, &mut image, Some(&mut depth), clip, &state, &near)
        .unwrap();
    assert_eq!(image.pixels()[4], 0xffff_0000);
    assert_eq!(depth[4], 0.25f32.to_bits());
    assert_eq!(depth[3], 1.0f32.to_bits());
    assert_eq!(
        gpu.immediate_screen_color_attachment().unwrap().size(),
        target::extent((32, 32))
    );
    gpu.draw_into(screen, &mut image, Some(&mut depth), clip, &state, &far)
        .unwrap();
    assert_eq!(image.pixels()[3], 0xff00_ff00);
    assert_eq!(depth[3], 0.75f32.to_bits());
    assert_eq!(image.pixels()[4], 0xffff_0000);
    assert_eq!(depth[4], 0.25f32.to_bits());
    assert_eq!(image.pixels()[6 * 8], 0x7f10_2030);
    let mut dst = Surface::new(8, 8, 0).unwrap();
    gpu.end_target(offscreen, Some(&mut dst)).unwrap();
    assert!(dst.pixels().iter().all(|&p| p == 0xff00_0000));
    gpu.draw_into(offscreen, &mut dst, None, clip, &state, &near)
        .unwrap();
    assert_eq!(dst.pixels()[4], 0xff00_0000); // center .5 is outside the near quad
    assert_eq!(dst.pixels()[5], 0xffff_0000);
    assert!(gpu.immediate_screen_color_attachment().is_none());
}

#[test]
fn hd_points_and_lines_keep_their_logical_width() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let screen = RenderTarget3d::Screen {
        width: 8,
        height: 8,
    };
    gpu.begin_target(screen, rect(0, 0, 8, 8), false, None)
        .unwrap();
    let state = PipelineState3d {
        viewport: Viewport3d::full(8, 8),
        cull_mode: CullMode::Both,
        ..Default::default()
    };
    // Logical point lies within (1,2). Line is one pixel thick across y=4..5.
    gpu.draw(
        &state,
        &batch(
            PrimitiveKind::Points,
            &[[-0.6875, 0.4375, 0.]],
            [255, 0, 0, 255],
        ),
    )
    .unwrap();
    gpu.draw(
        &state,
        &batch(
            PrimitiveKind::Lines,
            &[[-0.75, -0.125, 0.], [0.75, -0.125, 0.]],
            [0, 255, 0, 255],
        ),
    )
    .unwrap();
    let raw = crate::tests::readback(&device, &queue, gpu.screen_color_attachment().unwrap());
    assert_eq!(raw.iter().filter(|&&p| p == [255, 0, 0, 255]).count(), 16);
    for y in 0..32 {
        assert_eq!(raw[y * 32 + 16] == [0, 255, 0, 255], (16..20).contains(&y));
    }
    gpu.end_target(screen, None).unwrap();
    assert_eq!(gpu.transfer_stats().color_readbacks, 0);
}

#[test]
fn scale_limits_account_for_depth_and_reject_before_allocating() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    assert!(matches!(
        WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 0),
        Err(RenderError3d::InvalidDimensions)
    ));
    let dimension = device.limits().max_texture_dimension_2d;
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, u32::MAX).unwrap();
    let limit = (dimension / 1024).min(5);
    assert_eq!(gpu.max_screen_scale((1024, 1024), true), Ok(limit));
    assert_eq!(
        gpu.max_screen_scale((1024, 1024), false),
        Ok((dimension / 1024).min(8))
    );
    assert_eq!(
        gpu.max_screen_scale((240, 320), true),
        Ok((dimension / 320).min(20))
    );
    let screen = RenderTarget3d::Screen {
        width: 240,
        height: 320,
    };
    assert_eq!(
        gpu.begin_target(screen, rect(0, 0, 240, 320), true, None),
        Err(RenderError3d::InvalidDimensions)
    );
    assert!(gpu.active.is_none());
    assert!(gpu.reusable.is_none());
    assert_eq!(gpu.transfer_stats(), TransferStats3d::default());
}

#[test]
fn presents_native_3d_coverage_at_each_scale_without_color_transfers() {
    use crate::{tests::readback, Effect, Presenter, Sampling, Viewport};

    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let logical = (4, 4);
    let screen = RenderTarget3d::Screen {
        width: 4,
        height: 4,
    };
    let viewport = Viewport::fit(logical, (16, 16)).unwrap();
    let format = crate::SOURCE_FORMAT;
    let mut presenter = block_on(Presenter::new(
        &device,
        &queue,
        logical,
        format,
        Sampling::Nearest,
        Effect::None,
    ))
    .unwrap();
    let mut crt = block_on(Presenter::new(
        &device,
        &queue,
        logical,
        format,
        Sampling::Nearest,
        Effect::Crt,
    ))
    .unwrap();

    // The edge falls at logical x = 2.3, with physical sample centers
    // (p + 0.5) / scale. Nearest presentation repeats each sample 4 / scale times.
    let quad = [
        [0.15, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [0.15, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    let state = PipelineState3d {
        viewport: Viewport3d::full(4, 4),
        ..PipelineState3d::default()
    };
    let ink = [128, 64, 32, 255];
    for (scale, edge) in [(1, 8), (2, 10), (4, 9)] {
        let mut renderer =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let output = target::texture(
            &renderer.gpu,
            (16, 16),
            1,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            "direct 3D presentation test target",
        );
        let view = output.create_view(&Default::default());
        renderer
            .begin_target(screen, rect(0, 0, 4, 4), false, None)
            .unwrap();
        renderer
            .clear(
                Clear3d {
                    color: Some(0xff00_0000),
                    ..Default::default()
                },
                state.viewport,
                None,
            )
            .unwrap();
        renderer
            .draw(&state, &batch(PrimitiveKind::TriangleStrip, &quad, ink))
            .unwrap();
        renderer.end_target(screen, None).unwrap();
        let source = renderer.screen_color_attachment().unwrap();
        assert_eq!((source.width(), source.height()), (4 * scale, 4 * scale));

        // Repeat each source to cover reuse of the presentation bind group.
        for _ in 0..2 {
            block_on(presenter.render_texture(source, &view, viewport)).unwrap();
        }
        let pixels = readback(&device, &queue, &output);
        for row in pixels.as_chunks::<16>().0 {
            assert_eq!(&row[..edge], &[[0, 0, 0, 255]; 16][..edge], "{scale}x");
            assert_eq!(&row[edge..], &[ink; 16][edge..], "{scale}x");
        }

        block_on(crt.render_texture(source, &view, viewport)).unwrap();
        let pixels = readback(&device, &queue, &output);
        assert_eq!(pixels[edge], ink);
        let dark = pixels[16 + edge];
        assert_eq!(dark[3], 255);
        assert!(dark[..3]
            .iter()
            .zip(&ink)
            .all(|(&actual, &original)| actual > 0 && actual < original));
        assert_eq!(renderer.transfer_stats().color_uploads, 0);
        assert_eq!(renderer.transfer_stats().color_readbacks, 0);
    }
}

#[test]
#[ignore = "release-mode GPU render and presentation transfer timing"]
fn compare_direct_and_logical_presentation_cost() {
    use std::time::{Duration, Instant};

    use crate::{Effect, Presenter, Sampling, Viewport};

    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    const SAMPLES: usize = 120;
    let logical = (240, 320);
    let screen = RenderTarget3d::Screen {
        width: logical.0,
        height: logical.1,
    };
    let clip = rect(0, 0, logical.0, logical.1);
    let state = PipelineState3d {
        viewport: Viewport3d::full(logical.0, logical.1),
        ..PipelineState3d::default()
    };
    let physical = (logical.0 * 4, logical.1 * 4);
    let viewport = Viewport::fit(logical, physical).unwrap();
    let format = crate::SOURCE_FORMAT;
    let quad = [
        [-0.8, -0.9, 0.0],
        [0.8, -0.9, 0.0],
        [-0.5, 0.8, 0.0],
        [0.5, 0.8, 0.0],
    ];
    for scale in [1, 2, 4] {
        let mut renderer =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let mut presenter = block_on(Presenter::new(
            &device,
            &queue,
            logical,
            format,
            Sampling::Nearest,
            Effect::None,
        ))
        .unwrap();
        let output = target::texture(
            &renderer.gpu,
            physical,
            1,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
            "3D presentation timing target",
        );
        let view = output.create_view(&Default::default());
        let mut logical_frame = Surface::new(logical.0, logical.1, 0).unwrap();
        for direct in [false, true] {
            let before = renderer.transfer_stats().color_readbacks;
            let mut samples = [Duration::ZERO; SAMPLES];
            // Reuse the same depth/color set and pipelines across both paths.
            // Warm up the per-path resolve or sampling resources separately.
            for sample in [Duration::ZERO; 20].iter_mut().chain(samples.iter_mut()) {
                let start = Instant::now();
                renderer.begin_target(screen, clip, true, None).unwrap();
                renderer
                    .clear(
                        Clear3d {
                            color: Some(0xff10_2030),
                            depth: Some(1.0),
                            ..Default::default()
                        },
                        state.viewport,
                        None,
                    )
                    .unwrap();
                for red in [0, 32, 64, 96, 128, 160, 192, 224] {
                    renderer
                        .draw(
                            &state,
                            &batch(PrimitiveKind::TriangleStrip, &quad, [red, 64, 32, 255]),
                        )
                        .unwrap();
                }
                let done = if direct {
                    renderer.end_target(screen, None).unwrap();
                    let source = renderer.screen_color_attachment().unwrap();
                    block_on(presenter.render_texture(source, &view, viewport))
                } else {
                    renderer
                        .end_target(screen, Some(&mut logical_frame))
                        .unwrap();
                    block_on(presenter.render(&logical_frame, &view, viewport))
                }
                .unwrap();
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: Some(done),
                        timeout: Some(Duration::from_secs(10)),
                    })
                    .unwrap();
                *sample = start.elapsed();
            }
            let reads = renderer.transfer_stats().color_readbacks - before;
            assert_eq!(reads, if direct { 0 } else { (SAMPLES + 20) as u64 });
            samples.sort_unstable();
            let ms = |index: usize| samples[index].as_secs_f64() * 1000.0;
            let path = if direct {
                "direct GPU"
            } else {
                "CPU logical resolve and upload"
            };
            eprintln!("{scale}x {path}: median {:.3} ms, p95 {:.3} ms, {reads} color readbacks including warmup", ms(SAMPLES / 2), ms(SAMPLES * 95 / 100 - 1));
        }
    }
}
