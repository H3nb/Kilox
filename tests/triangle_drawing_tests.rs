// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::graphics::image::RasterImage;
use j2me_vm::graphics::{Graphics, GraphicsState, Region};
use j2me_vm::surface::{Point, Surface};

fn p(x: i32, y: i32) -> Point {
    Point { x, y }
}

#[test]
fn fill_triangle_uses_current_color_and_includes_all_three_boundaries() {
    let mut target = Surface::new(5, 5, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_color(0x00ff00);
    let before = state.clone();
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .fill_triangle(p(0, 0), p(4, 0), p(0, 4));
    for y in 0..5 {
        for x in 0..5 {
            assert_eq!(
                target.pixels()[y * 5 + x],
                if x + y <= 4 { 0xff00_ff00 } else { 0xff00_0000 }
            );
        }
    }
    assert_eq!(state, before);
}

#[test]
fn triangle_coverage_contains_line_samples_and_is_vertex_order_independent() {
    let vertices = [p(0, 0), p(4, 1), p(0, 3)];
    let mut edges = Surface::new(5, 4, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&edges);
    state.set_color(0xffffff);
    let mut graphics = Graphics::bind(&mut edges, &mut state).unwrap();
    graphics.draw_line(vertices[0], vertices[1]);
    graphics.draw_line(vertices[1], vertices[2]);
    graphics.draw_line(vertices[2], vertices[0]);
    let mut reference = None;
    for order in [
        [0, 1, 2],
        [1, 2, 0],
        [2, 0, 1],
        [0, 2, 1],
        [2, 1, 0],
        [1, 0, 2],
    ] {
        let mut target = Surface::new(5, 4, 0xff00_0000).unwrap();
        let mut state = GraphicsState::new(&target);
        state.set_color(0xffffff);
        let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
        graphics.fill_triangle(vertices[order[0]], vertices[order[1]], vertices[order[2]]);
        // This rounded edge sample lies outside the geometric half-plane.
        assert_eq!(target.pixels()[1], 0xffff_ffff);
        assert_eq!(target.pixels()[19], 0xff00_0000);
        for (line, fill) in edges.pixels().iter().zip(target.pixels()) {
            if *line == 0xffff_ffff {
                assert_eq!(line, fill);
            }
        }
        if let Some(reference) = &reference {
            assert_eq!(&target, reference);
        } else {
            reference = Some(target);
        }
    }
}

#[test]
fn clipped_triangle_is_the_same_translated_raster_at_extreme_guest_coordinates() {
    for vertices in [
        [p(-3, -2), p(9, 4), p(2, 8)],
        [p(i32::MIN, i32::MIN), p(i32::MAX, i32::MIN), p(0, i32::MAX)],
    ] {
        let mut full = Surface::new(7, 6, 0xff00_0000).unwrap();
        let mut clipped = full.clone();
        for (target, clip) in [(&mut full, false), (&mut clipped, true)] {
            let mut state = GraphicsState::new(target);
            state.set_color(0xabcdef);
            state.translate(p(1, -1)).unwrap();
            if clip {
                state.set_clip(Region {
                    x: 1,
                    y: 2,
                    width: 3,
                    height: 3,
                });
            }
            Graphics::bind(target, &mut state).unwrap().fill_triangle(
                vertices[0],
                vertices[1],
                vertices[2],
            );
        }
        if vertices[0].x == i32::MIN {
            assert!(full.pixels().iter().all(|pixel| *pixel == 0xffab_cdef));
        }
        for y in 0..6 {
            for x in 0..7 {
                let expected = if (2..5).contains(&x) && (1..4).contains(&y) {
                    full.pixels()[y * 7 + x]
                } else {
                    0xff00_0000
                };
                assert_eq!(clipped.pixels()[y * 7 + x], expected);
            }
        }
    }
}

#[test]
fn degenerate_triangle_is_only_its_lines_with_one_composite_per_pixel() {
    for vertices in [
        [p(1, 1); 3],
        [p(0, 0), p(2, 2), p(4, 4)],
        [p(0, 2), p(4, 2), p(0, 2)],
    ] {
        let mut target = Surface::new(5, 5, 0xff00_00ff).unwrap();
        let mut state = GraphicsState::new(&target);
        state.set_argb_color(0x80ff_0000);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .fill_triangle(vertices[0], vertices[1], vertices[2]);
        for y in 0..5 {
            for x in 0..5 {
                let covered = if vertices[0] == vertices[2] {
                    if vertices[0] == vertices[1] {
                        x == 1 && y == 1
                    } else {
                        y == 2
                    }
                } else {
                    x == y
                };
                assert_eq!(
                    target.pixels()[y * 5 + x],
                    if covered { 0xff80_007f } else { 0xff00_00ff }
                );
            }
        }
    }
}

#[test]
fn nokia_triangle_argb_is_independent_of_current_color_and_never_double_blends() {
    for filled in [false, true] {
        let mut image = RasterImage::new_nokia_argb(5, 5, 0).unwrap();
        let mut state = GraphicsState::new(image.surface());
        state.set_argb_color(0x4000_ff00);
        let before = state.clone();
        let mut graphics = image.bind_graphics(&mut state).unwrap();
        if filled {
            graphics.fill_nokia_triangle(p(0, 0), p(4, 0), p(0, 4), 0x80ff_0000);
        } else {
            graphics.draw_nokia_triangle(p(0, 0), p(4, 0), p(0, 4), 0x80ff_0000);
        }
        // Zero alpha must preserve even transparent destination words exactly.
        graphics.fill_nokia_triangle(p(0, 0), p(4, 0), p(4, 4), 0x0000_ffff);
        for y in 0..5 {
            for x in 0..5 {
                let covered = if filled {
                    x + y <= 4
                } else {
                    x == 0 || y == 0 || x + y == 4
                };
                assert_eq!(
                    image.surface().pixels()[y * 5 + x],
                    if covered { 0x80ff_0000 } else { 0 }
                );
            }
        }
        assert_eq!(state, before);
    }
}
