// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::surface::Point;

#[test]
fn mutable_image_tracks_version_bumps_without_breaking_pixel_equality() {
    let mut img = RasterImage::new_mutable(4, 4).unwrap();
    assert_eq!(img.version(), 0);
    let mut state = GraphicsState::new(img.surface());
    state.set_color(0x112233);
    img.bind_graphics(&mut state)
        .unwrap()
        .fill_rect(region(2, 2));
    assert_eq!(img.version(), 1);
    let snapshot = RasterImage::from_surface(img.surface().clone(), true);
    assert_eq!(snapshot.version(), 0);
    assert_eq!(img, snapshot);
}

fn region(width: i32, height: i32) -> Region {
    Region {
        x: 0,
        y: 0,
        width,
        height,
    }
}

#[test]
fn signed_rgb_preserves_argb_bits_and_matches_unsigned_readback() {
    let words = [i32::MIN, -1, 0x0012_3456, 0x7f01_0203, i32::MAX];
    let unsigned = words.map(|word| word as u32);
    let signed = RasterImage::from_rgb_int(2, 2, &words, true).unwrap();
    assert_eq!(
        signed,
        RasterImage::from_rgb(2, 2, &unsigned, true).unwrap()
    );
    let mut actual = [-91; 6];
    let mut expected = [(-91i32) as u32; 6];
    let layout = RgbLayout {
        offset: 3,
        scanlength: -2,
    };
    signed
        .read_rgb_int(&mut actual, layout, region(2, 2))
        .unwrap();
    signed
        .read_rgb(&mut expected, layout, region(2, 2))
        .unwrap();
    assert_eq!(actual, [-91, words[2], words[3], words[0], words[1], -91]);
    assert_eq!(actual.map(|word| word as u32), expected);
    let opaque = RasterImage::from_rgb_int(2, 2, &words, false).unwrap();
    assert_eq!(
        opaque.surface().pixels(),
        &[0xff00_0000, 0xffff_ffff, 0xff12_3456, 0xff01_0203]
    );
    assert_eq!(
        RasterImage::from_rgb_int(2, 3, &words, true),
        Err(SurfaceError::InvalidPixelCount)
    );
}

#[test]
fn signed_readback_validates_all_rows_and_empty_regions_before_writing() {
    let image = RasterImage::from_rgb_int(2, 2, &[1, 2, 3, 4], true).unwrap();
    let mut output = [-17; 3];
    for (layout, area, error) in [
        (
            RgbLayout {
                offset: 0,
                scanlength: 2,
            },
            region(2, 2),
            GraphicsError::ArrayBounds,
        ),
        (
            RgbLayout {
                offset: 0,
                scanlength: -2,
            },
            region(2, 2),
            GraphicsError::ArrayBounds,
        ),
        (
            RgbLayout {
                offset: 0,
                scanlength: i32::MIN,
            },
            region(2, 2),
            GraphicsError::ArrayBounds,
        ),
        (
            RgbLayout {
                offset: 0,
                scanlength: 0,
            },
            region(2, 0),
            GraphicsError::InvalidScanlength,
        ),
        (
            RgbLayout {
                offset: 0,
                scanlength: 3,
            },
            region(3, 1),
            GraphicsError::InvalidRegion,
        ),
    ] {
        assert_eq!(image.read_rgb_int(&mut output, layout, area), Err(error));
        assert_eq!(output, [-17; 3]);
    }
    image
        .read_rgb_int(
            &mut [],
            RgbLayout {
                offset: i32::MIN,
                scanlength: 2,
            },
            region(2, 0),
        )
        .unwrap();
    image
        .read_rgb_int(
            &mut [],
            RgbLayout {
                offset: i32::MIN,
                scanlength: 0,
            },
            region(0, 2),
        )
        .unwrap();
}

#[test]
fn adopted_surface_and_image_clones_keep_independent_pixels_and_mutability() {
    let surface = Surface::new(2, 1, 0x0012_3456).unwrap();
    let original_surface = surface.clone();
    let mut image = RasterImage::from_surface(surface, true);
    let original_image = image.clone();
    let mut state = GraphicsState::new(image.surface());
    state.set_color(0x00ff_0000);
    image.bind_graphics(&mut state).unwrap().fill_rect(Region {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    });
    assert_eq!(image.surface().pixels(), &[0xffff_0000, 0x0012_3456]);
    assert!(original_image.is_mutable());
    assert_eq!(original_image.surface().pixels(), &[0x0012_3456; 2]);
    assert_eq!(original_surface.pixels(), &[0x0012_3456; 2]);
    let immutable = RasterImage::from_surface(original_surface, false);
    let mut cloned = immutable.clone();
    assert!(!cloned.is_mutable());
    assert!(matches!(
        cloned.bind_graphics(&mut state),
        Err(GraphicsError::ImmutableImage)
    ));
    assert_eq!(cloned, immutable);
    assert_eq!(state.translation(), Point { x: 0, y: 0 });
}
