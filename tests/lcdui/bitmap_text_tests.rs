// SPDX-License-Identifier: GPL-3.0-only
use kilox::graphics::image::RasterImage;
use kilox::graphics::text::{BitmapFont, TextError, MAX_TEXT_UNITS};
use kilox::graphics::{Graphics, GraphicsState, Region};
use kilox::surface::{Point, Surface};

fn render(units: &[u16], point: Point, anchor: i32) -> Surface {
    render_with(BitmapFont::unifont(), units, point, anchor)
}

fn render_with(font: BitmapFont, units: &[u16], point: Point, anchor: i32) -> Surface {
    let mut target = Surface::new(64, 48, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&target);
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_text(font, units, point, anchor)
        .unwrap();
    target
}

#[test]
fn bundled_sizes_use_proportional_and_mono_fira_advances_and_share_them_with_drawing() {
    let units = [u16::from(b'i'), u16::from(b'W'), 0x4e2d];
    for (height, baseline) in [
        (10, 8),
        (12, 9),
        (14, 11),
        (16, 13),
        (18, 14),
        (20, 16),
        (24, 19),
    ] {
        let plain = BitmapFont::with_appearance(height, false, 0);
        let underlined = BitmapFont::with_appearance(height, false, 4);
        assert_eq!(
            (plain.height(), plain.baseline()),
            (u32::from(height), baseline)
        );
        let widths = units.map(|unit| plain.char_width(unit));
        assert!(widths[0] > 0 && widths[0] < widths[1]);
        assert_eq!(widths[2], u32::from(height));
        let total = widths.iter().sum::<u32>();
        assert_eq!(plain.measure(&units), Ok(total));
        assert_eq!(plain.measure_range(&units, 1, 2), Ok(widths[1] + widths[2]));
        assert_eq!(underlined.measure(&units), Ok(total));

        let baseline_row = render_with(underlined, &units, Point { x: 61, y: 29 }, 8 | 64);
        let row = &baseline_row.pixels()[29 * 64..30 * 64];
        assert!(row[(61 - total as usize)..61]
            .iter()
            .all(|&p| p == 0xff00_0000));
        assert_eq!(row[61], 0xffff_ffff);

        let mono = BitmapFont::with_appearance(height, true, 0);
        assert_eq!(
            mono.char_width(u16::from(b'i')),
            mono.char_width(u16::from(b'W'))
        );
        assert!(mono.char_width(u16::from(b'i')) > 0);
        assert_eq!(mono.char_width(0x4e2d), u32::from(height));
    }
}

#[test]
fn fira_styles_aa_coverage_controls_and_unifont_fallback_render_expected_pixels() {
    let point = Point { x: 4, y: 4 };
    let regular = BitmapFont::system();
    for unit in [0x4e2d, 0xd55c] {
        assert_eq!(
            render_with(regular, &[unit], point, 0),
            render(&[unit], point, 0)
        );
    }
    for style in [0, 1, 2, 3] {
        let font = BitmapFont::with_appearance(16, false, style);
        let replacement = render_with(font, &[0xfffd, 0xfffd], point, 0);
        for units in [
            [0, 0x1f],
            [b'\n'.into(), b'\t'.into()],
            [0x7f, 0x9f],
            [0xd800, 0xdfff],
            [0xe000, 0xfffe],
        ] {
            assert_eq!(font.measure(&units), Ok(2 * font.char_width(0xfffd)));
            assert_eq!(render_with(font, &units, point, 0), replacement);
        }
    }

    let style_text: Vec<_> = "Wj".encode_utf16().collect();
    let bold = BitmapFont::with_appearance(16, false, 1);
    let italic = BitmapFont::with_appearance(16, false, 2);
    let bold_italic = BitmapFont::with_appearance(16, false, 3);
    let mono = BitmapFont::with_appearance(16, true, 0);
    let mono_italic = BitmapFont::with_appearance(16, true, 2);
    assert!(bold.char_width(u16::from(b'W')) >= regular.char_width(u16::from(b'W')));
    let rendered_regular = render_with(regular, &style_text, point, 0);
    let rendered_italic = render_with(italic, &style_text, point, 0);
    assert_ne!(rendered_regular, rendered_italic);
    assert_ne!(
        render_with(bold, &style_text, point, 0),
        render_with(bold_italic, &style_text, point, 0)
    );
    assert_ne!(
        render_with(mono, &style_text, point, 0),
        render_with(mono_italic, &style_text, point, 0)
    );
    // 4-bit grayscale AA must emit intermediate blended grays, not pure 1-bit pixels.
    assert!(rendered_italic
        .pixels()
        .iter()
        .any(|&p| p != 0xffff_ffff && p != 0xff00_0000));
}

