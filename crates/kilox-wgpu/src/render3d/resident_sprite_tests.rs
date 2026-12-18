// SPDX-License-Identifier: GPL-3.0-only
//! Regression tests for S4c: static GPU sprite caching and instanced 2D quad batching.

use kilox_graphics::graphics::{
    image::RasterImage, Graphics, GraphicsState, ImageAnchor, ImageTransform,
    Region as GraphicsRegion,
};
use kilox_host::{
    draw2d::Region, render3d::ResidentScreen, CompareFunc, CullMode, DrawCommand2d,
    ImageTransform2d, Point, PrimitiveKind, Shape2d, SurfaceAlpha,
};

use super::*;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn blit_cmd<'a>(
    image: &'a Surface,
    source: Rect,
    transform: ImageTransform2d,
    top_left: Point,
    clip: Rect,
    cache_key: Option<(u64, u64)>,
) -> DrawCommand2d<'a> {
    DrawCommand2d::BlitSurface {
        image,
        source,
        transform,
        top_left,
        clip,
        cache_key,
    }
}

fn fill_cmd(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: u32,
    clip: Rect,
) -> DrawCommand2d<'static> {
    DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x,
            y,
            width,
            height,
        }),
        translation: Point { x: 0, y: 0 },
        clip,
        color,
        stroke_dotted: false,
    }
}

fn to_cpu_transform(transform: ImageTransform2d) -> ImageTransform {
    match transform {
        ImageTransform2d::Identity => ImageTransform::None,
        ImageTransform2d::Rotate90 => ImageTransform::Rot90,
        ImageTransform2d::Rotate180 => ImageTransform::Rot180,
        ImageTransform2d::Rotate270 => ImageTransform::Rot270,
        ImageTransform2d::Mirror => ImageTransform::Mirror,
        ImageTransform2d::MirrorRotate90 => ImageTransform::MirrorRot90,
        ImageTransform2d::MirrorRotate180 => ImageTransform::MirrorRot180,
        ImageTransform2d::MirrorRotate270 => ImageTransform::MirrorRot270,
        _ => unreachable!("test covers all 8 standard transforms"),
    }
}

fn cpu_blit(
    dst: &mut Surface,
    src: &Surface,
    source: Rect,
    transform: ImageTransform2d,
    top_left: Point,
    clip: Rect,
) {
    let mut state =
        GraphicsState::from_parts(dst.dimensions(), Point { x: 0, y: 0 }, clip, 0).unwrap();
    Graphics::bind_screen(dst, &mut state)
        .unwrap()
        .draw_region(
            src,
            GraphicsRegion {
                x: source.origin.x,
                y: source.origin.y,
                width: source.width as i32,
                height: source.height as i32,
            },
            to_cpu_transform(transform),
            top_left,
            ImageAnchor::try_from(0).unwrap(),
        )
        .unwrap();
}

fn cpu_fill(dst: &mut Surface, x: i32, y: i32, width: i32, height: i32, color: u32, clip: Rect) {
    let mut state =
        GraphicsState::from_parts(dst.dimensions(), Point { x: 0, y: 0 }, clip, color).unwrap();
    state.set_argb_color(color);
    Graphics::bind_screen(dst, &mut state)
        .unwrap()
        .fill_rect(GraphicsRegion {
            x,
            y,
            width,
            height,
        });
}

