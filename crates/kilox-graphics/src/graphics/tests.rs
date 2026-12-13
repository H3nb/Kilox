// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn full_clip() -> Rect {
    Rect {
        origin: Point { x: 0, y: 0 },
        width: 3,
        height: 2,
    }
}

#[test]
fn drawing_parts_reconstruct_translated_clips_and_preserve_all_argb_bits() {
    let target = Surface::new(3, 2, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 1, y: -1 }).unwrap();
    state.set_clip(Region {
        x: 0,
        y: 0,
        width: 2,
        height: 4,
    });
    assert_eq!(state.target_dimensions(), (3, 2));
    assert_eq!(
        state.physical_clip(),
        Rect {
            origin: Point { x: 1, y: 0 },
            width: 2,
            height: 2
        }
    );
    for argb in [0, 0x8012_3456, u32::MAX] {
        state.set_argb_color(argb);
        let restored = GraphicsState::from_parts(
            state.target_dimensions(),
            state.translation(),
            state.physical_clip(),
            argb,
        )
        .unwrap();
        assert_eq!(restored, state);
        assert_eq!(restored.color(), argb & 0x00ff_ffff);
        assert_eq!(restored.alpha(), (argb >> 24) as u8);
    }
    for clip in [
        Rect {
            origin: Point { x: 3, y: 2 },
            width: 0,
            height: 0,
        },
        Rect {
            origin: Point { x: 3, y: 0 },
            width: 0,
            height: 2,
        },
    ] {
        let mut restored = GraphicsState::from_parts(
            (3, 2),
            Point {
                x: i32::MAX,
                y: i32::MAX,
            },
            clip,
            0,
        )
        .unwrap();
        assert_eq!(restored.physical_clip(), clip);
        restored.set_clip(restored.clip());
        assert_eq!(restored.physical_clip(), clip);
    }
}

#[test]
fn restored_translation_uses_the_same_boundaries_as_translate() {
    let target = Surface::new(3, 2, 0).unwrap();
    for translation in [
        Point { x: 0, y: 0 },
        Point {
            x: i32::MAX,
            y: i32::MAX,
        },
        Point {
            x: 3 - i32::MAX,
            y: 2 - i32::MAX,
        },
    ] {
        let mut live = GraphicsState::new(&target);
        live.translate(translation).unwrap();
        let restored =
            GraphicsState::from_parts((3, 2), translation, full_clip(), 0xff00_0000).unwrap();
        assert_eq!(restored, live);
    }
    for translation in [
        Point {
            x: 2 - i32::MAX,
            y: 0,
        },
        Point {
            x: 0,
            y: 1 - i32::MAX,
        },
    ] {
        let mut live = GraphicsState::new(&target);
        assert_eq!(
            live.translate(translation),
            Err(GraphicsError::TranslationLimit)
        );
        assert_eq!(
            GraphicsState::from_parts((3, 2), translation, full_clip(), 0),
            Err(GraphicsError::TranslationLimit)
        );
    }
}

#[test]
fn drawing_parts_reject_invalid_dimensions_and_noncanonical_physical_clips() {
    let translation = Point { x: 0, y: 0 };
    for dimensions in [(0, 2), (u32::MAX, u32::MAX), (1, 1_048_577)] {
        assert_eq!(
            GraphicsState::from_parts(dimensions, translation, full_clip(), 0),
            Err(GraphicsError::InvalidDimensions)
        );
    }
    for clip in [
        Rect {
            origin: Point { x: -1, y: 0 },
            width: 0,
            height: 0,
        },
        Rect {
            origin: Point { x: 0, y: -1 },
            width: 0,
            height: 0,
        },
        Rect {
            origin: Point { x: 4, y: 0 },
            width: 0,
            height: 0,
        },
        Rect {
            origin: Point { x: 3, y: 0 },
            width: 1,
            height: 0,
        },
        Rect {
            origin: Point { x: 0, y: 2 },
            width: 0,
            height: 1,
        },
        Rect {
            origin: Point {
                x: i32::MAX,
                y: i32::MAX,
            },
            width: u32::MAX,
            height: u32::MAX,
        },
    ] {
        assert_eq!(
            GraphicsState::from_parts((3, 2), translation, clip, 0),
            Err(GraphicsError::InvalidClip)
        );
    }
    let maximum = GraphicsState::from_parts(
        (1, 1_048_576),
        translation,
        Rect {
            origin: translation,
            width: 1,
            height: 1_048_576,
        },
        0,
    )
    .unwrap();
    assert_eq!(maximum.target_dimensions(), (1, 1_048_576));
}

