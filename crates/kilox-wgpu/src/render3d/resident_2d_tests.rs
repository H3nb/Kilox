// SPDX-License-Identifier: MPL-2.0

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
                cache_key: None,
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
    let sys = BitmapFont::system();
    let w_advance = sys.char_width(u16::from(b'W'));
    let cjk_x = 3 + w_advance;
    let total_end = cjk_x + 16;
    let base_row = 2 + sys.baseline();
    for scale in [2, 4, 8, 16] {
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        if gpu.max_screen_scale((width, height), true).unwrap_or(0) < scale {
            continue;
        }
        let published = gpu.enable_resident_screen().unwrap();
        let font = FontSpec {
            face: FontFace2d::System,
            height: sys.height() as u8,
            baseline: sys.baseline() as u8,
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
        let baseline = base_row * scale;
        assert_eq!(at(0, 0), background);
        assert_eq!(at(4 * scale - 1, baseline), background);
        assert_eq!(at(4 * scale, baseline), ink);
        assert_eq!(at(total_end * scale - 1, baseline), ink);
        assert_eq!(at(total_end * scale, baseline), background);
        let outline_has_partial_coverage = (2 * scale..baseline)
            .any(|y| (4 * scale..cjk_x * scale).any(|x| (17..136).contains(&at(x, y)[0])));
        assert!(outline_has_partial_coverage);

        let cjk = sys.glyph_layout(0x4e2d);
        for (row, x) in (0..sys.baseline()).flat_map(|row| (0..16).map(move |x| (row, x))) {
            let expected = if cjk.row_mask(row) & (1 << x) != 0 {
                ink
            } else {
                background
            };
            for sy in 0..scale {
                for sx in 0..scale {
                    assert_eq!(
                        at((x + cjk_x) * scale + sx, (row + 2) * scale + sy),
                        expected
                    );
                }
            }
        }
        assert_eq!(gpu.transfer_stats().color_readbacks, 0);
        let mut logical = Surface::new(width, height, 0).unwrap();
        assert!(gpu.read(&mut logical, true).unwrap());
        assert_eq!(
            logical.pixels()[(base_row * width + cjk_x) as usize],
            0xff88_9098
        );
        assert_eq!(gpu.transfer_stats().color_readbacks, 1);
    }
}

#[test]
fn hd_unifont_keeps_native_strokes_inside_styled_logical_cells() {
    let native = BitmapFont::unifont();
    let units = [0xff76, 0x6f22];
    let glyphs = units.map(|unit| native.glyph_layout(unit));
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (32, 14, 8);
    let cpu = Surface::new(width, height, 0xff10_2030).unwrap();
    let background = [16, 32, 48, 255];
    let ink = [255; 4];
    for (mono, style) in [(false, 0), (true, 0), (true, 3)] {
        let bitmap = BitmapFont::with_appearance(10, mono, style);
        assert!(units
            .iter()
            .all(|&unit| bitmap.glyph_layout(unit).outline_face().is_none()));
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let published = gpu.enable_resident_screen().unwrap();
        let font = FontSpec {
            face: if mono {
                FontFace2d::Monospace
            } else {
                FontFace2d::System
            },
            height: 10,
            baseline: bitmap.baseline() as u8,
            bold: style & 1 != 0,
            italic: style & 2 != 0,
            underlined: false,
        };
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::DrawText {
                    units: &units,
                    font,
                    top_left: Point { x: 1, y: 2 },
                    clip: rect(2, 3, 25, 8),
                    color: 0xffff_ffff,
                },
            )
            .unwrap());
        gpu.publish(&cpu).unwrap();
        let pixels =
            crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
        for y in 0..height * scale {
            for x in 0..width * scale {
                let mut expected = background;
                if (2 * scale..27 * scale).contains(&x) && (3 * scale..11 * scale).contains(&y) {
                    let row = y - 2 * scale;
                    let shear = if font.italic {
                        (9 - row / scale) / 6
                    } else {
                        0
                    };
                    let starts = [
                        1 + if mono { 2 } else { 0 },
                        1 + bitmap.char_width(units[0]),
                    ];
                    for (glyph, start) in glyphs.into_iter().zip(starts) {
                        let left = (start + shear) * scale;
                        if let Some(col) = x.checked_sub(left) {
                            let bold = if font.bold { scale } else { 0 };
                            if (col.saturating_sub(bold)..=col).any(|source_x| {
                                let source_x = source_x / 5;
                                source_x < glyph.advance()
                                    && glyph.row_mask(row / 5) & (1 << source_x) != 0
                            }) {
                                expected = ink;
                            }
                        }
                    }
                }
                assert_eq!(
                    pixels[(y * width * scale + x) as usize],
                    expected,
                    "({x}, {y}), mono {mono}, style {style}"
                );
            }
        }
    }
}