#[test]
fn static_sprite_cache_reuses_reuploads_on_revision_and_prunes_on_gc() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (w, h, scale) = (32, 24, 2);
    let cpu = Surface::new(w, h, 0xff10_2030).unwrap();
    let full = rect(0, 0, w, h);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();

    // Baseline attachment bytes with no cached sprites.
    gpu.publish(&cpu).unwrap();
    let baseline_bytes = published.attachment_bytes().unwrap().unwrap();
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 0);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 0);

    // Draw an immutable opaque sprite across 3 frames: uploaded exactly once.
    let sprite_a = Surface::new(8, 8, 0xffff_2040).unwrap();
    for frame in 0..3 {
        assert!(gpu
            .submit_2d(
                &cpu,
                &blit_cmd(
                    &sprite_a,
                    rect(0, 0, 8, 8),
                    ImageTransform2d::Identity,
                    Point { x: frame * 2, y: 2 },
                    full,
                    Some((100, 0)),
                ),
            )
            .unwrap());
        gpu.publish(&cpu).unwrap();
    }
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 1);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 1);
    assert_eq!(
        published.attachment_bytes().unwrap().unwrap(),
        baseline_bytes + 8 * 8 * 4
    );

    // Mutable RasterImage: CPU write bumps version(), invalidating old revision even in the SAME frame.
    let mut mutable = RasterImage::new_mutable(6, 6).unwrap();
    let mut state = GraphicsState::new(mutable.surface());
    state.set_color(0x00_ff_00);
    mutable
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(GraphicsRegion {
            x: 0,
            y: 0,
            width: 6,
            height: 6,
        });
    let rev1 = mutable.version();
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                mutable.surface(),
                rect(0, 0, 6, 6),
                ImageTransform2d::Identity,
                Point { x: 2, y: 12 },
                full,
                Some((200, rev1)),
            ),
        )
        .unwrap());

    // Modify mutable CPU pixels before publish -> version bumps and MUST NOT corrupt the earlier blit.
    state.set_color(0x00_00_ff);
    mutable
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(GraphicsRegion {
            x: 0,
            y: 0,
            width: 6,
            height: 6,
        });
    let rev2 = mutable.version();
    assert_ne!(rev1, rev2);
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                mutable.surface(),
                rect(0, 0, 6, 6),
                ImageTransform2d::Identity,
                Point { x: 12, y: 12 },
                full,
                Some((200, rev2)),
            ),
        )
        .unwrap());
    gpu.publish(&cpu).unwrap();
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 2);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 3);

    let mut logical = Surface::new(w, h, 0).unwrap();
    assert!(gpu.read(&mut logical, true).unwrap());
    assert_eq!(logical.pixels()[14 * w as usize + 4], 0xff00_ff00);
    assert_eq!(logical.pixels()[14 * w as usize + 14], 0xff00_00ff);

    // Cached translucent sprite reuses GPU texture while preserving exact source_over blending.
    let translucent = Surface::new(4, 4, 0x80ff_0000).unwrap();
    assert_eq!(translucent.alpha_class(), SurfaceAlpha::Translucent);
    for _ in 0..2 {
        assert!(gpu
            .submit_2d(
                &cpu,
                &blit_cmd(
                    &translucent,
                    rect(0, 0, 4, 4),
                    ImageTransform2d::Identity,
                    Point { x: 24, y: 2 },
                    full,
                    Some((300, 0)),
                ),
            )
            .unwrap());
        gpu.publish(&cpu).unwrap();
    }
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 3);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 4);

    // retain_offscreen prunes unreachable owners; retain_textures prunes remaining; invalidate clears.
    gpu.retain_offscreen(&mut |id| id == 100 || id == 200);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 2);
    gpu.invalidate_offscreen(200);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 1);
    gpu.retain_textures(&mut |_| false);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 0);

    // Re-cache one sprite, then verify invalidate_caches drops it completely.
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                &sprite_a,
                rect(0, 0, 8, 8),
                ImageTransform2d::Identity,
                Point { x: 0, y: 0 },
                full,
                Some((400, 0)),
            ),
        )
        .unwrap());
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 1);
    gpu.invalidate_caches();
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 0);
}

#[test]
fn static_sprite_cache_enforces_deterministic_lru_eviction() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let cpu = Surface::new(16, 16, 0xff00_0000).unwrap();
    let full = rect(0, 0, 16, 16);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 2).unwrap();
    gpu.enable_resident_screen().unwrap();

    let tile = Surface::new(2, 2, 0xffaa_bbcc).unwrap();
    // Fill cache to capacity (256 entries): owners 1..=256.
    for owner in 1..=256u64 {
        assert!(gpu
            .submit_2d(
                &cpu,
                &blit_cmd(
                    &tile,
                    rect(0, 0, 2, 2),
                    ImageTransform2d::Identity,
                    Point { x: 0, y: 0 },
                    full,
                    Some((owner, 0)),
                ),
            )
            .unwrap());
    }
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 256);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 256);

    // Touch owner 1 so owner 2 becomes the least-recently-used entry.
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                &tile,
                rect(0, 0, 2, 2),
                ImageTransform2d::Identity,
                Point { x: 2, y: 0 },
                full,
                Some((1, 0)),
            ),
        )
        .unwrap());
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 256);

    // Insert owner 257 -> must evict owner 2 deterministically (keeping owner 1).
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                &tile,
                rect(0, 0, 2, 2),
                ImageTransform2d::Identity,
                Point { x: 4, y: 0 },
                full,
                Some((257, 0)),
            ),
        )
        .unwrap());
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_len(), 256);
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 257);

    // Owner 1 is still hot (no upload); owner 2 was evicted (triggers re-upload).
    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                &tile,
                rect(0, 0, 2, 2),
                ImageTransform2d::Identity,
                Point { x: 6, y: 0 },
                full,
                Some((1, 0)),
            ),
        )
        .unwrap());
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 257);

    assert!(gpu
        .submit_2d(
            &cpu,
            &blit_cmd(
                &tile,
                rect(0, 0, 2, 2),
                ImageTransform2d::Identity,
                Point { x: 8, y: 0 },
                full,
                Some((2, 0)),
            ),
        )
        .unwrap());
    assert_eq!(gpu.resident.as_ref().unwrap().sprite_cache_uploads(), 258);
    gpu.publish(&cpu).unwrap();
}

