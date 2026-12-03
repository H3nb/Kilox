// SPDX-License-Identifier: GPL-3.0-only

use kilox_graphics::graphics::text::BitmapFont;
use kilox_host::{
    draw2d::Region, render3d::ResidentScreen, DrawCommand2d, FontFace2d, FontSpec,
    ImageTransform2d, Point, Shape2d,
};

use super::*;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn shape(shape: Shape2d, color: u32, clip: Rect) -> DrawCommand2d<'static> {
    DrawCommand2d::Shape {
        shape,
        translation: Point { x: 0, y: 0 },
        clip,
        color,
        stroke_dotted: false,
    }
}

#[test]
fn hd_blit_rotates_mirrors_and_blends_exactly_inside_scissor() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let cpu = Surface::new(8, 8, 0xff10_2030).unwrap();
    let mut image = Surface::new(3, 2, 0).unwrap();
    image.pixels_mut().copy_from_slice(&[
        0xffff_0000,
        0xff00_ff00,
        0xff00_00ff,
        0x80ff_0000,
        0xff11_2233,
        0,
    ]);
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::BlitSurface {
                image: &image,
                source: rect(0, 0, 3, 2),
                transform: ImageTransform2d::MirrorRotate90,
                top_left: Point { x: 3, y: 2 },
                clip: rect(3, 3, 4, 4),
            }
        )
        .unwrap());
    gpu.publish(&cpu).unwrap();
    let texture = published.texture().unwrap().unwrap();
    let pixels = crate::tests::readback(&device, &queue, &texture);
    for y in 0..32 {
        for x in 0..32 {
            let expected = match (x / 4, y / 4) {
                (3, 3) => [17, 34, 51, 255],
                (4, 3) => [0, 255, 0, 255],
                (3, 4) => [136, 16, 24, 255],
                (4, 4) => [255, 0, 0, 255],
                _ => [16, 32, 48, 255],
            };
            assert_eq!(pixels[y * 32 + x], expected, "{x},{y}");
        }
    }
    assert_eq!(
        published.transfer_stats().unwrap().unwrap().color_readbacks,
        0
    );
    let mut logical = Surface::new(8, 8, 0).unwrap();
    assert!(gpu.read(&mut logical, true).unwrap());
    assert_eq!(logical.pixels()[4 * 8 + 3], 0xff88_1018);
}

#[test]
fn hd_vector_edges_are_subpixel_and_publication_is_independent_of_working_color() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let cpu = Surface::new(12, 12, 0xff00_0000).unwrap();
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let clip = rect(2, 2, 8, 8);
    let ellipse = Shape2d::FillArc {
        region: Region {
            x: 1,
            y: 1,
            width: 10,
            height: 10,
        },
        start_angle: 0,
        arc_angle: 360,
    };
    assert!(gpu
        .submit_2d(&cpu, &shape(ellipse, 0xff00_ff00, clip))
        .unwrap());
    gpu.publish(&cpu).unwrap();
    let frame = published.texture().unwrap().unwrap();
    let pixels = crate::tests::readback(&device, &queue, &frame);
    let at = |x: usize, y: usize| pixels[y * 48 + x];
    assert_eq!(at(7, 24), [0, 0, 0, 255]);
    assert_eq!(at(8, 24), [0, 255, 0, 255]);
    assert_eq!(at(8, 8), [0, 0, 0, 255]);
    assert_eq!(at(11, 11), [0, 255, 0, 255]);

    let rect = Shape2d::FillRect(Region {
        x: 4,
        y: 4,
        width: 4,
        height: 4,
    });
    assert!(gpu
        .submit_2d(&cpu, &shape(rect, 0x80ff_0000, clip))
        .unwrap());
    assert_eq!(crate::tests::readback(&device, &queue, &frame), pixels);
    let mut logical = Surface::new(12, 12, 0).unwrap();
    assert!(gpu.read(&mut logical, false).unwrap());
    assert_eq!(logical.pixels()[6 * 12 + 6], 0xff80_7f00);
    // Ten of the sixteen subpixel centers in this logical pixel lie inside.
    assert_eq!(logical.pixels()[2 * 12 + 2], 0xff00_9f00);
}

#[test]
fn hd_opaque_batch_keeps_draw_order_with_working_reads_and_cpu_layers() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let cpu = Surface::new(6, 6, 0xff00_0000).unwrap();
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 4).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let clip = rect(0, 0, 6, 6);
    let large = Shape2d::FillRect(Region {
        x: 0,
        y: 0,
        width: 5,
        height: 5,
    });
    let small = Shape2d::FillRect(Region {
        x: 1,
        y: 1,
        width: 3,
        height: 3,
    });
    assert!(gpu
        .submit_2d(&cpu, &shape(large, 0xffff_0000, clip))
        .unwrap());
    assert!(gpu
        .submit_2d(&cpu, &shape(small, 0xff00_00ff, clip))
        .unwrap());
    let layer = Surface::new(6, 6, 0x8000_ff00).unwrap();
    gpu.compose(&cpu, &layer, rect(1, 1, 1, 1)).unwrap();
    gpu.publish(&cpu).unwrap();
    assert_eq!(
        published.transfer_stats().unwrap().unwrap().color_readbacks,
        0
    );
    assert!(gpu
        .submit_2d(&cpu, &shape(large, 0xffff_ffff, rect(0, 0, 2, 2)))
        .unwrap());
    let mut logical = Surface::new(6, 6, 0).unwrap();
    assert!(gpu.read(&mut logical, true).unwrap());
    assert_eq!(logical.pixels()[0], 0xffff_0000);
    assert_eq!(logical.pixels()[7], 0xff00_807f);
    assert_eq!(logical.pixels()[8], 0xff00_00ff);
    assert!(gpu.read(&mut logical, false).unwrap());
    assert_eq!(logical.pixels()[0], 0xffff_ffff);
    assert_eq!(logical.pixels()[7], 0xffff_ffff);
    assert_eq!(logical.pixels()[8], 0xff00_00ff);
}