#[test]
fn italic_overhang_aligns_with_anchors_and_respects_clip_bounds() {
    let font = BitmapFont::with_appearance(16, false, 2);
    let units = [u16::from(b'j'), u16::from(b'f')];
    let top_left = Point { x: 20, y: 12 };
    let width = font.measure(&units).unwrap() as i32;
    let image = render_with(font, &units, top_left, 0);
    assert!(image.pixels().iter().any(|&p| p != 0xffff_ffff));
    // Every written pixel stays inside the logical vertical line box.
    for (index, &pixel) in image.pixels().iter().enumerate() {
        if pixel != 0xffff_ffff {
            assert!((12..28).contains(&(index / 64)));
        }
    }
    assert_eq!(
        image,
        render_with(
            font,
            &units,
            Point {
                x: 20 + width,
                y: 12 + font.baseline() as i32,
            },
            8 | 64
        )
    );
    // Clip strictly to the logical [20..20+width] box and confirm zero leaks outside.
    let mut clipped = Surface::new(64, 48, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&clipped);
    state.set_clip(Region {
        x: 20,
        y: 12,
        width,
        height: 16,
    });
    Graphics::bind(&mut clipped, &mut state)
        .unwrap()
        .draw_text(font, &units, top_left, 0)
        .unwrap();
    for y in 0..48 {
        for x in 0..64 {
            if !((20..20 + width as usize).contains(&x) && (12..28).contains(&y)) {
                assert_eq!(clipped.pixels()[y * 64 + x], 0xffff_ffff);
            }
        }
    }
}

#[test]
fn pinned_metrics_ranges_and_literal_utf16_policy_are_consistent() {
    let font = BitmapFont::unifont();
    assert_eq!((font.height(), font.baseline()), (16, 14));
    assert_eq!(font.measure(&[0x41, 0x4e2d, 0xd55c]), Ok(40));
    assert_eq!(font.measure_range(&[0x41, 0x4e2d, 0xd55c], 1, 2), Ok(32));
    assert_eq!(font.measure_range(&[0x41], 1, 0), Ok(0));
    for (offset, length) in [(-1, 0), (0, -1), (2, 0), (1, 1), (1, i32::MAX)] {
        assert_eq!(
            font.measure_range(&[0x41], offset, length),
            Err(TextError::InvalidRange)
        );
    }
    for unit in [0, 9, 10, 0x7f, 0x9f, 0xd800, 0xdfff, 0xe000, 0xfffe] {
        assert_eq!(font.char_width(unit), font.char_width(0xfffd));
        assert_eq!(
            render(&[unit], Point { x: 4, y: 4 }, 0),
            render(&[0xfffd], Point { x: 4, y: 4 }, 0)
        );
    }
    assert_eq!(font.measure(&[0xd83d, 0xde00]), Ok(16));
    assert_eq!(font.measure(&[0x41, 0x0301]), Ok(16));
    let maximum = vec![0x41; MAX_TEXT_UNITS];
    assert_eq!(font.measure(&maximum), Ok(8_388_608));
    let too_long = vec![0x41; MAX_TEXT_UNITS + 1];
    assert_eq!(font.measure(&too_long), Err(TextError::TextLimitExceeded));
    assert_eq!(
        font.measure_range(&too_long, too_long.len() as i32, 0),
        Ok(0)
    );
}

#[test]
fn actual_latin_cjk_and_hangul_masks_have_ink_and_background_holes() {
    let latin = render(&[0x41], Point { x: 0, y: 0 }, 0);
    assert_eq!(
        latin.pixels().iter().filter(|p| **p == 0xff00_0000).count(),
        24
    );
    assert_eq!(latin.pixels()[4 * 64 + 3], 0xff00_0000);
    assert_eq!(latin.pixels()[5 * 64 + 2], 0xff00_0000);
    assert_eq!(latin.pixels()[5 * 64 + 3], 0xffff_ffff);
    for (unit, ink) in [(0x4e2d, 48usize), (0xd55c, 50usize)] {
        let image = render(&[unit], Point { x: 0, y: 0 }, 0);
        let actual = image.pixels().iter().filter(|p| **p == 0xff00_0000).count();
        assert_eq!(actual, ink);
        assert!(image
            .pixels()
            .as_chunks::<64>()
            .0
            .iter()
            .take(16)
            .any(|row| row[8..16].contains(&0xff00_0000)));
    }
}

