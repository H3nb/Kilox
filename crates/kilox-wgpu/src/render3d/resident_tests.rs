// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::{
    draw2d::Region, render3d::ResidentScreen, Clear3d, CompareFunc, CullMode, DrawCommand2d, Point,
    PrimitiveKind, Shape2d,
};

use super::*;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn strip(positions: &[[f32; 3]], color: [u8; 4]) -> DrawBatch3d<'_> {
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

#[test]
fn resident_compositing_preserves_hd_edges_integer_alpha_and_published_frame() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let screen = RenderTarget3d::Screen {
        width: 4,
        height: 4,
    };
    let bg = Surface::new(4, 4, 0xff10_2030).unwrap();
    let quad = [
        [0.15, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [0.15, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    let state = PipelineState3d {
        viewport: Viewport3d::full(4, 4),
        ..Default::default()
    };
    for (scale, edge) in [(1, 2), (2, 5), (4, 9)] {
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let published = gpu.enable_resident_screen().unwrap();
        gpu.compose(&bg, &bg, rect(0, 0, 4, 4)).unwrap();
        gpu.begin_3d(&bg, rect(0, 0, 4, 4), true).unwrap();
        gpu.draw(&state, &strip(&quad, [128, 64, 32, 255])).unwrap();
        gpu.end_3d(screen).unwrap();

        let first = Surface::new(4, 4, 0x80ff_0000).unwrap();
        let second = Surface::new(4, 4, 0x8000_ff00).unwrap();
        let hud = rect(3, 1, 1, 1);
        gpu.compose(&bg, &first, hud).unwrap();
        gpu.compose(&bg, &second, hud).unwrap();

        let center_left = rect(0, 1, 1, 1);
        gpu.begin_3d(&bg, center_left, false).unwrap();
        gpu.clear(
            Clear3d {
                color: Some(0x00ff_ff00),
                ..Default::default()
            },
            state.viewport,
            None,
        )
        .unwrap();
        gpu.end_3d(screen).unwrap();
        gpu.compose(&bg, &second, center_left).unwrap();
        gpu.publish(&bg).unwrap();

        let frame = published.texture().unwrap().unwrap();
        let physical = 4 * scale;
        // Working, published, reusable pass, and source-over snapshot are
        // physical RGBA8. The CPU overlay upload remains logical RGBA8.
        assert_eq!(
            published.attachment_bytes().unwrap(),
            Some(4 * 4 * u64::from(physical).pow(2) + 4 * 4 * 4)
        );
        let before = crate::tests::readback(&device, &queue, &frame);
        let at = |x, y| (y * physical + x) as usize;
        assert_eq!(before[at(edge - 1, 0)], [16, 32, 48, 255]);
        assert_eq!(before[at(edge, 0)], [128, 64, 32, 255]);
        // 128/255 red over (128,64,32) gives (192,32,16).
        // 128/255 green over that result gives (96,144,8).
        assert_eq!(before[at(3 * scale, scale)], [96, 144, 8, 255]);
        assert_eq!(before[at(0, scale)], [127, 255, 0, 255]);
        assert_eq!(
            published.transfer_stats().unwrap().unwrap().color_readbacks,
            0
        );

        gpu.clear_color(&bg, hud, 0x0000_0019, 0xff00_00ff).unwrap();
        assert_eq!(crate::tests::readback(&device, &queue, &frame), before);
        let mut logical = Surface::new(4, 4, 0).unwrap();
        assert!(gpu.read(&mut logical, false).unwrap());
        assert_eq!(logical.pixels()[7], 0x0060_9019);
        assert!(gpu.read(&mut logical, true).unwrap());
        assert_eq!(logical.pixels()[7], 0xff60_9008);
        assert_eq!(gpu.transfer_stats().color_readbacks, 2);
    }
}

#[test]
fn resident_immediate_keeps_hd_depth_and_reads_color_only_on_request() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let bg = Surface::new(4, 4, 0xff10_2030).unwrap();
    let mut depth = [1.0f32.to_bits(); 16];
    let state = PipelineState3d {
        viewport: Viewport3d::full(4, 4),
        cull_mode: CullMode::None,
        ..Default::default()
    };
    let near = [
        [0.15, -1.0, -0.5],
        [1.0, -1.0, -0.5],
        [0.15, 1.0, -0.5],
        [1.0, 1.0, -0.5],
    ];
    let far = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    let full = rect(0, 0, 4, 4);
    assert_eq!(
        gpu.draw_3d(
            &bg,
            (1, &depth[..4]),
            full,
            &state,
            &strip(&near, [255, 0, 0, 255])
        ),
        Err(RenderError3d::DepthAttachmentMismatch),
    );
    assert!(!gpu
        .draw_3d(
            &bg,
            (1, &depth),
            rect(0, 0, 0, 4),
            &state,
            &strip(&near, [255, 0, 0, 255]),
        )
        .unwrap());
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&near, [255, 0, 0, 255]),
    )
    .unwrap();
    gpu.clear_depth(1, rect(3, 1, 1, 1), 1.0).unwrap();
    depth[7] = 1.0f32.to_bits();
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&far, [0, 255, 0, 255]),
    )
    .unwrap();
    gpu.publish(&bg).unwrap();
    let frame = published.texture().unwrap().unwrap();
    let raw = crate::tests::readback(&device, &queue, &frame);
    assert_eq!(raw[8], [0, 255, 0, 255]);
    assert_eq!(raw[9], [255, 0, 0, 255]);
    assert_eq!(raw[16 * 4 + 12], [0, 255, 0, 255]);
    assert_eq!(gpu.transfer_stats().depth_uploads, 1);
    assert_eq!(gpu.transfer_stats().depth_readbacks, 0);
    gpu.read_depth(1, &mut depth).unwrap();
    assert_eq!(gpu.transfer_stats().depth_readbacks, 1);
    assert_eq!(gpu.transfer_stats().color_readbacks, 0);
    let mut logical = Surface::new(4, 4, 0).unwrap();
    gpu.read(&mut logical, false).unwrap();
    assert_eq!(logical.pixels()[2], 0xffff_0000);
    assert_eq!(gpu.transfer_stats().color_readbacks, 1);
}

