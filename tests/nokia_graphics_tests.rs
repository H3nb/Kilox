// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::graphics::nokia::{IntPixelFormat, Manipulation, NokiaError};
use j2me_vm::graphics::{
    read_rgb, Graphics, GraphicsError, GraphicsState, ImageAnchor, Region, RgbLayout,
};
use j2me_vm::surface::{Point, Surface, SurfaceError};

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
