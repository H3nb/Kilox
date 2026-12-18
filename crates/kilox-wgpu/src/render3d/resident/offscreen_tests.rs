// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use kilox_host::{draw2d::Region, DrawCommand2d, Renderer3d, Shape2d};

#[test]
fn removing_an_offscreen_source_releases_its_cached_binding() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 2).unwrap();
    gpu.enable_resident_screen().unwrap();
    let cpu = Surface::new(8, 8, 0xff00_0000).unwrap();
    let origin = Point { x: 0, y: 0 };
    let clip = Rect {
        origin,
        width: 8,
        height: 8,
    };
    let draw = DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
        }),
        translation: origin,
        clip,
        color: 0xff00_ff00,
        stroke_dotted: false,
    };
    let cached =
        |gpu: &WgpuRenderer3d| gpu.resident.as_ref().unwrap().composite.has_cached_source();
    for owner in 1..=4 {
        assert!(gpu.submit_offscreen_2d(owner, &cpu, &draw).unwrap());
        assert!(gpu
            .blit_offscreen_to_screen(&cpu, owner, clip, ImageTransform2d::Identity, origin, clip)
            .unwrap());
        gpu.publish(&cpu).unwrap();
        assert!(cached(&gpu));
        gpu.invalidate_offscreen(100);
        assert!(cached(&gpu));
        match owner {
            1 => gpu.invalidate_offscreen(owner),
            2 => gpu.retain_offscreen(&mut |_| false),
            3 => gpu.invalidate_caches(),
            _ => {
                let resized = Surface::new(9, 8, 0xff00_0000).unwrap();
                assert!(gpu.submit_offscreen_2d(owner, &resized, &draw).unwrap());
            }
        }
        assert!(!cached(&gpu));
    }
}