#[test]
fn hd_unifont_fractional_coverage_matches_subpixel_reference() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (16, 12, 3);
    let unit = 0x6f22;
    let bitmap = BitmapFont::with_appearance(12, false, 3);
    let native = BitmapFont::unifont().glyph_layout(unit);
    let cpu = Surface::new(width, height, 0xff00_0000).unwrap();
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::DrawText {
                units: &[unit],
                font: FontSpec {
                    face: FontFace2d::System,
                    height: 12,
                    baseline: bitmap.baseline() as u8,
                    bold: true,
                    italic: true,
                    underlined: false,
                },
                top_left: Point { x: 0, y: 0 },
                clip: rect(0, 0, width, height),
                color: 0xffff_ffff,
            },
        )
        .unwrap());
    gpu.publish(&cpu).unwrap();
    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let mut found_partial = false;
    for y in 0..height * scale {
        for x in 0..width * scale {
            // At 36/16 each native pixel spans 9 quarter-pixels. Sample the
            // entire destination pixel and test occupancy after bold and shear.
            let shear = (11 - y / scale) / 6 * scale * 4;
            let mut hits = 0;
            for sub_y in y * 4..y * 4 + 4 {
                let mask = native.row_mask(sub_y / 9);
                for sub_x in x * 4..x * 4 + 4 {
                    if let Some(local_x) = sub_x.checked_sub(shear) {
                        let bold = scale * 4;
                        if (local_x.saturating_sub(bold)..=local_x)
                            .any(|src| src / 9 < 16 && mask & (1 << (src / 9)) != 0)
                        {
                            hits += 1;
                        }
                    }
                }
            }
            found_partial |= (1..16).contains(&hits);
            let alpha = ((hits * 255 + 8) / 16) as u8;
            assert_eq!(
                pixels[(y * width * scale + x) as usize],
                [alpha, alpha, alpha, 255],
                "pixel ({x}, {y})"
            );
        }
    }
    assert!(found_partial);
}