#[test]
fn resident_draw_3d_batches_consecutive_draws_directly_into_working() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let scale = 4u32;
    let (w, h) = (16u32, 4u32);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let bg = Surface::new(w, h, 0xff10_2030).unwrap();
    let mut depth = vec![1.0f32.to_bits(); (w * h) as usize];
    let state = PipelineState3d {
        viewport: Viewport3d::full(w, h),
        cull_mode: CullMode::None,
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    let full = rect(0, 0, w, h);
    for col in 0..w {
        let x0 = -1.0 + 2.0 * (col as f32) / (w as f32);
        let x1 = -1.0 + 2.0 * ((col + 1) as f32) / (w as f32);
        let z = -0.5 + (col as f32) * 0.05;
        let quad = [[x0, -1.0, z], [x1, -1.0, z], [x0, 1.0, z], [x1, 1.0, z]];
        let color = [((col + 1) * 15) as u8, 40, (255 - col * 15) as u8, 255];
        assert!(gpu
            .draw_3d(&bg, (7, &depth), full, &state, &strip(&quad, color))
            .unwrap());
    }
    gpu.publish(&bg).unwrap();

    let stats = gpu.transfer_stats();
    assert_eq!(stats.draw_submissions, 16);
    assert!(
        stats.queue_submits <= 2,
        "expected <= 2 queue submits for 16 consecutive resident draw_3d calls, got {}",
        stats.queue_submits
    );
    assert_eq!(stats.queue_submits, 1);
    assert_eq!(stats.depth_uploads, 1);
    assert_eq!(stats.color_uploads, 1);
    assert_eq!(stats.color_readbacks, 0);
    assert_eq!(stats.depth_readbacks, 0);

    // Working carries color+depth (8B/px) and published carries color (4B/px);
    // no separate immediate color/depth attachment exists.
    let phys_pixels = u64::from(w * scale) * u64::from(h * scale);
    assert_eq!(
        published.attachment_bytes().unwrap(),
        Some(12 * phys_pixels)
    );

    let frame = published.texture().unwrap().unwrap();
    let raw = crate::tests::readback(&device, &queue, &frame);
    let phys_w = (w * scale) as usize;
    for col in 0..w {
        let expected = [((col + 1) * 15) as u8, 40, (255 - col * 15) as u8, 255];
        let px = (col * scale + scale / 2) as usize;
        let py = (scale / 2) as usize;
        assert_eq!(raw[py * phys_w + px], expected, "column {col}");
    }

    gpu.read_depth(7, &mut depth).unwrap();
    assert_eq!(gpu.transfer_stats().depth_readbacks, 1);
    assert_eq!(gpu.transfer_stats().color_readbacks, 0);
    for col in 0..w {
        let expected_z = (-0.5 + (col as f32) * 0.05) * 0.5 + 0.5;
        let actual = f32::from_bits(depth[col as usize]);
        assert!(
            (actual - expected_z).abs() < 1e-5,
            "column {col}: expected depth {expected_z}, got {actual}"
        );
    }
}

