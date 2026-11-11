// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::graphics::image::RasterImage;
use j2me_vm::graphics::{Graphics, GraphicsState, Region};
use j2me_vm::surface::{Point, Surface};

fn point(x: i32, y: i32) -> Point {
    Point { x, y }
}
fn area(x: i32, y: i32, width: i32, height: i32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn solid_lines_include_endpoints_and_keep_the_same_samples_when_reversed() {
    for (from, to, indices) in [
        (point(0, 0), point(6, 3), [0, 8, 9, 17, 18, 26, 27]),
        (point(0, 0), point(3, 6), [0, 8, 15, 23, 30, 38, 45]),
        (point(0, 3), point(6, 0), [21, 15, 16, 10, 11, 5, 6]),
        (point(3, 0), point(0, 6), [3, 9, 16, 22, 29, 35, 42]),
    ] {
        let mut expected = [0xff00_0000; 49];
        for index in indices {
            expected[index] = 0xff11_2233;
        }
        for (from, to) in [(from, to), (to, from)] {
            let mut surface = Surface::new(7, 7, 0xff00_0000).unwrap();
            let mut state = GraphicsState::new(&surface);
            state.set_color(0x0011_2233);
            Graphics::bind(&mut surface, &mut state)
                .unwrap()
                .draw_line(from, to);
            assert_eq!(surface.pixels(), expected, "{from:?} to {to:?}");
        }
    }
}

#[test]
fn clipping_filters_original_line_samples_after_translation_without_restarting_the_phase() {
    for (from, to) in [
        (point(-5, -2), point(8, 5)),
        (point(1, -8), point(4, 9)),
        (point(-5, 8), point(9, -2)),
        (point(4, 9), point(-2, -5)),
    ] {
        let mut whole = Surface::new(7, 7, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&whole);
        state.set_color(0x00ff_ffff);
        state.translate(point(2, 1)).unwrap();
        Graphics::bind(&mut whole, &mut state)
            .unwrap()
            .draw_line(from, to);
        let mut clipped = Surface::new(7, 7, 0xff00_0000).unwrap();
        state.set_clip(area(-1, 0, 3, 4));
        Graphics::bind(&mut clipped, &mut state)
            .unwrap()
            .draw_line(from, to);
        let expected: Vec<u32> = whole
            .pixels()
            .iter()
            .enumerate()
            .map(|(index, pixel)| {
                if (1..4).contains(&(index % 7)) && (1..5).contains(&(index / 7)) {
                    *pixel
                } else {
                    0xff00_0000
                }
            })
            .collect();
        assert_eq!(clipped.pixels(), expected);
    }
}

#[test]
fn rectangle_corners_and_zero_length_lines_composite_only_once_on_argb_targets() {
    let mut image = RasterImage::new_nokia_argb(4, 4, 0).unwrap();
    let mut state = GraphicsState::new(image.surface());
    state.set_argb_color(0x80ff_0000);
    image
        .bind_graphics(&mut state)
        .unwrap()
        .draw_rect(area(0, 0, 3, 3));
    let mut expected = [0; 16];
    for (index, pixel) in expected.iter_mut().enumerate() {
        if index / 4 == 0 || index / 4 == 3 || index % 4 == 0 || index % 4 == 3 {
            *pixel = 0x80ff_0000;
        }
    }
    assert_eq!(image.surface().pixels(), expected);
    image
        .bind_graphics(&mut state)
        .unwrap()
        .draw_line(point(1, 1), point(1, 1));
    expected[5] = 0x80ff_0000;
    state.set_argb_color(0x00ff_ffff);
    image
        .bind_graphics(&mut state)
        .unwrap()
        .draw_line(point(0, 0), point(3, 3));
    assert_eq!(image.surface().pixels(), expected);
}

#[test]
fn rectangle_zero_extents_collapse_and_negative_extents_draw_nothing() {
    let cases: [(Region, &[usize]); 7] = [
        (area(1, 0, 0, 2), &[1, 4, 7]),
        (area(0, 1, 2, 0), &[3, 4, 5]),
        (area(1, 1, 0, 0), &[4]),
        (area(0, 0, 1, 1), &[0, 1, 3, 4]),
        (area(0, 0, 1, 2), &[0, 1, 3, 4, 6, 7]),
        (area(0, 0, -1, 2), &[]),
        (area(0, 0, 2, -1), &[]),
    ];
    for (region, indices) in cases {
        let mut image = RasterImage::new_nokia_argb(3, 3, 0).unwrap();
        let mut state = GraphicsState::new(image.surface());
        state.set_argb_color(0x80ff_0000);
        image.bind_graphics(&mut state).unwrap().draw_rect(region);
        let mut expected = [0; 9];
        for index in indices {
            expected[*index] = 0x80ff_0000;
        }
        assert_eq!(image.surface().pixels(), expected, "{region:?}");
    }
}

#[test]
fn extreme_coordinates_are_sampled_only_inside_the_bounded_clip() {
    let cases: [(Point, Point, &[usize]); 4] = [
        (
            point(i32::MIN, i32::MIN),
            point(i32::MAX, i32::MAX),
            &[0, 4, 8],
        ),
        (point(i32::MIN, 1), point(i32::MAX, 1), &[3, 4, 5]),
        (point(1, i32::MIN), point(1, i32::MAX), &[1, 4, 7]),
        (point(i32::MIN, i32::MAX), point(i32::MAX, i32::MIN), &[]),
    ];
    for (from, to, indices) in cases {
        let mut target = Surface::new(3, 3, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&target);
        state.set_color(0x00ff_ffff);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_line(from, to);
        let mut expected = [0xff00_0000; 9];
        for index in indices {
            expected[*index] = 0xffff_ffff;
        }
        assert_eq!(target.pixels(), expected);
    }
    let mut target = Surface::new(3, 3, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_color(0x00ff_ffff);
    state.translate(point(3 - i32::MAX, 0)).unwrap();
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_rect(area(i32::MAX - 3, 0, i32::MAX, 2));
    assert_eq!(
        target.pixels(),
        &[
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xff00_0000,
            0xff00_0000,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
        ]
    );
}
