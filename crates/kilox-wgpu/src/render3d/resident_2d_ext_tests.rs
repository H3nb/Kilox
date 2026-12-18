// SPDX-License-Identifier: GPL-3.0-only
//! Additional GPU tests for HD 2D polygons, partial arcs, dotted shapes, and HD offscreen copies.

use kilox_host::{
    draw2d::Region, render3d::ResidentScreen, DrawCommand2d, Point, Rect, Shape2d, Surface,
};

use super::WgpuRenderer3d;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

#[test]
fn resident_polygon_renders_hd_even_odd_fill_and_single_pass_translucent_outline() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (24, 24, 4);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let cpu = Surface::new(width, height, 0xff00_0000).unwrap();
    let full = rect(0, 0, width, height);

    let l_shape = [
        Point { x: 2, y: 2 },
        Point { x: 10, y: 2 },
        Point { x: 10, y: 6 },
        Point { x: 6, y: 6 },
        Point { x: 6, y: 10 },
        Point { x: 2, y: 10 },
    ];
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::Polygon {
                vertices: &l_shape,
                filled: true,
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0x80ff_ffff,
            }
        )
        .unwrap());

    let diamond = [
        Point { x: 17, y: 12 },
        Point { x: 22, y: 17 },
        Point { x: 17, y: 22 },
        Point { x: 12, y: 17 },
    ];
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::Polygon {
                vertices: &diamond,
                filled: false,
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0x8000_ff00,
            }
        )
        .unwrap());

    let huge = vec![Point { x: 1, y: 1 }; 255];
    assert!(!gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::Polygon {
                vertices: &huge,
                filled: true,
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0xffff_ffff,
            }
        )
        .unwrap());

    gpu.publish(&cpu).unwrap();
    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let stride = width * scale;
    let at = |px: u32, py: u32| pixels[(py * stride + px) as usize];

    assert_eq!(at(4 * scale + 2, 4 * scale + 2), [0x80, 0x80, 0x80, 0xff]);
    assert_eq!(at(8 * scale + 2, 8 * scale + 2), [0, 0, 0, 0xff]);
    assert_eq!(at(17 * scale + 2, 12 * scale + 2), [0, 0x80, 0, 0xff]);
    assert_eq!(at(17 * scale + 2, 17 * scale + 2), [0, 0, 0, 0xff]);
    let cell_colors: Vec<_> = (0..scale)
        .flat_map(|dy| (0..scale).map(move |dx| at(18 * scale + dx, 13 * scale + dy)))
        .collect();
    assert!(
        cell_colors.contains(&[0, 0x80, 0, 0xff]) && cell_colors.contains(&[0, 0, 0, 0xff]),
        "diagonal polygon edge should rasterize at HD subpixel resolution"
    );
}

#[test]
fn resident_partial_draw_arc_and_dotted_round_rect_render_in_hd() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (32, 32, 4);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let cpu = Surface::new(width, height, 0xff00_0000).unwrap();
    let full = rect(0, 0, width, height);

    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::Shape {
                shape: Shape2d::DrawArc {
                    region: Region {
                        x: 2,
                        y: 2,
                        width: 12,
                        height: 12,
                    },
                    start_angle: 0,
                    arc_angle: 90,
                },
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0xffff_0000,
                stroke_dotted: false,
            }
        )
        .unwrap());

    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::Shape {
                shape: Shape2d::DrawRoundRect {
                    region: Region {
                        x: 2,
                        y: 18,
                        width: 16,
                        height: 10,
                    },
                    arc_width: 6,
                    arc_height: 6,
                },
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0xff00_ff00,
                stroke_dotted: true,
            }
        )
        .unwrap());

    gpu.publish(&cpu).unwrap();
    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let stride = width * scale;
    let at = |px: u32, py: u32| pixels[(py * stride + px) as usize];

    assert!((2 * scale..8 * scale)
        .any(|y| (8 * scale..15 * scale).any(|x| at(x, y) == [0xff, 0, 0, 0xff])));
    assert!((9 * scale..15 * scale)
        .all(|y| (2 * scale..7 * scale).all(|x| at(x, y) == [0, 0, 0, 0xff])));
    let green = [0, 0xff, 0, 0xff];
    let black = [0, 0, 0, 0xff];
    assert_eq!(at(6 * scale + 1, 18 * scale + 1), green);
    assert_eq!(at(7 * scale + 1, 18 * scale + 1), black);
    assert_eq!(at(8 * scale + 1, 18 * scale + 1), green);
}