#[test]
fn baseline_bottom_and_horizontal_anchors_match_top_left() {
    let units = [0x41, 0x4e2d];
    let expected = render(&units, Point { x: 12, y: 8 }, 0);
    for (horizontal, dx) in [(4, 0), (1, 12), (8, 24)] {
        for (vertical, dy) in [(16, 0), (64, 14), (32, 16)] {
            assert_eq!(
                render(
                    &units,
                    Point {
                        x: 12 + dx,
                        y: 8 + dy
                    },
                    horizontal | vertical
                ),
                expected
            );
        }
    }
}

#[test]
fn translated_clip_and_wide_coordinates_preserve_exact_samples() {
    let units = [0x41, 0x4e2d, 0xd55c];
    let expected = render(&units, Point { x: 3, y: 4 }, 0);
    let mut target = Surface::new(64, 48, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_clip(Region {
        x: 6,
        y: 5,
        width: 14,
        height: 13,
    });
    state.translate(Point { x: -5, y: 3 }).unwrap();
    let before = state.clone();
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_text(BitmapFont::unifont(), &units, Point { x: 8, y: 1 }, 0)
        .unwrap();
    assert_eq!(state, before);
    for y in 0..48 {
        for x in 0..64 {
            assert_eq!(
                target.pixels()[y * 64 + x],
                if (6..20).contains(&x) && (5..18).contains(&y) {
                    expected.pixels()[y * 64 + x]
                } else {
                    0xffff_ffff
                }
            );
        }
    }
    let before = target.clone();
    let mut state = GraphicsState::new(&target);
    state.translate(Point { x: 100, y: 100 }).unwrap();
    for coordinate in [i32::MIN, i32::MAX] {
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_text(
                BitmapFont::unifont(),
                &units,
                Point {
                    x: coordinate,
                    y: coordinate,
                },
                8 | 32,
            )
            .unwrap();
    }
    assert_eq!(target, before);
}

#[test]
fn invalid_anchor_range_and_limit_are_atomic_even_when_invisible() {
    let mut target = Surface::new(8, 16, 0xffff_ffff).unwrap();
    let mut state = GraphicsState::new(&target);
    state.set_clip(Region {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    });
    state.set_argb_color(0);
    let saved = state.clone();
    let original = target.clone();
    let font = BitmapFont::unifont();
    let mut graphics = Graphics::bind(&mut target, &mut state).unwrap();
    for anchor in [2 | 4, 4, 16, 4 | 8 | 16, 4 | 16 | 64, -1, 128 | 16 | 4] {
        assert_eq!(
            graphics.draw_text(font, &[], Point { x: 0, y: 0 }, anchor),
            Err(TextError::InvalidAnchor)
        );
    }
    for (offset, count) in [(-1, 1), (0, -1), (1, 1), (i32::MAX, i32::MAX)] {
        assert_eq!(
            graphics.draw_text_range(font, &[0x41], offset, count, Point { x: 0, y: 0 }, 0),
            Err(TextError::InvalidRange)
        );
    }
    assert_eq!(
        graphics.draw_text(
            font,
            &vec![0x41; MAX_TEXT_UNITS + 1],
            Point { x: 0, y: 0 },
            0
        ),
        Err(TextError::TextLimitExceeded)
    );
    graphics
        .draw_text_range(font, &[0x41], 1, 0, Point { x: 0, y: 0 }, 0)
        .unwrap();
    assert_eq!(target, original);
    assert_eq!(state, saved);
}

#[test]
fn text_masks_reuse_straight_argb_composition_without_changing_drawing_state() {
    let mut image = RasterImage::new_nokia_argb(8, 16, 0x4000_00ff).unwrap();
    let mut state = GraphicsState::new(image.surface());
    state.set_argb_color(0x80ff_0000);
    let saved = state.clone();
    image
        .bind_graphics(&mut state)
        .unwrap()
        .draw_text(BitmapFont::unifont(), &[0x41], Point { x: 0, y: 0 }, 0)
        .unwrap();
    assert_eq!(state, saved);
    let pixels = image.surface().pixels();
    assert_eq!(pixels.iter().filter(|p| **p == 0xa0cc_0033).count(), 24);
    assert!(pixels
        .iter()
        .all(|p| [0xa0cc_0033, 0x4000_00ff].contains(p)));
}

#[test]
fn free_sized_heights_scale_metrics_and_ink_boxes_within_bounds_and_support_style_light() {
    let sample: Vec<u16> = "Kilox".encode_utf16().collect();
    let mut prev_width = 0u32;
    let mut prev_baseline = 0u32;
    for height in [6u8, 10, 13, 18, 28, 32, 40, 48, 64] {
        let font = BitmapFont::with_appearance(height, false, 4); // underlined
        assert_eq!(font.height(), u32::from(height));
        assert!(font.baseline() > 0 && font.baseline() < font.height());
        assert!(
            font.baseline() >= prev_baseline,
            "baseline regressed at height {height}: {} < {prev_baseline}",
            font.baseline()
        );
        prev_baseline = font.baseline();

        let width = font.measure(&sample).unwrap();
        assert!(
            width >= prev_width && width > 0,
            "width regressed at height {height}: {width} < {prev_width}"
        );
        prev_width = width;

        // Render into a tall canvas and verify every drawn pixel stays within [y, y + height).
        let canvas_w = (width + 24).max(128);
        let canvas_h = u32::from(height) + 24;
        let mut target = Surface::new(canvas_w, canvas_h, 0xffff_ffff).unwrap();
        let mut state = GraphicsState::new(&target);
        let origin_y = 10i32;
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_text(font, &sample, Point { x: 8, y: origin_y }, 0)
            .unwrap();
        let mut min_y = u32::MAX;
        let mut max_y = 0u32;
        for py in 0..canvas_h {
            for px in 0..canvas_w {
                if target.pixels()[(py * canvas_w + px) as usize] != 0xffff_ffff {
                    min_y = min_y.min(py);
                    max_y = max_y.max(py);
                }
            }
        }
        assert!(min_y >= origin_y as u32 && max_y < origin_y as u32 + u32::from(height));
        // Underline sits on origin_y + baseline inside [origin_y, origin_y + height).
        let underline_row = origin_y as u32 + font.baseline();
        assert!(target.pixels()[(underline_row * canvas_w + 8) as usize] != 0xffff_ffff);
    }

    // CJK Unifont fallback at large heights (40px & 64px, bold+italic) must not overflow shift.
    for height in [40u8, 64] {
        let font = BitmapFont::with_appearance(height, false, 1 | 2);
        let cjk = [0x4e2d];
        let w = font.measure(&cjk).unwrap();
        assert!(w >= u32::from(height));
        let mut target = Surface::new(128, 80, 0xffff_ffff).unwrap();
        let mut state = GraphicsState::new(&target);
        Graphics::bind(&mut target, &mut state)
            .unwrap()
            .draw_text(font, &cjk, Point { x: 4, y: 4 }, 0)
            .unwrap();
        assert!(target.pixels().iter().any(|&p| p != 0xffff_ffff));
    }

    // STYLE_LIGHT (64) renders lighter than plain; STYLE_BOLD takes precedence over STYLE_LIGHT.
    let plain = render_with(
        BitmapFont::with_appearance(20, false, 0),
        &sample,
        Point { x: 4, y: 4 },
        0,
    );
    let light = render_with(
        BitmapFont::with_appearance(20, false, 64),
        &sample,
        Point { x: 4, y: 4 },
        0,
    );
    let bold = render_with(
        BitmapFont::with_appearance(20, false, 1),
        &sample,
        Point { x: 4, y: 4 },
        0,
    );
    let bold_light = render_with(
        BitmapFont::with_appearance(20, false, 1 | 64),
        &sample,
        Point { x: 4, y: 4 },
        0,
    );
    assert_ne!(plain, light);
    assert_eq!(bold, bold_light);
    let darkest_luma = |surface: &Surface| {
        surface
            .pixels()
            .iter()
            .map(|&p| p & 0xff)
            .min()
            .unwrap_or(255)
    };
    assert!(
        darkest_luma(&light) > darkest_luma(&plain),
        "expected STYLE_LIGHT to be lighter than plain (light={}, plain={})",
        darkest_luma(&light),
        darkest_luma(&plain)
    );
}