#[test]
fn resident_draw_3d_clear_depth_draw_3d_flushes_in_exact_order() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let bg = Surface::new(4, 4, 0xff10_2030).unwrap();
    let mut depth = [1.0f32.to_bits(); 16];
    let state = PipelineState3d {
        viewport: Viewport3d::full(4, 4),
        cull_mode: CullMode::None,
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    let full = rect(0, 0, 4, 4);
    let left_near = [
        [-1.0, -1.0, -0.5],
        [0.0, -1.0, -0.5],
        [-1.0, 1.0, -0.5],
        [0.0, 1.0, -0.5],
    ];
    let right_near = [
        [0.0, -1.0, -0.5],
        [1.0, -1.0, -0.5],
        [0.0, 1.0, -0.5],
        [1.0, 1.0, -0.5],
    ];
    let far_all = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&left_near, [255, 0, 0, 255]),
    )
    .unwrap();
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&right_near, [255, 0, 0, 255]),
    )
    .unwrap();
    // Must flush the 2 batched draws before clearing depth on the right half.
    gpu.clear_depth(1, rect(2, 0, 2, 4), 1.0).unwrap();
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&far_all, [0, 255, 0, 255]),
    )
    .unwrap();
    gpu.publish(&bg).unwrap();

    let stats = gpu.transfer_stats();
    assert_eq!(stats.draw_submissions, 3);
    assert_eq!(stats.queue_submits, 2);
    assert_eq!(stats.depth_uploads, 1);
    assert_eq!(stats.color_readbacks, 0);

    let frame = published.texture().unwrap().unwrap();
    let raw = crate::tests::readback(&device, &queue, &frame);
    assert_eq!(raw[4], [255, 0, 0, 255]);
    assert_eq!(raw[12], [0, 255, 0, 255]);

    gpu.read_depth(1, &mut depth).unwrap();
    assert!((f32::from_bits(depth[0]) - 0.25).abs() < 1e-5);
    assert!((f32::from_bits(depth[3]) - 0.5).abs() < 1e-5);
}

