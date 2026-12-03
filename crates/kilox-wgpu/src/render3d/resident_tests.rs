// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::{render3d::ResidentScreen, Clear3d, CullMode, Point, PrimitiveKind};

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