#[test]
fn resident_offscreen_copy_area_and_self_blit_preserve_hd_pixels() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (24, 16, 4);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let screen_cpu = Surface::new(width, height, 0xff00_0000).unwrap();
    let off_cpu = Surface::new(width, height, 0x0000_0000).unwrap();
    let full = rect(0, 0, width, height);
    let owner = 42u64;

    // Draw a diagonal HD line in the left half of the offscreen image (0..8, 0..8).
    assert!(gpu
        .submit_offscreen_2d(
            owner,
            &off_cpu,
            &DrawCommand2d::Shape {
                shape: Shape2d::DrawLine {
                    from: Point { x: 1, y: 1 },
                    to: Point { x: 6, y: 6 },
                },
                translation: Point { x: 0, y: 0 },
                clip: full,
                color: 0xffff_2020,
                stroke_dotted: false,
            }
        )
        .unwrap());

    // Overlapping copyArea: copy (0, 0, 8, 8) -> (4, 0) on the same HD offscreen image.
    assert!(gpu
        .copy_offscreen_area(owner, rect(0, 0, 8, 8), Point { x: 4, y: 0 })
        .unwrap());

    // Self-blit: draw (4, 0, 8, 8) onto (12, 0) with horizontal mirror on the same HD offscreen image.
    assert!(gpu
        .blit_offscreen_to_offscreen(
            owner,
            &off_cpu,
            owner,
            rect(4, 0, 8, 8),
            kilox_host::ImageTransform2d::Mirror,
            Point { x: 12, y: 0 },
            full,
        )
        .unwrap());

    // Blit offscreen to screen in HD and verify both copies retained HD subpixel diagonal detail.
    assert!(gpu
        .blit_offscreen_to_screen(
            &screen_cpu,
            owner,
            full,
            kilox_host::ImageTransform2d::Identity,
            Point { x: 0, y: 0 },
            full,
        )
        .unwrap());
    gpu.publish(&screen_cpu).unwrap();

    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let stride = width * scale;
    let at = |px: u32, py: u32| pixels[(py * stride + px) as usize];
    let red = [0xff, 0x20, 0x20, 0xff];

    // Copied diagonal at logical (5+4, 5) = (9, 5) must have red ink.
    assert_eq!(at(9 * scale + 2, 5 * scale + 2), red);
    // Mirrored self-blit of (5, 5) inside (4..12) -> local x=1 mirrored to local x=6 -> x=12+6=18, y=5.
    // Wait: (1,1)->(6,6) shifted +4 is (5,1)->(10,6); at y=5 x=9 -> local x=5 -> mirrored local x=2 -> x=14.
    assert_eq!(at(14 * scale + 2, 5 * scale + 2), red);
    // Subpixel check on mirrored diagonal cell (15, 4): mix of red and black subpixels (true HD!).
    let subpixels: Vec<_> = (0..scale)
        .flat_map(|dy| (0..scale).map(move |dx| at(15 * scale + dx, 4 * scale + dy)))
        .collect();
    assert!(
        subpixels.contains(&red) && subpixels.contains(&[0, 0, 0, 0xff]),
        "copyArea + self-blit must preserve HD subpixel detail"
    );
}

#[test]
fn frozen_hd_copy_and_rotated_crop_survive_source_overwrite() {
    use kilox_host::ImageTransform2d::{Identity, Rotate90};
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let scale = 4;
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let screen = Surface::new(34, 8, 0xff00_0000).unwrap();
    let blank = Surface::new(10, 8, 0).unwrap();
    let crop = Surface::new(4, 6, 0).unwrap();
    let origin = Point { x: 0, y: 0 };
    let full = rect(0, 0, 10, 8);
    let rotated = rect(0, 0, 4, 6);
    let shape = |shape, color| DrawCommand2d::Shape {
        shape,
        color,
        translation: origin,
        clip: full,
        stroke_dotted: false,
    };
    let diagonal = shape(
        Shape2d::DrawLine {
            from: Point { x: 2, y: 1 },
            to: Point { x: 7, y: 6 },
        },
        0x80ff_0000,
    );
    assert!(gpu.submit_offscreen_2d(1, &blank, &diagonal).unwrap());
    // Capture the original on black, then resolve logical pixels as createImage does.
    assert!(gpu
        .blit_offscreen_to_screen(&screen, 1, full, Identity, origin, rect(0, 0, 34, 8))
        .unwrap());
    let mut logical = Surface::new(10, 8, 0).unwrap();
    assert!(gpu.read_offscreen(1, &mut logical).unwrap());
    assert!(gpu
        .blit_offscreen_to_offscreen(2, &blank, 1, full, Identity, origin, full)
        .unwrap());
    let overwrite = shape(
        Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: 10,
            height: 8,
        }),
        0xff00_ff00,
    );
    assert!(gpu.submit_offscreen_2d(1, &blank, &overwrite).unwrap());
    assert!(gpu
        .blit_offscreen_to_offscreen(3, &crop, 2, rect(2, 1, 6, 4), Rotate90, origin, rotated)
        .unwrap());
    for (owner, area, x) in [(2, full, 10), (3, rotated, 20), (1, full, 24)] {
        assert!(gpu
            .blit_offscreen_to_screen(
                &screen,
                owner,
                area,
                Identity,
                Point { x, y: 0 },
                rect(0, 0, 34, 8)
            )
            .unwrap());
    }
    gpu.publish(&screen).unwrap();
    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let at = |x: u32, y: u32| pixels[(y * 34 * scale + x) as usize];
    let red = [128, 0, 0, 255];
    let black = [0, 0, 0, 255];
    assert_eq!(at(26 * scale, scale), [0, 255, 0, 255]);
    let mut mixed = false;
    for y in 0..8 * scale {
        for x in 0..10 * scale {
            assert_eq!(at(10 * scale + x, y), at(x, y), "frozen pixel ({x},{y})");
        }
    }
    for y in 0..6 * scale {
        for x in 0..4 * scale {
            let pixel = at(20 * scale + x, y);
            assert_eq!(
                pixel,
                at(2 * scale + y, 5 * scale - 1 - x),
                "rotated pixel ({x},{y})"
            );
            let first = at(20 * scale + x / scale * scale, y / scale * scale);
            mixed |= (pixel == red && first == black) || (pixel == black && first == red);
        }
    }
    assert!(
        mixed,
        "rotated crop should retain translucent subpixel edges"
    );
}

