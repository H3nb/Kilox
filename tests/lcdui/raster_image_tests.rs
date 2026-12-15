// SPDX-License-Identifier: GPL-3.0-only
use kilox::graphics::image::RasterImage;
use kilox::graphics::nokia::{IntPixelFormat, Manipulation};
use kilox::graphics::{GraphicsError, GraphicsState, ImageAnchor, Region, RgbLayout};
use kilox::surface::{Point, SurfaceError};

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
fn image_factories_enforce_mutability_and_copy_the_required_source_prefix() {
    let mutable = RasterImage::new_mutable(2, 1).unwrap();
    assert!(mutable.is_mutable());
    assert_eq!(mutable.surface().pixels(), &[0xffff_ffff; 2]);
    let mut data = [0x0012_3456, 0x8011_2233, 99];
    let mut image = RasterImage::from_rgb(2, 1, &data, true).unwrap();
    data[0] = 0;
    assert!(!image.is_mutable());
    assert_eq!(image.surface().pixels(), &[0x0012_3456, 0x8011_2233]);
    let mut state = GraphicsState::new(image.surface());
    let before = state.clone();
    assert!(matches!(
        image.bind_graphics(&mut state),
        Err(GraphicsError::ImmutableImage)
    ));
    assert_eq!(state, before);
    let opaque = RasterImage::from_rgb(2, 1, &data, false).unwrap();
    assert_eq!(opaque.surface().pixels(), &[0xff00_0000, 0xff11_2233]);
    assert_eq!(
        RasterImage::from_rgb(2, 2, &data, true),
        Err(SurfaceError::InvalidPixelCount)
    );
    assert_eq!(
        RasterImage::from_rgb(0, 1, &data, true),
        Err(SurfaceError::InvalidDimensions)
    );
}

#[test]
fn image_snapshot_is_independent_and_drawing_state_survives_rebinding() {
    let mut image = RasterImage::new_mutable(3, 2).unwrap();
    let mut state = GraphicsState::new(image.surface());
    state.set_color(0x00ff_0000);
    state.translate(Point { x: 1, y: 0 }).unwrap();
    state.set_clip(area(0, 0, 1, 2));
    image
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(area(-1, 0, 3, 1));
    let mut snapshot = image.immutable_copy().unwrap();
    image
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(area(0, 1, 1, 1));
    assert_eq!(
        snapshot.surface().pixels(),
        &[
            0xffff_ffff,
            0xffff_0000,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff
        ]
    );
    assert_eq!(
        image.surface().pixels(),
        &[
            0xffff_ffff,
            0xffff_0000,
            0xffff_ffff,
            0xffff_ffff,
            0xffff_0000,
            0xffff_ffff
        ]
    );
    let mut fresh = GraphicsState::new(image.surface());
    assert_eq!(fresh.color(), 0);
    assert_eq!(fresh.translation(), Point { x: 0, y: 0 });
    assert_eq!(fresh.clip(), area(0, 0, 3, 2));
    assert!(matches!(
        snapshot.bind_graphics(&mut fresh),
        Err(GraphicsError::ImmutableImage)
    ));
    let other = RasterImage::new_mutable(1, 1).unwrap();
    let mut wrong = GraphicsState::new(other.surface());
    assert!(matches!(
        image.bind_graphics(&mut wrong),
        Err(GraphicsError::TargetMismatch)
    ));
}

#[test]
fn nokia_argb_targets_preserve_alpha_through_fill_raw_draw_and_image_composition() {
    let mut image = RasterImage::new_nokia_argb(2, 1, 0x0012_3456).unwrap();
    let mut state = GraphicsState::new(image.surface());
    let mut graphics = image.bind_graphics(&mut state).unwrap();
    graphics.state_mut().set_argb_color(0x00ff_ffff);
    graphics.fill_rect(area(0, 0, 2, 1));
    assert_eq!(image.surface().pixels(), &[0x0012_3456; 2]);
    let mut graphics = image.bind_graphics(&mut state).unwrap();
    graphics.state_mut().set_argb_color(0x80ff_0000);
    graphics.fill_rect(area(0, 0, 1, 1));
    graphics
        .draw_rgb(&[0x8000_00ff], layout(0, 1), area(0, 0, 1, 1), true)
        .unwrap();
    graphics
        .draw_nokia_pixels(
            &[0x8000_ff00],
            layout(0, 1),
            area(1, 0, 1, 1),
            Manipulation::try_from(0).unwrap(),
            IntPixelFormat::Argb8888,
            true,
        )
        .unwrap();
    let source = RasterImage::from_rgb(1, 1, &[0x8000_00ff], true).unwrap();
    graphics
        .draw_image(
            source.surface(),
            Point { x: 1, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    let mut nokia_readback = [0; 2];
    graphics
        .read_nokia_pixels(
            &mut nokia_readback,
            layout(0, 2),
            area(0, 0, 2, 1),
            IntPixelFormat::Argb8888,
        )
        .unwrap();
    assert_eq!(nokia_readback, [0xc055_00aa, 0xc000_55aa]);
    let mut readback = [0; 2];
    image
        .read_rgb(&mut readback, layout(0, 2), area(0, 0, 2, 1))
        .unwrap();
    assert_eq!(readback, nokia_readback);

    let mut opaque = RasterImage::new_mutable(1, 1).unwrap();
    let mut opaque_state = GraphicsState::new(opaque.surface());
    opaque
        .bind_graphics(&mut opaque_state)
        .unwrap()
        .draw_image(
            source.surface(),
            Point { x: 0, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(opaque.surface().pixels(), &[0xff7f_7fff]);
}

#[test]
fn copy_area_preserves_nokia_transparent_and_translucent_pixels_with_overlap() {
    let mut image = RasterImage::new_nokia_argb(3, 2, 0x0012_3456).unwrap();
    let mut state = GraphicsState::new(image.surface());
    state.set_color(0x0000_ff00);
    image
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(area(0, 0, 1, 1));
    state.set_argb_color(0x80ff_0000);
    image
        .bind_graphics(&mut state)
        .unwrap()
        .fill_rect(area(1, 0, 1, 1));

    // Copying a region containing opaque, translucent, and fully transparent pixels
    // must preserve exact ARGB values (including alpha) and handle overlapping bounds.
    image
        .bind_graphics(&mut state)
        .unwrap()
        .copy_image_area(
            area(0, 0, 2, 1),
            Point { x: 1, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(
        &image.surface().pixels()[..3],
        &[0xff00_ff00, 0xff00_ff00, 0x80ff_0000]
    );

    // Copying transparent pixels overwrites opaque destination pixels with exact alpha=0.
    image
        .bind_graphics(&mut state)
        .unwrap()
        .copy_image_area(
            area(2, 1, 1, 1),
            Point { x: 0, y: 0 },
            ImageAnchor::TOP_LEFT,
        )
        .unwrap();
    assert_eq!(image.surface().pixels()[0], 0x0012_3456);

    // Out-of-bounds source remains atomic and leaves pixels/state unchanged.
    let before = state.clone();
    let before_pixels = image.surface().pixels().to_vec();
    assert_eq!(
        image.bind_graphics(&mut state).unwrap().copy_image_area(
            area(2, 0, 2, 1),
            Point { x: 0, y: 0 },
            ImageAnchor::TOP_LEFT,
        ),
        Err(GraphicsError::InvalidRegion)
    );
    assert_eq!(state, before);
    assert_eq!(image.surface().pixels(), before_pixels.as_slice());
}
