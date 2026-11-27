// SPDX-License-Identifier: GPL-3.0-only
use kilox::graphics::{
    read_rgb, Graphics, GraphicsError, GraphicsState, Region, RgbLayout, StrokeStyle,
};
use kilox::surface::{Point, Surface};

fn region(x: i32, y: i32, width: i32, height: i32) -> Region {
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
fn translated_clips_remain_fixed_and_can_be_queried_and_reapplied() {
    let mut surface = Surface::new(5, 4, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&surface);
    assert_eq!(state.color(), 0);
    state.set_clip(region(1, 1, 3, 2));
    state.translate(Point { x: 2, y: -1 }).unwrap();
    assert_eq!(state.clip(), region(-1, 2, 3, 2));
    let clip = state.clip();
    state.set_clip(clip);
    state.set_color(0x12ab_cdef);
    assert_eq!(state.color(), 0x00ab_cdef);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics.fill_rect(region(-2, 0, 5, 5));
    graphics.state_mut().clip_rect(region(0, 2, 1, 1));
    graphics.state_mut().set_color(0xff00_0000);
    graphics.fill_rect(region(i32::MIN, i32::MIN, i32::MAX, i32::MAX));
    graphics.fill_rect(region(-2, 0, 5, 5));
    assert_eq!(
        surface.pixels(),
        &[
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffab_cdef,
            0xff00_0000,
            0xffab_cdef,
            0xffff_ffff,
            0xffff_ffff,
            0xffab_cdef,
            0xffab_cdef,
            0xffab_cdef,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
        ]
    );
}

#[test]
fn empty_extents_do_not_draw_or_reopen_an_empty_clip() {
    let mut surface = Surface::new(3, 2, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics.fill_rect(region(0, 0, -1, 2));
    graphics.fill_rect(region(0, 0, 3, 0));
    graphics.state_mut().set_clip(region(-10, -10, 1, 1));
    graphics.state_mut().clip_rect(region(0, 0, 3, 2));
    graphics.fill_rect(region(0, 0, 3, 2));
    assert_eq!(surface.pixels(), &[0xffff_ffff; 6]);
}

#[test]
fn dotted_outlines_skip_solid_samples_and_keep_their_phase_through_clipping() {
    for draw in [
        |g: &mut Graphics<'_>| g.draw_rect(region(1, 1, 7, 6)),
        |g: &mut Graphics<'_>| g.draw_arc(region(1, 1, 7, 6), 30, 260),
        |g: &mut Graphics<'_>| g.draw_round_rect(region(1, 1, 7, 6), 5, 5),
    ] {
        let raster = |style, clip| {
            let mut surface = Surface::new(10, 9, 0xffff_ffff).unwrap();
            let mut state = GraphicsState::new(&surface);
            state.set_stroke_style(style);
            state.set_clip(clip);
            draw(&mut Graphics::bind(&mut surface, &mut state).unwrap());
            surface
        };
        let solid = raster(StrokeStyle::Solid, region(0, 0, 10, 9));
        let dotted = raster(StrokeStyle::Dotted, region(0, 0, 10, 9));
        let clipped = raster(StrokeStyle::Dotted, region(4, 0, 6, 9));
        assert_ne!(solid.pixels(), dotted.pixels());
        assert!(clipped.pixels().contains(&0xff00_0000));
        for (index, (&solid, &dotted)) in solid.pixels().iter().zip(dotted.pixels()).enumerate() {
            assert!(dotted == solid || dotted == 0xffff_ffff);
            let expected = if index % 10 >= 4 { dotted } else { 0xffff_ffff };
            assert_eq!(clipped.pixels()[index], expected);
        }
    }
}

#[test]
fn source_over_handles_transparency_and_negative_scanlength_under_translation() {
    let mut surface = Surface::new(4, 2, 0xff00_00ff).unwrap();
    let mut state = GraphicsState::new(&surface);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    state.set_clip(region(0, 0, 2, 2));
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics
        .draw_rgb(
            &[0xffff_0000, 0x8000_ff00, 0, 0x80ff_0000, 0xffff_ffff, 0],
            layout(3, -3),
            region(0, 0, 3, 2),
            true,
        )
        .unwrap();
    assert_eq!(
        surface.pixels(),
        &[
            0xff00_00ff,
            0xff80_007f,
            0xffff_ffff,
            0xff00_00ff,
            0xff00_00ff,
            0xffff_0000,
            0xff00_807f,
            0xff00_00ff,
        ]
    );
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics
        .draw_rgb(&[0x0012_3456], layout(0, 0), region(0, 0, 1, 2), true)
        .unwrap();
    graphics
        .draw_rgb(&[0x0012_3456], layout(0, 0), region(1, 0, 1, 2), false)
        .unwrap();
    assert_eq!(
        surface.pixels(),
        &[
            0xff00_00ff,
            0xff80_007f,
            0xff12_3456,
            0xff00_00ff,
            0xff00_00ff,
            0xffff_0000,
            0xff12_3456,
            0xff00_00ff,
        ]
    );
}

#[test]
fn clipped_source_pairs_are_not_shifted_and_invalid_arrays_are_atomic() {
    let mut surface = Surface::new(2, 2, 0xff00_0000).unwrap();
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    graphics
        .draw_rgb(
            &[1, 2, 3, 4, 5, 6],
            layout(0, 3),
            region(-1, 0, 3, 2),
            false,
        )
        .unwrap();
    assert_eq!(
        surface.pixels(),
        &[0xff00_0002, 0xff00_0003, 0xff00_0005, 0xff00_0006]
    );
    let original = surface.pixels().to_vec();
    let mut graphics = Graphics::bind(&mut surface, &mut state).unwrap();
    for (data_layout, area) in [
        (layout(0, 3), region(0, 0, 2, 2)),
        (layout(0, -1), region(0, 0, 1, 2)),
        (
            layout(i32::MAX, i32::MIN),
            region(i32::MAX, 0, i32::MAX, i32::MAX),
        ),
    ] {
        assert_eq!(
            graphics.draw_rgb(&[7, 8, 9], data_layout, area, false),
            Err(GraphicsError::ArrayBounds)
        );
    }
    assert_eq!(surface.pixels(), original);
}

#[test]
fn readback_preserves_logical_words_and_rejects_entire_invalid_layout_before_writing() {
    let image = Surface::from_pixels(3, 2, Box::new([1, 2, 3, 4, 5, 6])).unwrap();
    let mut data = [99; 7];
    read_rgb(&image, &mut data, layout(4, -3), region(1, 0, 2, 2)).unwrap();
    assert_eq!(data, [99, 5, 6, 99, 2, 3, 99]);
    for (data_layout, area, error) in [
        (
            layout(6, -3),
            region(0, 0, 2, 2),
            GraphicsError::ArrayBounds,
        ),
        (
            layout(0, i32::MIN),
            region(0, 0, 2, 2),
            GraphicsError::ArrayBounds,
        ),
        (
            layout(0, 1),
            region(0, 0, 2, 2),
            GraphicsError::InvalidScanlength,
        ),
        (
            layout(0, 0),
            region(0, 0, 2, 0),
            GraphicsError::InvalidScanlength,
        ),
        (
            layout(0, 3),
            region(2, 0, 2, 1),
            GraphicsError::InvalidRegion,
        ),
        (
            layout(0, 3),
            region(-1, 0, 0, 0),
            GraphicsError::InvalidRegion,
        ),
    ] {
        let before = data;
        assert_eq!(read_rgb(&image, &mut data, data_layout, area), Err(error));
        assert_eq!(data, before);
    }
    read_rgb(&image, &mut [], layout(i32::MIN, 0), region(0, 0, 0, 2)).unwrap();
    read_rgb(&image, &mut [], layout(i32::MIN, 2), region(0, 0, 2, 0)).unwrap();
}

#[test]
fn target_and_coordinate_failures_preserve_pixels_and_state() {
    let mut target = Surface::new(2, 2, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: i32::MAX, y: 0 }).unwrap();
    let before = state.clone();
    assert_eq!(
        state.translate(Point { x: 1, y: 1 }),
        Err(GraphicsError::TranslationLimit)
    );
    assert_eq!(state, before);
    assert_eq!(
        state.translate(Point { x: 0, y: i32::MIN }),
        Err(GraphicsError::TranslationLimit)
    );
    assert_eq!(state, before);
    let clip = state.clip();
    state.set_clip(clip);
    assert_eq!(state, before);
    let mut other = Surface::new(1, 1, 0xffff_ffff).unwrap();
    assert!(matches!(
        Graphics::bind(&mut other, &mut state),
        Err(GraphicsError::TargetMismatch)
    ));
    target.fill(
        kilox::surface::Rect {
            origin: Point { x: 0, y: 0 },
            width: 1,
            height: 1,
        },
        0,
    );
    assert!(matches!(
        Graphics::bind(&mut target, &mut state),
        Err(GraphicsError::NonOpaqueTarget)
    ));
    assert_eq!(target.pixels(), &[0, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff]);
    assert_eq!(state, before);
}