#[test]
fn clipped_first_draw_does_not_claim_a_missing_mirror() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 4).unwrap();
    gpu.enable_resident_screen().unwrap();
    let mut cpu = Surface::new(16, 16, 0xffffffff).unwrap();
    let full = rect(0, 0, 16, 16);
    let fill = |x| DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x,
            y: 0,
            width: 16,
            height: 16,
        }),
        color: 0xff000000,
        stroke_dotted: false,
        clip: full,
        translation: full.origin,
    };
    assert!(!gpu.submit_offscreen_2d(1, &cpu, &fill(25)).unwrap());
    assert!(!gpu.read_offscreen(1, &mut cpu).unwrap());
    let red = Surface::new(16, 16, 0xffff0000).unwrap();
    assert!(gpu.compose_offscreen(1, &cpu, &red, full).is_err());
    assert!(gpu.submit_offscreen_2d(1, &cpu, &fill(0)).unwrap());
    assert!(gpu.submit_offscreen_2d(1, &cpu, &fill(25)).unwrap());
    gpu.compose_offscreen(1, &cpu, &red, rect(4, 5, 1, 1))
        .unwrap();
    assert!(gpu.read_offscreen(1, &mut cpu).unwrap());
    assert_eq!(cpu.pixels()[5 * 16 + 4], 0xffff0000);
    assert_eq!(cpu.pixels()[0], 0xff000000);
}

#[test]
fn dotted_curves_use_cpu_stroke_phase_on_shared_outline_pixels() {
    use kilox_graphics::graphics::{Graphics, GraphicsState, StrokeStyle};
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let scale = 4;
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let clip = rect(4, 2, 36, 32);
    let bounds = Region {
        x: 2,
        y: 2,
        width: 34,
        height: 12,
    };
    let origin = Point { x: 0, y: 0 };
    for arc in [true, false] {
        let raster = |style| {
            let mut cpu = Surface::new(42, 36, 0xff00_0000).unwrap();
            let mut state =
                GraphicsState::from_parts(cpu.dimensions(), origin, clip, 0xffff_ffff).unwrap();
            state.set_stroke_style(style);
            let mut g = Graphics::bind(&mut cpu, &mut state).unwrap();
            if arc {
                g.draw_arc(bounds, 0, 360);
            } else {
                g.draw_round_rect(bounds, 22, 12);
            }
            cpu
        };
        let solid = raster(StrokeStyle::Solid);
        let dotted = raster(StrokeStyle::Dotted);
        let shape = if arc {
            Shape2d::DrawArc {
                region: bounds,
                start_angle: 0,
                arc_angle: 360,
            }
        } else {
            Shape2d::DrawRoundRect {
                region: bounds,
                arc_width: 22,
                arc_height: 12,
            }
        };
        let cpu = Surface::new(42, 36, 0xff00_0000).unwrap();
        let mut render = |stroke_dotted| {
            assert!(gpu
                .submit_2d(
                    &cpu,
                    &DrawCommand2d::Shape {
                        shape: Shape2d::FillRect(Region {
                            x: 0,
                            y: 0,
                            width: 42,
                            height: 36
                        }),
                        translation: origin,
                        clip: rect(0, 0, 42, 36),
                        color: 0xff00_0000,
                        stroke_dotted: false
                    }
                )
                .unwrap());
            assert!(gpu
                .submit_2d(
                    &cpu,
                    &DrawCommand2d::Shape {
                        shape,
                        translation: origin,
                        clip,
                        color: 0xffff_ffff,
                        stroke_dotted
                    }
                )
                .unwrap());
            gpu.publish(&cpu).unwrap();
            crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap())
        };
        let gpu_solid = render(false);
        let gpu_dotted = render(true);
        let mut hits = [0; 2];
        for (i, &pixel) in gpu_solid.iter().enumerate() {
            let x = (i as u32 % (42 * scale)) / scale;
            let y = i as u32 / (42 * scale * scale);
            let pos = (y * 42 + x) as usize;
            if pixel[0] == 255 && solid.pixels()[pos] == 0xffff_ffff {
                let on = dotted.pixels()[pos] == 0xffff_ffff;
                assert_eq!(gpu_dotted[i][0] == 255, on, "arc={arc} ({x},{y})");
                hits[usize::from(on)] += 1;
            }
        }
        assert!(hits.iter().all(|&count| count > 0));
    }
}
