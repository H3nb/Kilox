// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::graphics::{read_rgb, Region, RgbLayout};
use j2me_vm::presentation::Presentation;
use j2me_vm::surface::{Point, Surface, SurfaceError};

#[test]
fn presentation_samples_the_actual_render_raster_without_changing_logical_readback() {
    let logical = Surface::from_pixels(2, 1, Box::new([0xff00_0001, 0xff00_0002])).unwrap();
    // A renderer may produce detail that is absent from the logical image.
    let render = Surface::from_pixels(3, 2, Box::new([1, 2, 3, 4, 5, 6])).unwrap();
    let presentation = Presentation::new((2, 1), (3, 2), (5, 3)).unwrap();
    let output = presentation.present(&render).unwrap();
    assert_eq!(
        output.pixels(),
        &[1, 1, 2, 2, 3, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6]
    );
    let mut readback = [0; 2];
    read_rgb(
        &logical,
        &mut readback,
        RgbLayout {
            offset: 0,
            scanlength: 2,
        },
        Region {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
        },
    )
    .unwrap();
    assert_eq!(readback, [0xff00_0001, 0xff00_0002]);
    assert_eq!(render.pixels(), &[1, 2, 3, 4, 5, 6]);
}

#[test]
fn input_mapping_depends_on_logical_and_output_sizes_and_rejects_outside_points() {
    for render in [(2, 1), (3, 2), (1024, 1024)] {
        let presentation = Presentation::new((2, 1), render, (5, 3)).unwrap();
        let x: Vec<i32> = (0..5)
            .map(|x| presentation.map_input(Point { x, y: 2 }).unwrap().x)
            .collect();
        assert_eq!(x, [0, 0, 0, 1, 1]);
        assert_eq!(
            presentation.map_input(Point { x: 4, y: 2 }),
            Some(Point { x: 1, y: 0 })
        );
        for point in [
            Point { x: -1, y: 0 },
            Point { x: 5, y: 0 },
            Point { x: 0, y: 3 },
            Point {
                x: i32::MAX,
                y: i32::MIN,
            },
        ] {
            assert_eq!(presentation.map_input(point), None);
        }
    }
}

#[test]
fn dimensions_are_bounded_and_frames_must_match_the_render_target() {
    assert_eq!(
        Presentation::new((0, 1), (1, 1), (1, 1)),
        Err(SurfaceError::InvalidDimensions)
    );
    assert_eq!(
        Presentation::new((1, 1), (1, 1), (u32::MAX, u32::MAX)),
        Err(SurfaceError::InvalidDimensions)
    );
    let presentation = Presentation::new((1, 1), (2, 2), (1, 1)).unwrap();
    assert_eq!(
        presentation.present(&Surface::new(1, 1, 0).unwrap()),
        Err(SurfaceError::InvalidDimensions)
    );
    let render = Surface::from_pixels(2, 2, Box::new([1, 2, 3, 4])).unwrap();
    assert_eq!(presentation.present(&render).unwrap().pixels(), &[1]);
}