#[test]
fn hd_monospace_and_italic_render_antialiased_vectors_within_clip() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height) = (64, 24);
    let cpu = Surface::new(width, height, 0xff10_2030).unwrap();
    let background = [16, 32, 48, 255];
    let scale = 4;
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    let mono = BitmapFont::with_appearance(16, true, 0);
    let italic = BitmapFont::with_appearance(16, false, 2);
    let mono_units: Vec<u16> = "O0".encode_utf16().collect();
    let italic_units: Vec<u16> = "jf".encode_utf16().collect();
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::DrawText {
                units: &mono_units,
                font: FontSpec {
                    face: FontFace2d::Monospace,
                    height: mono.height() as u8,
                    baseline: mono.baseline() as u8,
                    bold: false,
                    italic: false,
                    underlined: false,
                },
                top_left: Point { x: 4, y: 2 },
                clip: rect(4, 2, 24, 16),
                color: 0xffff_ffff,
            }
        )
        .unwrap());
    assert!(gpu
        .submit_2d(
            &cpu,
            &DrawCommand2d::DrawText {
                units: &italic_units,
                font: FontSpec {
                    face: FontFace2d::Proportional,
                    height: italic.height() as u8,
                    baseline: italic.baseline() as u8,
                    bold: false,
                    italic: true,
                    underlined: false,
                },
                top_left: Point { x: 34, y: 2 },
                clip: rect(32, 2, 24, 16),
                color: 0xffff_ffff,
            }
        )
        .unwrap());
    gpu.publish(&cpu).unwrap();
    let pixels = crate::tests::readback(&device, &queue, &published.texture().unwrap().unwrap());
    let stride = width * scale;
    let at = |x, y| pixels[(y * stride + x) as usize];
    // Monospace uses Fira Mono vector outlines (partial AA grays, not 1-bit blocks).
    assert!((2 * scale..18 * scale)
        .any(|y| (4 * scale..24 * scale).any(|x| (17..254).contains(&at(x, y)[0]))));
    // Italic renders partial AA inside its clip without leaking past x=32..56.
    assert!((2 * scale..18 * scale)
        .any(|y| (32 * scale..56 * scale).any(|x| (17..254).contains(&at(x, y)[0]))));
    for y in 0..height * scale {
        assert_eq!(at(31 * scale, y), background);
        assert_eq!(at(56 * scale, y), background);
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

#[test]
fn hd_offscreen_text_blits_game_flush_and_published_mipmaps_stay_hd() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height) = (64, 32);
    let screen_cpu = Surface::new(width, height, 0xff10_2030).unwrap();
    let off_cpu = Surface::new(width, height, 0xff20_3040).unwrap();
    let italic = BitmapFont::with_appearance(16, false, 2);
    let units: Vec<u16> = "Sky".encode_utf16().collect();
    let font = FontSpec {
        face: FontFace2d::Proportional,
        height: italic.height() as u8,
        baseline: italic.baseline() as u8,
        bold: false,
        italic: true,
        underlined: false,
    };

    for scale in [4u32, 8] {
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        if gpu.max_screen_scale((width, height), true).unwrap_or(0) < scale {
            continue;
        }
        let published = gpu.enable_resident_screen().unwrap();
        // Draw HD italic text onto offscreen surface (owner 42) — e.g. GameCanvas buffer.
        assert!(gpu
            .submit_offscreen_2d(
                42,
                &off_cpu,
                &DrawCommand2d::DrawText {
                    units: &units,
                    font,
                    top_left: Point { x: 4, y: 4 },
                    clip: rect(0, 0, width, height),
                    color: 0xffff_ffff,
                }
            )
            .unwrap());
        // Flush HD offscreen buffer directly to HD working screen (GPU-to-GPU).
        assert!(gpu
            .flush_hd_game_buffer(&screen_cpu, 42, rect(0, 0, width, height), false)
            .unwrap());
        gpu.publish(&screen_cpu).unwrap();

        let tex = published.texture().unwrap().unwrap();
        assert!(tex.mip_level_count() >= 3);
        let pixels = crate::tests::readback(&device, &queue, &tex);
        let stride = width * scale;
        let at = |x, y| pixels[(y * stride + x) as usize];
        // Prove true subpixel HD vector rendering (pixels vary WITHIN a single logical cell!).
        let mut has_subpixel_variation = false;
        'outer: for ly in 4..20 {
            for lx in 4..36 {
                let first = at(lx * scale, ly * scale);
                for sy in 0..scale {
                    for sx in 0..scale {
                        if at(lx * scale + sx, ly * scale + sy) != first {
                            has_subpixel_variation = true;
                            break 'outer;
                        }
                    }
                }
            }
        }
        assert!(
            has_subpixel_variation,
            "expected true subpixel HD variation inside offscreen-flushed text at {scale}x"
        );

        // Also test blit_offscreen_to_screen with HD surface preserved.
        assert!(gpu
            .blit_offscreen_to_screen(
                &screen_cpu,
                42,
                rect(0, 0, width, height),
                ImageTransform2d::Identity,
                Point { x: 0, y: 0 },
                rect(0, 0, width, height),
            )
            .unwrap());

        // Lazy 1x logical readback resolves non-background text pixels cleanly.
        let mut resolved = Surface::new(width, height, 0).unwrap();
        assert!(gpu.read_offscreen(42, &mut resolved).unwrap());
        assert!(resolved.pixels().iter().any(|&p| p != 0xff20_3040));

        // GC retention drops unreachable offscreen GPU mirrors cleanly.
        gpu.retain_offscreen(&mut |_| false);
        assert!(!gpu.read_offscreen(42, &mut resolved).unwrap());
    }
}

