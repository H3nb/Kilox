// SPDX-License-Identifier: GPL-3.0-only
use kilox::graphics::image::RasterImage;
use kilox::graphics::nokia::{
    ByteMaskDest, BytePixelFormat, IntPixelFormat, Manipulation, NokiaError, ShortPixelFormat,
};
use kilox::graphics::{
    read_rgb, Graphics, GraphicsError, GraphicsState, ImageAnchor, Region, RgbLayout,
};
use kilox::surface::{Point, Surface, SurfaceError};

fn area(x: i32, y: i32, width: i32, height: i32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

fn layout(offset: i32, scanlength: i32) -> RgbLayout {
    RgbLayout { offset, scanlength }
}

#[test]
fn fills_a_translucent_polygon_in_one_pass_and_keeps_its_concavity() {
    let mut surface = Surface::new(5, 5, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    let points = [(0, 0), (5, 0), (5, 2), (2, 2), (2, 5), (0, 5)];
    graphics
        .fill_nokia_polygon(&points.map(|(x, y)| Point { x, y }), 0x80ff_ffff)
        .unwrap();
    for (y, row) in surface.pixels().as_chunks::<5>().0.iter().enumerate() {
        for (x, &pixel) in row.iter().enumerate() {
            let expected = if x <= 2 || y <= 2 {
                0xff80_8080
            } else {
                0xff00_0000
            };
            assert_eq!(pixel, expected, "pixel ({x}, {y})");
        }
    }
}

#[test]
fn polygon_uses_even_odd_fill_for_self_intersection_and_preserves_the_clip() {
    let mut surface = Surface::new(6, 6, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics.state_mut().set_clip(area(1, 1, 4, 4));
    let points = [(0, 0), (6, 6), (0, 6), (6, 0), (0, 0)];
    graphics
        .fill_nokia_polygon(&points.map(|(x, y)| Point { x, y }), 0xffff_ffff)
        .unwrap();
    let pixel = |x: usize, y: usize| surface.pixels()[y * 6 + x];
    assert_eq!(pixel(2, 1), 0xffff_ffff);
    assert_eq!(pixel(2, 3), 0xff00_0000);
    assert_eq!(pixel(3, 3), 0xffff_ffff);
    assert_eq!(pixel(3, 4), 0xffff_ffff);
    assert_eq!(pixel(2, 5), 0xff00_0000);
}

#[test]
fn nokia_argb_state_is_shared_and_lcdui_color_setters_restore_opacity() {
    let mut target = Surface::new(5, 1, 0xff00_00ff).unwrap();
    let mut state = GraphicsState::new(&target);
    assert_eq!(state.alpha(), 255);
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics.state_mut().set_argb_color(0x80ff_0000);
    assert_eq!(graphics.state().color(), 0x00ff_0000);
    assert_eq!(graphics.state().alpha(), 128);
    graphics
        .state_mut()
        .translate(Point { x: 1, y: 0 })
        .unwrap();
    graphics.state_mut().set_clip(area(0, 0, 1, 1));
    graphics.fill_rect(area(-1, 0, 4, 1));
    graphics
        .state_mut()
        .translate(Point { x: -1, y: 0 })
        .unwrap();
    graphics.state_mut().set_clip(area(0, 0, 5, 1));
    graphics.state_mut().set_argb_color(0x00ff_ffff);
    graphics.fill_rect(area(0, 0, 5, 1));
    graphics.state_mut().set_color(0x0100_ff00);
    assert_eq!(graphics.state().alpha(), 255);
    graphics.fill_rect(area(2, 0, 1, 1));
    graphics.state_mut().set_argb_color(0x1200_0000);
    graphics.state_mut().set_rgb(1, 2, 3).unwrap();
    assert_eq!(graphics.state().alpha(), 255);
    graphics.fill_rect(area(3, 0, 1, 1));
    graphics.state_mut().set_argb_color(0x1200_0000);
    graphics.state_mut().set_gray_scale(17).unwrap();
    assert_eq!(graphics.state().alpha(), 255);
    graphics.fill_rect(area(4, 0, 1, 1));
    assert_eq!(
        target.pixels(),
        &[
            0xff00_00ff,
            0xff80_007f,
            0xff00_ff00,
            0xff01_0203,
            0xff11_1111
        ]
    );
    state.set_argb_color(0x4012_3456);
    let before = state.clone();
    assert_eq!(state.set_rgb(1, 256, 3), Err(GraphicsError::InvalidColor));
    assert_eq!(state, before);
    assert_eq!(state.set_gray_scale(-1), Err(GraphicsError::InvalidColor));
    assert_eq!(state, before);
}

#[test]
fn nokia_rotates_counterclockwise_before_flips_for_every_manipulation() {
    let image =
        Surface::from_pixels(3, 2, Box::new([1, 2, 3, 4, 5, 6].map(|p| p | 0xff00_0000))).unwrap();
    let cases = [
        (0, (3, 2), [1, 2, 3, 4, 5, 6]),
        (0x2000, (3, 2), [3, 2, 1, 6, 5, 4]),
        (0x4000, (3, 2), [4, 5, 6, 1, 2, 3]),
        (0x6000, (3, 2), [6, 5, 4, 3, 2, 1]),
        (90, (2, 3), [3, 6, 2, 5, 1, 4]),
        (90 | 0x2000, (2, 3), [6, 3, 5, 2, 4, 1]),
        (90 | 0x4000, (2, 3), [1, 4, 2, 5, 3, 6]),
        (90 | 0x6000, (2, 3), [4, 1, 5, 2, 6, 3]),
        (180, (3, 2), [6, 5, 4, 3, 2, 1]),
        (180 | 0x2000, (3, 2), [4, 5, 6, 1, 2, 3]),
        (180 | 0x4000, (3, 2), [3, 2, 1, 6, 5, 4]),
        (180 | 0x6000, (3, 2), [1, 2, 3, 4, 5, 6]),
        (270, (2, 3), [4, 1, 5, 2, 6, 3]),
        (270 | 0x2000, (2, 3), [1, 4, 2, 5, 3, 6]),
        (270 | 0x4000, (2, 3), [6, 3, 5, 2, 4, 1]),
        (270 | 0x6000, (2, 3), [3, 6, 2, 5, 1, 4]),
    ];
    for (flags, (width, height), expected) in cases {
        let mut target = Surface::new(width, height, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&target);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_nokia_image(
                &image,
                Point {
                    x: width as i32,
                    y: height as i32,
                },
                ImageAnchor::try_from(40).unwrap(),
                Manipulation::try_from(flags).unwrap(),
            )
            .unwrap();
        assert_eq!(
            target.pixels(),
            expected.map(|p| p | 0xff00_0000),
            "flags {flags}"
        );
    }
}

#[test]
fn integer_pixels_preserve_signed_layout_clipping_and_format_alpha_rules() {
    let mut target = Surface::new(3, 2, 0xff00_00ff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_argb_color(0);
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics
        .draw_nokia_pixels(
            &[0x8000_ff00, 0xffff_0000, 0x0088_8888, 0x80ff_0000],
            layout(2, -2),
            area(-1, 0, 2, 2),
            Manipulation::try_from(0).unwrap(),
            IntPixelFormat::try_from(8888).unwrap(),
            true,
        )
        .unwrap();
    graphics
        .draw_nokia_pixels(
            &[0x0012_3456],
            layout(0, 1),
            area(1, 0, 1, 1),
            Manipulation::try_from(0).unwrap(),
            IntPixelFormat::try_from(888).unwrap(),
            true,
        )
        .unwrap();
    graphics
        .draw_nokia_pixels(
            &[0x0012_3456],
            layout(0, 1),
            area(2, 0, 1, 1),
            Manipulation::try_from(0).unwrap(),
            IntPixelFormat::Argb8888,
            false,
        )
        .unwrap();
    assert_eq!(
        target.pixels(),
        &[
            0xff80_007f,
            0xff12_3456,
            0xff12_3456,
            0xffff_0000,
            0xff00_00ff,
            0xff00_00ff
        ]
    );
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics
        .draw_nokia_pixels(
            &[0xff00_1122, 0xff33_4455],
            layout(0, 2),
            area(2, 0, 2, 1),
            Manipulation::try_from(90).unwrap(),
            IntPixelFormat::Argb8888,
            true,
        )
        .unwrap();
    assert_eq!(
        target.pixels(),
        &[
            0xff80_007f,
            0xff12_3456,
            0xff33_4455,
            0xffff_0000,
            0xff00_00ff,
            0xff00_1122,
        ]
    );
    assert_eq!(state.alpha(), 0);
}

#[test]
fn nokia_readback_uses_translation_ignores_clip_and_allows_overlapping_rows() {
    let mut target =
        Surface::from_pixels(3, 2, Box::new([1, 2, 3, 4, 5, 6].map(|p| p | 0xff00_0000))).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    state.set_clip(area(0, 0, 0, 0));
    let graphics = Graphics::bind(&mut target, &mut state).unwrap();
    let mut data = [99; 6];
    graphics
        .read_nokia_pixels(
            &mut data,
            layout(3, -2),
            area(0, 0, 2, 2),
            IntPixelFormat::Rgb888,
        )
        .unwrap();
    assert_eq!(data, [99, 5, 6, 2, 3, 99]);
    let mut overlap = [0; 2];
    graphics
        .read_nokia_pixels(
            &mut overlap,
            layout(0, 0),
            area(0, 0, 2, 2),
            IntPixelFormat::Argb8888,
        )
        .unwrap();
    assert_eq!(overlap, [0xff00_0005, 0xff00_0006]);
    assert_eq!(
        read_rgb(&target, &mut overlap, layout(0, 0), area(0, 0, 2, 2)),
        Err(GraphicsError::InvalidScanlength)
    );
}

#[test]
fn invalid_flags_layouts_and_source_limits_leave_context_and_arrays_unchanged() {
    for value in [-1, 1, 45, 360, 0x8000, 0x6000 | 91] {
        assert_eq!(
            Manipulation::try_from(value),
            Err(NokiaError::InvalidManipulation)
        );
    }
    for value in [0, -1, 565, 4444] {
        assert_eq!(
            IntPixelFormat::try_from(value),
            Err(NokiaError::UnsupportedFormat)
        );
    }
    let mut target = Surface::new(3, 2, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    let before = state.clone();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    for (source_layout, region, error) in [
        (
            layout(0, 2),
            area(0, 0, 2, 2),
            NokiaError::Graphics(GraphicsError::ArrayBounds),
        ),
        (
            layout(0, -1),
            area(0, 0, 1, 2),
            NokiaError::Graphics(GraphicsError::ArrayBounds),
        ),
        (
            layout(0, 0),
            area(0, 0, -1, 1),
            NokiaError::Graphics(GraphicsError::InvalidRegion),
        ),
        (
            layout(0, 0),
            area(0, 0, 1, 1_048_577),
            NokiaError::Surface(SurfaceError::InvalidDimensions),
        ),
    ] {
        assert_eq!(
            graphics.draw_nokia_pixels(
                &[1, 2, 3],
                source_layout,
                region,
                Manipulation::try_from(0).unwrap(),
                IntPixelFormat::Argb8888,
                true
            ),
            Err(error)
        );
    }
    let mut data = [99; 3];
    for (source_layout, region, error) in [
        (layout(0, 2), area(0, 0, 2, 2), GraphicsError::ArrayBounds),
        (
            layout(0, 1),
            area(-1, 0, 1, 1),
            GraphicsError::InvalidRegion,
        ),
        (layout(0, 1), area(2, 0, 1, 1), GraphicsError::InvalidRegion),
    ] {
        assert_eq!(
            graphics.read_nokia_pixels(&mut data, source_layout, region, IntPixelFormat::Argb8888),
            Err(NokiaError::Graphics(error))
        );
        assert_eq!(data, [99; 3]);
    }
    assert_eq!(target.pixels(), &[0xff00_0000; 6]);
    assert_eq!(state, before);
}

#[test]
fn short_formats_decode_channel_positions_and_quantize_back_to_unsigned_words() {
    for (value, word, expected, canonical) in [
        (444, 0xf123, 0xff11_2233, 0x0123),
        (4444, 0x8123, 0x8811_2233, 0x8123),
        (555, 0x8e30, 0xff19_8c84, 0x0e30),
        (1555, 0x8e30, 0xff19_8c84, 0x8e30),
        (565, 0x1a30, 0xff19_4584, 0x1a30),
    ] {
        let format = ShortPixelFormat::try_from(value).unwrap();
        let mut image = RasterImage::new_nokia_argb(1, 1, 0).unwrap();
        let mut state = GraphicsState::new(image.surface());
        image
            .bind_graphics(&mut state)
            .unwrap()
            .draw_nokia_short_pixels(
                &[word],
                layout(0, 1),
                area(0, 0, 1, 1),
                Manipulation::try_from(0).unwrap(),
                format,
                true,
            )
            .unwrap();
        assert_eq!(image.surface().pixels(), &[expected], "format {value}");
        let mut output = [0xffff; 3];
        image
            .bind_graphics(&mut state)
            .unwrap()
            .read_nokia_short_pixels(&mut output, layout(1, 1), area(0, 0, 1, 1), format)
            .unwrap();
        assert_eq!(output, [0xffff, canonical, 0xffff], "format {value}");
    }
    for value in [-1, 0, 332, 888, 8888, i32::MAX] {
        assert_eq!(
            ShortPixelFormat::try_from(value),
            Err(NokiaError::UnsupportedFormat)
        );
    }
}

#[test]
fn short_argb_transparency_blends_and_can_be_ignored_without_changing_color_state() {
    for (format, words, blended) in [
        (
            ShortPixelFormat::Argb4444,
            [0x0f00, 0x8f00, 0xff00],
            [0xff00_00ff, 0xff88_0077, 0xffff_0000],
        ),
        (
            ShortPixelFormat::Argb1555,
            [0x7c00, 0xfc00, 0xfc00],
            [0xff00_00ff, 0xffff_0000, 0xffff_0000],
        ),
    ] {
        for transparency in [true, false] {
            let mut target = Surface::new(3, 1, 0xff00_00ff).unwrap();
            let mut state = GraphicsState::new(&target);
            state.set_argb_color(0x4012_3456);
            let before = state.clone();
            Graphics::bind(&mut target, &mut state)
                .unwrap()
                .draw_nokia_short_pixels(
                    &words,
                    layout(0, 3),
                    area(0, 0, 3, 1),
                    Manipulation::try_from(0).unwrap(),
                    format,
                    transparency,
                )
                .unwrap();
            assert_eq!(
                target.pixels(),
                if transparency {
                    &blended
                } else {
                    &[0xffff_0000; 3]
                }
            );
            assert_eq!(state, before);
        }
    }
}

#[test]
fn short_pixels_compose_negative_stride_rotation_translation_and_clipping() {
    let mut target = Surface::new(3, 3, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    state.set_clip(area(0, 1, 1, 2));
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics
        .draw_nokia_short_pixels(
            &[1, 2, 3, 4, 5, 6],
            layout(3, -3),
            area(0, 0, 3, 2),
            Manipulation::try_from(90).unwrap(),
            ShortPixelFormat::Rgb444,
            true,
        )
        .unwrap();
    let mut output = [99; 6];
    graphics
        .read_nokia_short_pixels(
            &mut output,
            layout(4, -2),
            area(0, 0, 2, 3),
            ShortPixelFormat::Rgb444,
        )
        .unwrap();
    assert_eq!(output, [4, 0, 5, 0, 0, 0]);
    assert_eq!(
        target.pixels(),
        &[
            0xff00_0000,
            0xff00_0000,
            0xff00_0000,
            0xff00_0000,
            0xff00_0055,
            0xff00_0000,
            0xff00_0000,
            0xff00_0044,
            0xff00_0000,
        ]
    );
}

#[test]
fn short_readback_quantizes_alpha_threshold_and_rgb_without_touching_unused_slots() {
    let mut image = RasterImage::new_nokia_argb(2, 1, 0).unwrap();
    let mut state = GraphicsState::new(image.surface());
    let mut graphics = image.bind_graphics(&mut state).unwrap();
    graphics
        .draw_nokia_pixels(
            &[0x7fff_8000, 0x80ff_8000],
            layout(0, 2),
            area(0, 0, 2, 1),
            Manipulation::try_from(0).unwrap(),
            IntPixelFormat::Argb8888,
            true,
        )
        .unwrap();
    for (format, expected) in [
        (ShortPixelFormat::Rgb444, [0x0f80, 0x0f80]),
        (ShortPixelFormat::Argb4444, [0x7f80, 0x8f80]),
        (ShortPixelFormat::Rgb555, [0x7e00, 0x7e00]),
        (ShortPixelFormat::Argb1555, [0x7e00, 0xfe00]),
        (ShortPixelFormat::Rgb565, [0xfc00, 0xfc00]),
    ] {
        let mut output = [0xdead; 4];
        graphics
            .read_nokia_short_pixels(&mut output, layout(1, 2), area(0, 0, 2, 1), format)
            .unwrap();
        assert_eq!(output, [0xdead, expected[0], expected[1], 0xdead]);
    }
}

#[test]
fn short_validation_is_atomic_even_when_invalid_samples_would_be_clipped() {
    let mut target = Surface::new(2, 2, 0xff12_3456).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_clip(area(0, 0, 0, 0));
    let before = state.clone();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    for (source_layout, region, error) in [
        (layout(0, 2), area(0, 0, 2, 2), GraphicsError::ArrayBounds),
        (layout(0, -2), area(0, 0, 2, 2), GraphicsError::ArrayBounds),
        (
            layout(i32::MAX, i32::MIN),
            area(0, 0, 1, 3),
            GraphicsError::ArrayBounds,
        ),
        (
            layout(0, 0),
            area(0, 0, -1, 1),
            GraphicsError::InvalidRegion,
        ),
    ] {
        assert_eq!(
            graphics.draw_nokia_short_pixels(
                &[0xffff; 3],
                source_layout,
                region,
                Manipulation::try_from(0).unwrap(),
                ShortPixelFormat::Argb4444,
                true,
            ),
            Err(NokiaError::Graphics(error))
        );
    }
    for (destination_layout, region, error) in [
        (layout(0, 2), area(0, 0, 2, 2), GraphicsError::ArrayBounds),
        (layout(0, -2), area(0, 0, 2, 2), GraphicsError::ArrayBounds),
        (
            layout(0, 1),
            area(-1, 0, 1, 1),
            GraphicsError::InvalidRegion,
        ),
        (layout(0, 1), area(1, 0, 2, 1), GraphicsError::InvalidRegion),
    ] {
        let mut output = [0xdead; 3];
        assert_eq!(
            graphics.read_nokia_short_pixels(
                &mut output,
                destination_layout,
                region,
                ShortPixelFormat::Rgb565,
            ),
            Err(NokiaError::Graphics(error))
        );
        assert_eq!(output, [0xdead; 3]);
    }
    assert_eq!(target.pixels(), &[0xff12_3456; 4]);
    assert_eq!(state, before);
}

#[test]
fn draws_translucent_polygon_outline_in_one_pass_without_double_blending_vertices() {
    let mut surface = Surface::new(5, 5, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    // Closed square (1,1)-(3,3) with 50% alpha white: corners and edges must blend once.
    let square = [(1, 1), (3, 1), (3, 3), (1, 3)].map(|(x, y)| Point { x, y });
    graphics.draw_nokia_polygon(&square, 0x80ff_ffff).unwrap();
    for y in 0..5 {
        for x in 0..5 {
            let on_border = (x == 1 || x == 3) && (1..=3).contains(&y)
                || (y == 1 || y == 3) && (1..=3).contains(&x);
            let expected = if on_border { 0xff80_8080 } else { 0xff00_0000 };
            assert_eq!(surface.pixels()[y * 5 + x], expected, "pixel ({x}, {y})");
        }
    }

    // 2-point segment must also composite once (not twice from forward + closing edge).
    let mut seg = Surface::new(4, 1, 0xff00_0000).unwrap();
    let mut seg_state = GraphicsState::new(&seg);
    Graphics::bind(&mut seg, &mut seg_state)
        .unwrap()
        .draw_nokia_polygon(&[Point { x: 1, y: 0 }, Point { x: 2, y: 0 }], 0x80ff_ffff)
        .unwrap();
    assert_eq!(
        seg.pixels(),
        &[0xff00_0000, 0xff80_8080, 0xff80_8080, 0xff00_0000]
    );

    // 1-point polygon plots a single pixel; 0-point is a no-op; clip + translation apply.
    let mut pt = Surface::new(3, 3, 0xff00_0000).unwrap();
    let mut pt_state = GraphicsState::new(&pt);
    pt_state.translate(Point { x: 1, y: 1 }).unwrap();
    pt_state.set_clip(area(0, 0, 1, 1));
    let mut pt_g = Graphics::bind(&mut pt, &mut pt_state).unwrap();
    pt_g.draw_nokia_polygon(&[], 0xffff_ffff).unwrap();
    pt_g.draw_nokia_polygon(&[Point { x: 0, y: 0 }], 0x80ff_ffff)
        .unwrap();
    pt_g.draw_nokia_polygon(&[Point { x: 1, y: 0 }], 0xffff_ffff)
        .unwrap();
    assert_eq!(pt.pixels()[4], 0xff80_8080);
    assert_eq!(pt.pixels()[5], 0xff00_0000);
}

#[test]
fn byte_pixel_formats_round_trip_with_rotation_masks_and_atomic_validation() {
    // 1. TYPE_BYTE_1_GRAY_VERTICAL (2 columns x 9 rows -> 2 vertical bands).
    let mut vert = RasterImage::new_nokia_argb(2, 9, 0x0000_0000).unwrap();
    let mut vstate = GraphicsState::new(vert.surface());
    let src_v = [0b1010_0101u8 as i8, 0b0101_1010u8 as i8, 0x01, 0x00];
    let mask_v = [0xffu8 as i8, 0x0f, 0x01, 0x01];
    vert.bind_graphics(&mut vstate)
        .unwrap()
        .draw_nokia_byte_pixels(
            &src_v,
            Some(&mask_v),
            layout(0, 2),
            area(0, 0, 2, 9),
            Manipulation::try_from(0).unwrap(),
            BytePixelFormat::Gray1Vertical,
        )
        .unwrap();
    let mut out_v = [0i8; 4];
    let mut out_m = [0i8; 4];
    vert.bind_graphics(&mut vstate)
        .unwrap()
        .read_nokia_byte_pixels(
            &mut out_v,
            ByteMaskDest::Separate(&mut out_m),
            layout(0, 2),
            area(0, 0, 2, 9),
            BytePixelFormat::Gray1Vertical,
        )
        .unwrap();
    assert_eq!(out_m, [0xffu8 as i8, 0x0f, 0x01, 0x01]);
    assert_eq!(out_v[0] as u8, 0b1010_0101);
    assert_eq!(out_v[1] as u8 & 0x0f, 0x0a);
    assert_eq!(out_v[2] as u8 & 0x01, 0x01);
    assert_eq!(out_v[3] as u8 & 0x01, 0x00);

    // 2. TYPE_BYTE_2_GRAY, TYPE_BYTE_4_GRAY, TYPE_BYTE_8_GRAY, TYPE_BYTE_332_RGB.
    for (fmt, packed_px, packed_mask, w) in [
        (
            BytePixelFormat::Gray2,
            [0b00_01_10_11u8 as i8, 0],
            [0b11_11_11_11u8 as i8, 0],
            4,
        ),
        (
            BytePixelFormat::Gray4,
            [0x0fu8 as i8, 0x84u8 as i8],
            [0xffu8 as i8, 0xffu8 as i8],
            4,
        ),
        (
            BytePixelFormat::Gray8,
            [0x10, 0xe0u8 as i8],
            [0xffu8 as i8, 0x80u8 as i8],
            2,
        ),
        (
            BytePixelFormat::Rgb332,
            [0xe0u8 as i8, 0x1fu8 as i8],
            [0xffu8 as i8, 0xffu8 as i8],
            2,
        ),
    ] {
        let mut img = RasterImage::new_nokia_argb(w as u32, 1, 0x0000_0000).unwrap();
        let mut st = GraphicsState::new(img.surface());
        img.bind_graphics(&mut st)
            .unwrap()
            .draw_nokia_byte_pixels(
                &packed_px,
                Some(&packed_mask),
                layout(0, w),
                area(0, 0, w, 1),
                Manipulation::try_from(0).unwrap(),
                fmt,
            )
            .unwrap();
        let mut rd_px = [0i8; 2];
        let mut rd_mk = [0i8; 2];
        img.bind_graphics(&mut st)
            .unwrap()
            .read_nokia_byte_pixels(
                &mut rd_px,
                ByteMaskDest::Separate(&mut rd_mk),
                layout(0, w),
                area(0, 0, w, 1),
                fmt,
            )
            .unwrap();
        let used = if fmt == BytePixelFormat::Gray2 { 1 } else { 2 };
        assert_eq!(&rd_px[..used], &packed_px[..used], "pixels {fmt:?}");
        assert_eq!(&rd_mk[..used], &packed_mask[..used], "mask {fmt:?}");
    }

    // 3. Atomic validation on draw_nokia_byte_pixels: short mask leaves target untouched.
    let mut target = Surface::new(4, 2, 0xff11_2233).unwrap();
    let mut state = GraphicsState::new(&target);
    let err = Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_nokia_byte_pixels(
            &[0x55, 0x55],
            Some(&[0xffu8 as i8]),
            layout(0, 8),
            area(0, 0, 8, 2),
            Manipulation::try_from(0).unwrap(),
            BytePixelFormat::Gray1,
        );
    assert_eq!(err, Err(NokiaError::Graphics(GraphicsError::ArrayBounds)));
    assert_eq!(target.pixels(), &[0xff11_2233; 8]);

    // 4. Aliased destination (pixels == transparencyMask) writes mask cleanly without panic.
    let mut aliased = [0i8; 2];
    let mut img = RasterImage::new_nokia_argb(2, 1, 0x80ff_ffff).unwrap();
    let mut st = GraphicsState::new(img.surface());
    img.bind_graphics(&mut st)
        .unwrap()
        .read_nokia_byte_pixels(
            &mut aliased,
            ByteMaskDest::Aliased,
            layout(0, 2),
            area(0, 0, 2, 1),
            BytePixelFormat::Gray8,
        )
        .unwrap();
    assert_eq!(aliased, [0x80u8 as i8, 0x80u8 as i8]);
}