#[test]
fn instanced_quads_match_cpu_software_across_all_transforms_clipping_and_mixed_ordering() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (w, h, scale) = (64, 48, 4);
    let bg = Surface::new(w, h, 0xff10_2030).unwrap();
    let mut cpu = bg.clone();
    let full = rect(0, 0, w, h);

    // Asymmetric 5x3 Opaque, BinaryAlpha, and Translucent sprites with unique per-pixel RGB.
    let opaque = Surface::from_pixels(
        5,
        3,
        vec![
            0xffff_0000,
            0xff00_ff00,
            0xff00_00ff,
            0xffff_ff00,
            0xffff_00ff,
            0xff00_ffff,
            0xff80_4020,
            0xff20_8040,
            0xff40_2080,
            0xffcc_6611,
            0xff11_66cc,
            0xff66_cc11,
            0xff99_3355,
            0xff55_9933,
            0xff33_5599,
        ]
        .into(),
    )
    .unwrap();
    assert_eq!(opaque.alpha_class(), SurfaceAlpha::Opaque);

    let binary = Surface::from_pixels(
        5,
        3,
        vec![
            0x0000_0000,
            0xffe0_1010,
            0x0000_0000,
            0xff10_e010,
            0xff10_10e0,
            0xffe0_e010,
            0x0000_0000,
            0xff10_e0e0,
            0x0000_0000,
            0xffe0_10e0,
            0xff90_9090,
            0x0000_0000,
            0xffff_8800,
            0xff00_88ff,
            0x0000_0000,
        ]
        .into(),
    )
    .unwrap();
    assert_eq!(binary.alpha_class(), SurfaceAlpha::BinaryAlpha);

    let translucent = Surface::from_pixels(
        5,
        3,
        vec![
            0x80ff_0000,
            0x4000_ff00,
            0xc000_00ff,
            0x00ff_ff00,
            0xffff_00ff,
            0x7f12_3456,
            0x8165_4321,
            0x01ff_ffff,
            0xfe00_0000,
            0x8080_8080,
            0x33aa_bbcc,
            0x66cc_bbaa,
            0x9911_2233,
            0xaa33_2211,
            0x5577_8899,
        ]
        .into(),
    )
    .unwrap();
    assert_eq!(translucent.alpha_class(), SurfaceAlpha::Translucent);

    let transforms = [
        ImageTransform2d::Identity,
        ImageTransform2d::Rotate90,
        ImageTransform2d::Rotate180,
        ImageTransform2d::Rotate270,
        ImageTransform2d::Mirror,
        ImageTransform2d::MirrorRotate90,
        ImageTransform2d::MirrorRotate180,
        ImageTransform2d::MirrorRotate270,
    ];

    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    gpu.enable_resident_screen().unwrap();

    // 1) 8 consecutive Opaque cached blits across all 8 transforms (including negative top_left & clip).
    for (i, &tr) in transforms.iter().enumerate() {
        let pos = if i == 0 {
            Point { x: -1, y: 1 }
        } else {
            Point {
                x: (i as i32) * 7 + 1,
                y: 2,
            }
        };
        let clip = if i == 3 {
            rect(pos.x + 1, pos.y + 1, 2, 3)
        } else {
            full
        };
        let src = if i == 5 {
            rect(1, 0, 4, 3)
        } else {
            rect(0, 0, 5, 3)
        };
        cpu_blit(&mut cpu, &opaque, src, tr, pos, clip);
        assert!(gpu
            .submit_2d(&bg, &blit_cmd(&opaque, src, tr, pos, clip, Some((1, 0))))
            .unwrap());
    }

    // 2) 8 consecutive BinaryAlpha cached blits overlapping row 1 & 2 (verifies discard preserves bg).
    for (i, &tr) in transforms.iter().enumerate() {
        let pos = Point {
            x: (i as i32) * 7 + 2,
            y: 3,
        };
        let clip = rect(0, 2, w, 12);
        let src = rect(0, 0, 5, 3);
        cpu_blit(&mut cpu, &binary, src, tr, pos, clip);
        assert!(gpu
            .submit_2d(&bg, &blit_cmd(&binary, src, tr, pos, clip, Some((2, 0))))
            .unwrap());
    }

    // 3) Opaque FillRect interrupting quads, followed by cached & uncached Translucent blits.
    cpu_fill(&mut cpu, 6, 4, 20, 10, 0xff22_4466, full);
    assert!(gpu
        .submit_2d(&bg, &fill_cmd(6, 4, 20, 10, 0xff22_4466, full))
        .unwrap());

    for (idx, key) in [Some((3, 0)), None].into_iter().enumerate() {
        let pos = Point {
            x: 8 + (idx as i32) * 8,
            y: 6,
        };
        let tr = transforms[(idx * 3 + 1) % 8];
        cpu_blit(&mut cpu, &translucent, rect(0, 0, 5, 3), tr, pos, full);
        assert!(gpu
            .submit_2d(
                &bg,
                &blit_cmd(&translucent, rect(0, 0, 5, 3), tr, pos, full, key)
            )
            .unwrap());
    }

    // 4) 4 consecutive uncached shelf-packed Opaque/BinaryAlpha blits (must batch into 1 quad pass).
    let passes_before_shelf = gpu.resident.as_ref().unwrap().quad_passes_recorded();
    for (i, &(surf, tr)) in [
        (&opaque, ImageTransform2d::Rotate90),
        (&binary, ImageTransform2d::MirrorRotate270),
        (&opaque, ImageTransform2d::Rotate180),
        (&binary, ImageTransform2d::Mirror),
    ]
    .iter()
    .enumerate()
    {
        let pos = Point {
            x: 4 + (i as i32) * 10,
            y: 22,
        };
        cpu_blit(&mut cpu, surf, rect(0, 0, 5, 3), tr, pos, full);
        assert!(gpu
            .submit_2d(&bg, &blit_cmd(surf, rect(0, 0, 5, 3), tr, pos, full, None))
            .unwrap());
    }

    gpu.publish(&bg).unwrap();
    // 1 pass for 8 cached Opaque + 1 pass for 8 cached BinaryAlpha + 1 pass for 4 shelf blits = 3!
    assert_eq!(passes_before_shelf, 2);
    assert_eq!(gpu.resident.as_ref().unwrap().quad_passes_recorded(), 3);

    let mut actual = Surface::new(w, h, 0).unwrap();
    assert!(gpu.read(&mut actual, true).unwrap());
    assert_eq!(
        actual.pixels(),
        cpu.pixels(),
        "GPU batched quads + fills + translucent blits must match CPU Graphics pixel-for-pixel"
    );

    // 5) S4b invariant: draw_3d attaches Depth32Float to working; pending 2D quads flush before 3D,
    //    and subsequent 2D quads render cleanly over working using color_pass(LoadOp::Load).
    let depth = vec![1.0f32.to_bits(); (w * h) as usize];
    let state_3d = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        cull_mode: CullMode::None,
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    let quad_3d = [
        [-1.0, -1.0, -0.5],
        [0.0, -1.0, -0.5],
        [-1.0, 0.0, -0.5],
        [0.0, 0.0, -0.5],
    ];
    let batch_3d = DrawBatch3d {
        primitive: PrimitiveKind::TriangleStrip,
        positions: &quad_3d,
        position_w: None,
        normals: None,
        colors: None,
        default_color: [0, 200, 100, 255],
        tex_coords: [None; 2],
        indices: None,
    };
    // Queue a pending 2D quad at (0, 24) (inside the 3D quad area), then draw_3d over it,
    // then queue another 2D quad at (10, 28) OVER the 3D quad.
    assert!(gpu
        .submit_2d(
            &bg,
            &blit_cmd(
                &opaque,
                rect(0, 0, 5, 3),
                ImageTransform2d::Identity,
                Point { x: 0, y: 24 },
                full,
                Some((1, 0)),
            ),
        )
        .unwrap());
    assert!(gpu
        .draw_3d(&bg, (99, &depth), full, &state_3d, &batch_3d)
        .unwrap());
    assert!(gpu
        .submit_2d(
            &bg,
            &blit_cmd(
                &opaque,
                rect(0, 0, 5, 3),
                ImageTransform2d::Identity,
                Point { x: 10, y: 28 },
                full,
                Some((1, 0)),
            ),
        )
        .unwrap());
    gpu.publish(&bg).unwrap();

    assert!(gpu.read(&mut actual, true).unwrap());
    // (0, 24) was overwritten by 3D green; (10, 28) has the post-3D opaque sprite pixel (red)!
    assert_eq!(actual.pixels()[24 * w as usize], 0xff00_c864);
    assert_eq!(actual.pixels()[28 * w as usize + 10], 0xffff_0000);
}