#[test]
fn batched_mixed_2d_shapes_blits_and_outlined_text_preserve_order_across_frames() {
    let Some((_guard, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let (width, height, scale) = (128, 96, 4);
    let mut gpu =
        WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).expect("renderer");
    let published = gpu.enable_resident_screen().expect("resident");
    let cpu = Surface::new(width, height, 0xff10_1820).expect("surface");
    let full = rect(0, 0, width, height);

    // Build two distinct small sprites to verify shelf-packed blit offsets do not collide.
    let sprite_a = Surface::new(12, 12, 0xffff_2020).expect("sprite a");
    let sprite_b = Surface::new(12, 12, 0xff20_ff40).expect("sprite b");
    let bold_font = BitmapFont::with_appearance(16, false, 1);
    let font = FontSpec {
        face: FontFace2d::Proportional,
        height: bold_font.height() as u8,
        baseline: bold_font.baseline() as u8,
        bold: true,
        italic: false,
        underlined: false,
    };
    let label: Vec<u16> = "Bounce Tales".encode_utf16().collect();

    // Record two consecutive frames with mixed fills, translucent shapes, shelf-packed blits,
    // and 9-pass outlined HD text before publishing each frame.
    for frame in 0..2u32 {
        let bg = if frame == 0 { 0xff10_1820 } else { 0xff18_2430 };
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::Shape {
                    shape: Shape2d::FillRect(Region {
                        x: 0,
                        y: 0,
                        width: width as i32,
                        height: height as i32,
                    }),
                    translation: Point { x: 0, y: 0 },
                    clip: full,
                    color: bg,
                    stroke_dotted: false,
                },
            )
            .unwrap());
        // Translucent rectangle + two distinct sprite blits in the same batch.
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::Shape {
                    shape: Shape2d::FillRect(Region {
                        x: 8,
                        y: 44,
                        width: 112,
                        height: 36,
                    }),
                    translation: Point { x: 0, y: 0 },
                    clip: full,
                    color: 0x8020_4080,
                    stroke_dotted: false,
                },
            )
            .unwrap());
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::BlitSurface {
                    image: &sprite_a,
                    source: rect(0, 0, 12, 12),
                    transform: ImageTransform2d::Identity,
                    top_left: Point { x: 10, y: 10 },
                    clip: full,
                    cache_key: None,
                },
            )
            .unwrap());
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::BlitSurface {
                    image: &sprite_b,
                    source: rect(0, 0, 12, 12),
                    transform: ImageTransform2d::Identity,
                    top_left: Point { x: 30, y: 10 },
                    clip: full,
                    cache_key: None,
                },
            )
            .unwrap());
        // 9-pass outlined string (8 dark shadows + 1 bright fill) in one batched encoder.
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                assert!(gpu
                    .submit_2d(
                        &cpu,
                        &DrawCommand2d::DrawText {
                            units: &label,
                            font,
                            top_left: Point {
                                x: 14 + dx,
                                y: 52 + dy,
                            },
                            clip: full,
                            color: 0xff00_0000,
                        },
                    )
                    .unwrap());
            }
        }
        assert!(gpu
            .submit_2d(
                &cpu,
                &DrawCommand2d::DrawText {
                    units: &label,
                    font,
                    top_left: Point { x: 14, y: 52 },
                    clip: full,
                    color: 0xffff_ff80,
                },
            )
            .unwrap());
        gpu.publish(&cpu).unwrap();
    }

    // Verify the two shelf-packed sprites kept their distinct colors and did not overwrite each other.
    let mut resolved = Surface::new(width, height, 0).unwrap();
    assert!(gpu.read(&mut resolved, true).unwrap());
    let stride = width as usize;
    assert_eq!(resolved.pixels()[15 * stride + 15], 0xffff_2020);
    assert_eq!(resolved.pixels()[15 * stride + 35], 0xff20_ff40);

    // Verify the published HD texture has mipmaps and bright yellow text pixels inside the box.
    let tex = published.texture().unwrap().expect("published texture");
    assert!(tex.mip_level_count() > 1);
    let pixels = crate::tests::readback(&device, &queue, &tex);
    let hd_stride = width * scale;
    let has_yellow_text = (52 * scale..68 * scale).any(|y| {
        (14 * scale..114 * scale).any(|x| {
            let [r, g, b, _] = pixels[(y * hd_stride + x) as usize];
            r > 220 && g > 220 && b < 180
        })
    });
    assert!(
        has_yellow_text,
        "expected batched 9-pass outlined HD text to render bright fill pixels"
    );
}

#[test]
fn sdk_explicit_readback_matches_software_without_losing_presentation() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 1).unwrap();
    let screen = gpu.enable_resident_screen().unwrap();
    let open = |config| {
        kilox_ffi::KiloxEngine::prepare_runtime(
            include_bytes!("../../../../tests/fixtures/embedding-budget-48_0.jar"),
            None,
            1,
            16,
            24,
            config,
        )
        .unwrap()
    };
    let mut config = kilox_ffi::EngineConfig::default();
    config.renderer_3d = Some(Box::new(gpu));
    let mut resident = open(config);
    let mut software = open(Default::default());
    for engine in [&mut resident, &mut software] {
        for dt in [0, 10_000_000, 0] {
            engine.advance(dt).unwrap();
        }
    }
    assert!(screen.texture().unwrap().is_some());
    assert!(resident.cpu_frame().is_none());
    assert_eq!(resident.logical_size(), (16, 24));
    assert_eq!(software.cpu_frame().unwrap()[0], 0xff11_2233);
    assert_eq!(resident.read_cpu_frame().unwrap(), software.cpu_frame());
    assert!(resident.cpu_frame().is_none());
    assert!(screen.texture().unwrap().is_some());
}