#[test]
fn source_over_opaque_fast_path_matches_general_formula_bit_for_bit() {
    fn general_opaque(src_ch: u32, dst_ch: u32, alpha: u32) -> u32 {
        let dst_weight = 255 * (255 - alpha);
        let alpha_num = alpha * 255 + dst_weight;
        (src_ch * alpha * 255 + dst_ch * dst_weight + alpha_num / 2) / alpha_num
    }

    // Verify across the entire 0..=65025 weighted-sum range and representative triples.
    for sum in 0..=65_025u32 {
        let t = sum + 128;
        let fast = (t + (t >> 8)) >> 8;
        let exact = (sum * 255 + 32_512) / 65_025;
        assert_eq!(fast, exact, "mismatch at weighted sum {sum}");
    }
    for alpha in [1u32, 2, 127, 128, 253, 254] {
        for src_ch in [0u32, 1, 63, 127, 128, 192, 254, 255] {
            for dst_ch in [0u32, 1, 63, 127, 128, 192, 254, 255] {
                let src = (alpha << 24) | (src_ch << 16) | (src_ch << 8) | src_ch;
                let dst = 0xff00_0000 | (dst_ch << 16) | (dst_ch << 8) | dst_ch;
                let actual = source_over(src, dst);
                let expected_ch = general_opaque(src_ch, dst_ch, alpha);
                let expected = 0xff00_0000 | (expected_ch << 16) | (expected_ch << 8) | expected_ch;
                assert_eq!(actual, expected);
            }
        }
    }
}

#[test]
fn swar_source_over_matches_reference_for_all_alphas_and_independent_channels() {
    fn ref_channel(src_ch: u32, dst_ch: u32, alpha: u32) -> u32 {
        let dst_weight = 255 * (255 - alpha);
        let alpha_num = alpha * 255 + dst_weight;
        (src_ch * alpha * 255 + dst_ch * dst_weight + alpha_num / 2) / alpha_num
    }

    let boundary = [0u32, 1, 127, 128, 254, 255];
    for alpha in 0..=255u32 {
        for &sr in &boundary {
            for &dr in &boundary {
                // Use distinct R, G, B channels so any cross-lane carry between R and B fails immediately.
                let sg = 255 - sr;
                let sb = (sr.wrapping_mul(37) ^ 0x55) & 255;
                let dg = 255 - dr;
                let db = (dr.wrapping_mul(53) ^ 0xaa) & 255;
                let src = (alpha << 24) | (sr << 16) | (sg << 8) | sb;
                let dst = 0xff00_0000 | (dr << 16) | (dg << 8) | db;
                let er = ref_channel(sr, dr, alpha);
                let eg = ref_channel(sg, dg, alpha);
                let eb = ref_channel(sb, db, alpha);
                let expected = 0xff00_0000 | (er << 16) | (eg << 8) | eb;
                assert_eq!(
                    blit::source_over_opaque_swar(src, dst, alpha),
                    expected,
                    "SWAR mismatch for alpha={alpha} src={src:#010x} dst={dst:#010x}"
                );
                assert_eq!(
                    source_over(src, dst),
                    expected,
                    "source_over mismatch for alpha={alpha} src={src:#010x} dst={dst:#010x}"
                );
            }
        }
    }
}

#[test]
fn nokia_transparent_mutable_binary_alpha_degrades_to_translucent_on_draw() {
    use crate::surface::SurfaceAlpha;

    // Nokia DirectUtils.createImage(w, h, 0x0000_0000) starts as BinaryAlpha.
    let mut mutable = Surface::new(4, 4, 0x0000_0000).unwrap();
    assert_eq!(mutable.alpha_class(), SurfaceAlpha::BinaryAlpha);

    // Drawing a semi-transparent color onto the mutable target must degrade it to Translucent.
    let mut state = GraphicsState::new(&mutable);
    state.set_argb_color(0x8020_80e0);
    {
        let mut g = Graphics::bind_image(&mut mutable, &mut state).unwrap();
        g.fill_rect(Region {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        });
    }
    assert_eq!(mutable.alpha_class(), SurfaceAlpha::Translucent);
    assert_eq!(mutable.pixels()[5], 0x8020_80e0);

    // Blitting that mutable image onto an opaque screen must blend fractional alpha accurately.
    let mut screen = Surface::new(4, 4, 0xff10_2030).unwrap();
    let mut screen_state = GraphicsState::new(&screen);
    {
        let mut g = Graphics::bind(&mut screen, &mut screen_state).unwrap();
        g.draw_image(&mutable, Point { x: 0, y: 0 }, ImageAnchor::TOP_LEFT)
            .unwrap();
    }
    let expected_blended = source_over(0x8020_80e0, 0xff10_2030);
    assert_eq!(screen.pixels()[0], 0xff10_2030);
    assert_eq!(screen.pixels()[5], expected_blended);
    assert_eq!(screen.pixels()[2 * 4 + 2], expected_blended);
}

