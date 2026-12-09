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