#[test]
fn resident_draw_3d_interleaved_with_2d_overlay_and_owner_switch_preserves_order() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let bg = Surface::new(8, 4, 0xff10_2030).unwrap();
    let depth = [1.0f32.to_bits(); 32];
    let state = PipelineState3d {
        viewport: Viewport3d::full(8, 4),
        cull_mode: CullMode::None,
        depth_func: CompareFunc::Less,
        ..Default::default()
    };
    let full = rect(0, 0, 8, 4);
    let left_near = [
        [-1.0, -1.0, -0.5],
        [0.0, -1.0, -0.5],
        [-1.0, 1.0, -0.5],
        [0.0, 1.0, -0.5],
    ];
    let mid_all = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];

    // 1) Draw near red quad on left half (depth = 0.25).
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&left_near, [255, 0, 0, 255]),
    )
    .unwrap();
    // 2) Full-screen 2D opaque green fill must flush draw 1 first and leave depth intact.
    assert!(gpu
        .submit_2d(
            &bg,
            &DrawCommand2d::Shape {
                shape: Shape2d::FillRect(Region {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 4,
                }),
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0xff00_ff00,
                stroke_dotted: false,
            },
        )
        .unwrap());
    // 3) Draw mid-depth blue quad across whole screen:
    //    - left half fails depth test (0.5 >= 0.25) -> stays 2D green;
    //    - right half passes depth test (0.5 < 1.0) -> overwrites 2D green with blue.
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&mid_all, [0, 0, 255, 255]),
    )
    .unwrap();
    // 4) Translucent CPU layer over x=6..8 must flush draw 3 first.
    let overlay = Surface::new(8, 4, 0x80ff_ffff).unwrap();
    gpu.compose(&bg, &overlay, rect(6, 0, 2, 4)).unwrap();
    gpu.publish(&bg).unwrap();

    let frame = published.texture().unwrap().unwrap();
    let raw = crate::tests::readback(&device, &queue, &frame);
    let at = |lx: u32, ly: u32| raw[((ly * 4 + 2) * 32 + lx * 4 + 2) as usize];
    assert_eq!(at(1, 1), [0, 255, 0, 255]);
    assert_eq!(at(4, 1), [0, 0, 255, 255]);
    assert_eq!(at(7, 1), [128, 128, 255, 255]);
    assert_eq!(gpu.transfer_stats().depth_uploads, 1);
    assert_eq!(gpu.transfer_stats().color_readbacks, 0);

    // 5) Pending draw -> invalidate_color -> re-seed -> draw with same owner preserves depth.
    let far_left = [
        [-1.0, -1.0, -0.75],
        [-0.5, -1.0, -0.75],
        [-1.0, 1.0, -0.75],
        [-0.5, 1.0, -0.75],
    ];
    let between_all = [
        [-1.0, -1.0, -0.25],
        [1.0, -1.0, -0.25],
        [-1.0, 1.0, -0.25],
        [1.0, 1.0, -0.25],
    ];
    gpu.draw_3d(
        &bg,
        (1, &depth),
        full,
        &state,
        &strip(&far_left, [255, 255, 0, 255]),
    )
    .unwrap();
    gpu.invalidate_color();
    let fresh_bg = Surface::new(8, 4, 0xff22_3344).unwrap();
    // Depth is 0.125 on x=0..2, 0.25 on x=2..4, 0.5 on x=4..8, so z=-0.25 (depth 0.375)
    // fails on x=0..4 (keeps fresh_bg) and passes on x=4..8 (paints magenta).
    gpu.draw_3d(
        &fresh_bg,
        (1, &depth),
        full,
        &state,
        &strip(&between_all, [255, 0, 255, 255]),
    )
    .unwrap();
    // Switching depth_owner flushes owner 1's pending magenta draw before seeding owner 2's depth.
    gpu.draw_3d(
        &fresh_bg,
        (2, &depth),
        full,
        &state,
        &strip(&left_near, [0, 255, 255, 255]),
    )
    .unwrap();
    gpu.publish(&fresh_bg).unwrap();

    let frame = published.texture().unwrap().unwrap();
    let raw = crate::tests::readback(&device, &queue, &frame);
    let at = |lx: u32, ly: u32| raw[((ly * 4 + 2) * 32 + lx * 4 + 2) as usize];
    assert_eq!(at(0, 1), [0, 255, 255, 255]);
    assert_eq!(at(5, 1), [255, 0, 255, 255]);
    assert_eq!(gpu.transfer_stats().depth_uploads, 2);
}