#[test]
fn draw_region_all_transforms_match_reference_across_all_alpha_classes() {
    use crate::surface::SurfaceAlpha;

    fn reference_draw_region(
        target: &mut Surface,
        image: &Surface,
        region: Region,
        transform: ImageTransform,
        dest: Point,
        clip: Rect,
    ) {
        let (tw, th) = match transform {
            ImageTransform::None
            | ImageTransform::Mirror
            | ImageTransform::Rot180
            | ImageTransform::MirrorRot180 => (region.width as u32, region.height as u32),
            ImageTransform::Rot90
            | ImageTransform::Rot270
            | ImageTransform::MirrorRot90
            | ImageTransform::MirrorRot270 => (region.height as u32, region.width as u32),
        };
        let src_stride = image.dimensions().0 as usize;
        let dst_stride = target.dimensions().0 as usize;
        let src_pixels = image.pixels();
        let dst_pixels = target.pixels_mut();
        for ty in 0..th {
            let dy = dest.y + ty as i32;
            if dy < clip.origin.y || dy >= clip.origin.y + clip.height as i32 {
                continue;
            }
            for tx in 0..tw {
                let dx = dest.x + tx as i32;
                if dx < clip.origin.x || dx >= clip.origin.x + clip.width as i32 {
                    continue;
                }
                let (sx, sy) =
                    transform.source_pixel(tx, ty, region.width as u32, region.height as u32);
                let src = src_pixels[(region.y as usize + sy as usize) * src_stride
                    + region.x as usize
                    + sx as usize];
                let dst_idx = dy as usize * dst_stride + dx as usize;
                dst_pixels[dst_idx] = source_over(src, dst_pixels[dst_idx]);
            }
        }
    }

    // Build 7x5 source images with distinct pixels for Opaque, BinaryAlpha, and Translucent.
    let make_source = |kind: SurfaceAlpha| {
        let mut pixels = Vec::with_capacity(7 * 5);
        for i in 0..(7 * 5) {
            let r = ((i * 31 + 17) & 255) as u32;
            let g = ((i * 53 + 7) & 255) as u32;
            let b = ((i * 97 + 3) & 255) as u32;
            let a = match kind {
                SurfaceAlpha::Opaque => 255,
                SurfaceAlpha::BinaryAlpha => {
                    if i % 3 == 0 {
                        0
                    } else {
                        255
                    }
                }
                _ => match i % 4 {
                    0 => 0,
                    1 => 255,
                    2 => 64,
                    _ => 191,
                },
            };
            pixels.push((a << 24) | (r << 16) | (g << 8) | b);
        }
        let s = Surface::from_pixels(7, 5, pixels.into_boxed_slice()).unwrap();
        assert_eq!(s.alpha_class(), kind);
        s
    };

    let transforms = [
        ImageTransform::None,
        ImageTransform::Mirror,
        ImageTransform::Rot180,
        ImageTransform::MirrorRot180,
        ImageTransform::Rot90,
        ImageTransform::Rot270,
        ImageTransform::MirrorRot90,
        ImageTransform::MirrorRot270,
    ];
    let region = Region {
        x: 1,
        y: 1,
        width: 5,
        height: 3,
    };
    let clip = Rect {
        origin: Point { x: 1, y: 1 },
        width: 6,
        height: 5,
    };
    let dest = Point { x: 0, y: 0 };

    for kind in [
        SurfaceAlpha::Opaque,
        SurfaceAlpha::BinaryAlpha,
        SurfaceAlpha::Translucent,
    ] {
        let src = make_source(kind);
        for target_bg in [0xff24_486c, 0x8024_486c] {
            for transform in transforms {
                let mut actual = Surface::new(8, 7, target_bg).unwrap();
                let mut expected = actual.clone();
                let mut state = GraphicsState::new(&actual);
                state.set_clip(Region {
                    x: clip.origin.x,
                    y: clip.origin.y,
                    width: clip.width as i32,
                    height: clip.height as i32,
                });
                {
                    let mut g = Graphics::bind_image(&mut actual, &mut state).unwrap();
                    g.draw_region(&src, region, transform, dest, ImageAnchor::TOP_LEFT)
                        .unwrap();
                }
                reference_draw_region(&mut expected, &src, region, transform, dest, clip);
                assert_eq!(
                    actual.pixels(),
                    expected.pixels(),
                    "mismatch for kind={kind:?} target_bg={target_bg:#010x} transform={transform:?}"
                );
            }
        }
    }
}