#[test]
fn offscreen_and_screen_target_switching_flushes_pending_quads_cleanly() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let cpu_screen = Surface::new(16, 16, 0xff10_1010).unwrap();
    let cpu_off_a = Surface::new(12, 12, 0xff20_2020).unwrap();
    let cpu_off_b = Surface::new(12, 12, 0xff30_3030).unwrap();
    let sprite = Surface::new(4, 4, 0xffff_cc00).unwrap();
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 2).unwrap();
    gpu.enable_resident_screen().unwrap();

    assert!(gpu
        .submit_2d(
            &cpu_screen,
            &blit_cmd(
                &sprite,
                rect(0, 0, 4, 4),
                ImageTransform2d::Identity,
                Point { x: 1, y: 1 },
                rect(0, 0, 16, 16),
                Some((7, 0)),
            ),
        )
        .unwrap());
    assert!(gpu
        .submit_offscreen_2d(
            42,
            &cpu_off_a,
            &blit_cmd(
                &sprite,
                rect(0, 0, 4, 4),
                ImageTransform2d::Identity,
                Point { x: 2, y: 2 },
                rect(0, 0, 12, 12),
                Some((7, 0)),
            ),
        )
        .unwrap());
    assert!(gpu
        .submit_offscreen_2d(
            43,
            &cpu_off_b,
            &blit_cmd(
                &sprite,
                rect(0, 0, 4, 4),
                ImageTransform2d::Identity,
                Point { x: 6, y: 6 },
                rect(0, 0, 12, 12),
                Some((7, 0)),
            ),
        )
        .unwrap());

    let mut out_a = Surface::new(12, 12, 0).unwrap();
    let mut out_b = Surface::new(12, 12, 0).unwrap();
    let mut out_s = Surface::new(16, 16, 0).unwrap();
    assert!(gpu.read_offscreen(42, &mut out_a).unwrap());
    assert!(gpu.read_offscreen(43, &mut out_b).unwrap());
    assert!(gpu.read(&mut out_s, false).unwrap());

    assert_eq!(out_s.pixels()[2 * 16 + 2], 0xffff_cc00);
    assert_eq!(out_s.pixels()[10 * 16 + 10], 0xff10_1010);
    assert_eq!(out_a.pixels()[3 * 12 + 3], 0xffff_cc00);
    assert_eq!(out_a.pixels()[8 * 12 + 8], 0xff20_2020);
    assert_eq!(out_b.pixels()[7 * 12 + 7], 0xffff_cc00);
    assert_eq!(out_b.pixels()[2 * 12 + 2], 0xff30_3030);
}