#[test]
fn hd_outline_and_unifont_share_logical_advances_and_use_distinct_sampling() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height) = (48, 24);
    let cpu = Surface::new(width, height, 0xff10_2030).unwrap();
    let background = [16, 32, 48, 255];
    let ink = [136, 144, 152, 255];
    for scale in [2, 4] {
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let published = gpu.enable_resident_screen().unwrap();
        let font = FontSpec {
            face: FontFace2d::System,
            height: 16,
            baseline: 14,
            bold: false,
            italic: false,
            underlined: true,
        };
        let units = [u16::from(b'W'), 0x4e2d];
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::DrawText {
                    units: &units,
                    font,
                    top_left: Point { x: 3, y: 2 },
                    clip: rect(4, 1, 40, 21),
                    color: 0x80ff_ffff,
                }
            )
            .unwrap());
        gpu.publish(&cpu).unwrap();
        let pixels =
            crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
        let stride = width * scale;
        let at = |x, y| pixels[(y * stride + x) as usize];
        let baseline = 16 * scale;
        assert_eq!(at(0, 0), background);
        assert_eq!(at(4 * scale - 1, baseline), background);
        assert_eq!(at(4 * scale, baseline), ink);
        assert_eq!(at(31 * scale - 1, baseline), ink);
        assert_eq!(at(31 * scale, baseline), background);
        let outline_has_partial_coverage = (2 * scale..baseline)
            .any(|y| (4 * scale..15 * scale).any(|x| (17..136).contains(&at(x, y)[0])));
        assert!(outline_has_partial_coverage);

        let cjk = BitmapFont::system().glyph_layout(0x4e2d);
        for (row, x) in (0..14).flat_map(|row| (0..16).map(move |x| (row, x))) {
            let expected = if cjk.row_mask(row) & (1 << x) != 0 {
                ink
            } else {
                background
            };
            for sy in 0..scale {
                for sx in 0..scale {
                    assert_eq!(at((x + 15) * scale + sx, (row + 2) * scale + sy), expected);
                }
            }
        }
        assert_eq!(gpu.transfer_stats().color_readbacks, 0);
        let mut logical = Surface::new(width, height, 0).unwrap();
        assert!(gpu.read(&mut logical, true).unwrap());
        assert_eq!(logical.pixels()[(16 * width + 15) as usize], 0xff88_9098);
        assert_eq!(gpu.transfer_stats().color_readbacks, 1);
    }
}

#[test]
#[ignore = "release-mode HD LCDUI rectangle timing on the selected adapter"]
fn resident_rectangle_frame_cost() {
    use std::time::{Duration, Instant};

    use kilox_graphics::graphics::{Graphics, GraphicsState};

    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let clip = rect(0, 0, 240, 320);
    let cpu = Surface::new(240, 320, 0xff00_0000).unwrap();
    let mut overlay = Surface::new(240, 320, 0).unwrap();
    let rectangles: Vec<_> = (0..12)
        .flat_map(|y| {
            (0..10).map(move |x| Region {
                x: x * 23,
                y: y * 26,
                width: 22,
                height: 25,
            })
        })
        .collect();
    for direct in [false, true] {
        let mut renderer =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), 4).unwrap();
        renderer.enable_resident_screen().unwrap();
        let mut samples = [Duration::ZERO; 40];
        for (index, sample) in [Duration::ZERO; 10]
            .iter_mut()
            .chain(&mut samples)
            .enumerate()
        {
            let start = Instant::now();
            let color = 0xff30_5020 | index as u32;
            if direct {
                for &region in &rectangles {
                    assert!(renderer
                        .submit_2d(&cpu, &shape(Shape2d::FillRect(region), color, clip))
                        .unwrap());
                }
            } else {
                let mut state = GraphicsState::new(&overlay);
                state.set_argb_color(color);
                let mut graphics = Graphics::bind_screen_layer(&mut overlay, &mut state).unwrap();
                for &region in &rectangles {
                    graphics.fill_rect(region);
                }
                renderer.compose(&cpu, &overlay, clip).unwrap();
            }
            renderer.publish(&cpu).unwrap();
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(10)),
                })
                .unwrap();
            *sample = start.elapsed();
        }
        samples.sort_unstable();
        eprintln!(
            "4x direct={direct}: median {:.3} ms, p95 {:.3} ms",
            samples[20].as_secs_f64() * 1000.0,
            samples[37].as_secs_f64() * 1000.0
        );
        assert_eq!(renderer.transfer_stats().color_readbacks, 0);
    }
}
