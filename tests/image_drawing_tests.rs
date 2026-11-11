// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::graphics::{
    Graphics, GraphicsError, GraphicsState, ImageAnchor, ImageTransform, Region,
};
use j2me_vm::surface::{Point, Surface};

fn region(x: i32, y: i32, width: i32, height: i32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

fn source() -> Surface {
    Surface::from_pixels(
        3,
        2,
        Box::new([1, 2, 3, 4, 5, 6].map(|pixel| pixel | 0xff00_0000)),
    )
    .unwrap()
}

#[test]
fn each_midp_transform_has_the_expected_non_square_pixel_order() {
    let image = Surface::from_pixels(
        5,
        4,
        Box::new(
            [
                99, 99, 99, 99, 99, 99, 1, 2, 3, 99, 99, 4, 5, 6, 99, 99, 99, 99, 99, 99,
            ]
            .map(|pixel| pixel | 0xff00_0000),
        ),
    )
    .unwrap();
    let cases = [
        (0, ImageTransform::None, (3, 2), [1, 2, 3, 4, 5, 6]),
        (1, ImageTransform::MirrorRot180, (3, 2), [4, 5, 6, 1, 2, 3]),
        (2, ImageTransform::Mirror, (3, 2), [3, 2, 1, 6, 5, 4]),
        (3, ImageTransform::Rot180, (3, 2), [6, 5, 4, 3, 2, 1]),
        (4, ImageTransform::MirrorRot270, (2, 3), [1, 4, 2, 5, 3, 6]),
        (5, ImageTransform::Rot90, (2, 3), [4, 1, 5, 2, 6, 3]),
        (6, ImageTransform::Rot270, (2, 3), [3, 6, 2, 5, 1, 4]),
        (7, ImageTransform::MirrorRot90, (2, 3), [6, 3, 5, 2, 4, 1]),
    ];
    for (value, transform, (width, height), expected) in cases {
        assert_eq!(ImageTransform::try_from(value), Ok(transform));
        let mut target = Surface::new(width, height, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&target);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_region(
                &image,
                region(1, 1, 3, 2),
                transform,
                Point { x: 0, y: 0 },
                ImageAnchor::TOP_LEFT,
            )
            .unwrap();
        assert_eq!(
            target.pixels(),
            expected.map(|pixel| pixel | 0xff00_0000),
            "{transform:?}"
        );
    }
}

#[test]
fn image_anchors_include_odd_width_centering_and_zero_defaults_to_top_left() {
    let image = source();
    for (flags, x, y) in [
        (0, 3, 3),
        (20, 3, 3),
        (17, 2, 3),
        (24, 0, 3),
        (6, 3, 2),
        (3, 2, 2),
        (10, 0, 2),
        (36, 3, 1),
        (33, 2, 1),
        (40, 0, 1),
    ] {
        let mut target = Surface::new(7, 6, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&target);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_image(
                &image,
                Point { x: 3, y: 3 },
                ImageAnchor::try_from(flags).unwrap(),
            )
            .unwrap();
        let mut expected = [0xff00_0000; 42];
        expected[y * 7 + x..y * 7 + x + 3].copy_from_slice(&image.pixels()[..3]);
        expected[(y + 1) * 7 + x..(y + 1) * 7 + x + 3].copy_from_slice(&image.pixels()[3..]);
        assert_eq!(target.pixels(), expected, "anchor {flags}");
    }
}

#[test]
fn transformed_anchor_translation_and_clip_preserve_source_pixel_mapping() {
    let image = source();
    let mut target = Surface::new(4, 4, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: -1 }).unwrap();
    state.set_clip(region(1, 2, 1, 2));
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_region(
            &image,
            region(0, 0, 3, 2),
            ImageTransform::Rot90,
            Point { x: 3, y: 4 },
            ImageAnchor::try_from(40).unwrap(),
        )
        .unwrap();
    let mut expected = [0xff00_0000; 16];
    expected[6] = 0xff00_0005;
    expected[10] = 0xff00_0006;
    assert_eq!(target.pixels(), expected);

    let mut target = Surface::new(2, 1, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: i32::MAX, y: 0 }).unwrap();
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_region(
            &image,
            region(0, 0, 3, 1),
            ImageTransform::None,
            Point {
                x: i32::MIN + 2,
                y: 0,
            },
            ImageAnchor::try_from(24).unwrap(),
        )
        .unwrap();
    assert_eq!(target.pixels(), &[0xff00_0003, 0xff00_0000]);
}