#[test]
fn clipped_self_blits_match_pre_draw_pixels_for_all_transforms() {
    use ImageTransform2d::*;
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 4).unwrap();
    gpu.enable_resident_screen().unwrap();
    let mut seed = Surface::new(20, 16, 0xff00_0000).unwrap();
    for (i, pixel) in seed.pixels_mut().iter_mut().enumerate() {
        *pixel = 0xff00_0000 | (i as u32 * 7919);
    }
    let src = rect(2, 3, 12, 8);
    let dst = Point { x: 5, y: 2 };
    let clip = rect(6, 4, 6, 5);
    for transform in [
        Identity,
        Rotate90,
        Rotate180,
        Rotate270,
        Mirror,
        MirrorRotate90,
        MirrorRotate180,
        MirrorRotate270,
    ] {
        let mut expected = seed.clone();
        cpu_blit(&mut expected, &seed, src, transform, dst, clip);
        let first = fill_cmd(0, 0, 1, 1, 0xff00_0000, rect(0, 0, 20, 16));
        assert!(gpu.submit_offscreen_2d(1, &seed, &first).unwrap());
        assert!(gpu
            .blit_offscreen_to_offscreen(1, &seed, 1, src, transform, dst, clip)
            .unwrap());
        let mut pixels = seed.clone();
        assert!(gpu.read_offscreen(1, &mut pixels).unwrap());
        assert_eq!(pixels.pixels(), expected.pixels(), "{transform:?}");
        gpu.invalidate_offscreen(1);
    }
}