#[test]
fn image_alpha_composes_in_call_order_without_using_the_current_color() {
    let image =
        Surface::from_pixels(3, 1, Box::new([0x0012_3456, 0x80ff_0000, 0xff00_ff00])).unwrap();
    let mut target = Surface::new(3, 1, 0xff00_00ff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_color(0x00ff_ffff);
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics
        .draw_image(&image, Point { x: 0, y: 0 }, ImageAnchor::TOP_LEFT)
        .unwrap();
    assert_eq!(target.pixels(), &[0xff00_00ff, 0xff80_007f, 0xff00_ff00]);
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    graphics
        .draw_region(
            &image,
            region(1, 0, 1, 1),
            ImageTransform::None,
            Point { x: 2, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(target.pixels(), &[0xff00_00ff, 0xff80_007f, 0xff80_7f00]);
    assert_eq!(image.pixels(), &[0x0012_3456, 0x80ff_0000, 0xff00_ff00]);
    assert_eq!(state.color(), 0x00ff_ffff);
}

#[test]
fn invalid_image_parameters_reject_before_drawing_even_when_clipped() {
    for value in [-1, 8, i32::MAX] {
        assert_eq!(
            ImageTransform::try_from(value),
            Err(GraphicsError::InvalidTransform)
        );
    }
    for value in [-1, 1, 2, 4, 8, 16, 32, 64, 21, 18, 256] {
        assert_eq!(
            ImageAnchor::try_from(value),
            Err(GraphicsError::InvalidAnchor)
        );
    }
    let image = source();
    let mut target = Surface::new(2, 2, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_clip(region(0, 0, 0, 0));
    let before = state.clone();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    for area in [
        region(-1, 0, 1, 1),
        region(0, -1, 1, 1),
        region(0, 0, -1, 1),
        region(0, 0, 1, -1),
        region(2, 0, 2, 1),
        region(0, 2, 1, 1),
        region(i32::MAX, 0, i32::MAX, 1),
    ] {
        assert_eq!(
            graphics.draw_region(
                &image,
                area,
                ImageTransform::None,
                Point { x: 0, y: 0 },
                ImageAnchor::TOP_LEFT
            ),
            Err(GraphicsError::InvalidRegion)
        );
    }
    graphics
        .draw_region(
            &image,
            region(3, 0, 0, 2),
            ImageTransform::Rot90,
            Point {
                x: i32::MIN,
                y: i32::MAX,
            },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(target.pixels(), &[0xff00_0000; 4]);
    assert_eq!(state, before);
}

#[test]
fn image_area_copy_preserves_original_pixels_under_overlap_translation_and_clip() {
    let pixels: Vec<u32> = (1..=20).map(|pixel| pixel | 0xff00_0000).collect();
    let mut target = Surface::from_pixels(5, 4, pixels.into_boxed_slice()).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 1 }).unwrap();
    state.set_clip(region(1, 1, 2, 2));
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .copy_image_area(
            region(-1, -1, 4, 3),
            Point { x: 4, y: 3 },
            ImageAnchor::try_from(40).unwrap(),
        )
        .unwrap();
    // Source is physical (0,0)..(4,3), destination starts at (1,1),
    // and only physical columns 2..4 and rows 2..4 are writable.
    assert_eq!(
        target.pixels(),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 7, 8, 15, 16, 17, 12, 13, 20,]
            .map(|pixel| pixel | 0xff00_0000)
    );
}

#[test]
fn invalid_copy_source_is_not_clipped_into_validity() {
    let mut target = source();
    let before_pixels = target.pixels().to_vec();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    state.set_clip(region(0, 0, 0, 0));
    let before_state = state.clone();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    for area in [
        region(-2, 0, 1, 1),
        region(0, 0, 3, 1),
        region(0, -1, 1, 1),
        region(0, 0, -1, 1),
        region(i32::MAX, 0, i32::MAX, 1),
    ] {
        assert_eq!(
            graphics.copy_image_area(area, Point { x: 0, y: 0 }, ImageAnchor::TOP_LEFT),
            Err(GraphicsError::InvalidRegion)
        );
    }
    graphics
        .copy_image_area(
            region(2, 0, 0, 2),
            Point { x: 0, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(target.pixels(), before_pixels);
    assert_eq!(state, before_state);
}
