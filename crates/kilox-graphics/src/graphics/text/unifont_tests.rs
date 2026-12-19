// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::graphics::{Graphics, GraphicsState, Region};
use crate::surface::{Point, Surface};

const HAN: u16 = 0x6f22;

// Sample each destination pixel on a fine grid independently of the renderer's
// span intersection algorithm. A bold stroke extends one destination column.
fn reference(font: BitmapFont, b: UnifontGlyph, x: u32, y: u32) -> u32 {
    let h = font.height();
    let w = h * b.width() / 16;
    let inset = if font.monospace { (h - w) / 2 } else { 0 };
    let shift = if font.style & 2 != 0 {
        (h - 1 - y) / 6
    } else {
        0
    };
    let Some(col) = x.checked_sub(inset + shift) else {
        return 0;
    };
    let mut hits = 0;
    for sy in y * 16..(y + 1) * 16 {
        let row = b.row_mask(sy / h);
        for sx in col * 16..(col + 1) * 16 {
            let start = sx.saturating_sub(16 * u32::from(font.style & 1 != 0));
            let native = |v: u32| v * b.width() / (16 * w);
            if (native(start)..=native(sx)).any(|bit| bit < b.width() && row & (1 << bit) != 0) {
                hits += 1;
            }
        }
    }
    let a = (hits * 255 + 128) / 256;
    if (10..=12).contains(&h) {
        let t = f64::from(a) / 255.0;
        (255.0 * t * t * (3.0 - 2.0 * t)).round() as u32
    } else {
        a
    }
}

#[test]
fn unifont_cpu_preserves_native_ink_and_fractional_strokes() {
    for height in [6, 8, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 32, 64] {
        let font = BitmapFont::with_appearance(height, false, 0);
        let h = font.height();
        let b = font.glyph_layout(HAN).unifont_bitmap().unwrap();
        assert_eq!(font.char_width(HAN), h);
        let mut surface = Surface::new(h, h, 0xffffffff).unwrap();
        let mut state = GraphicsState::new(&surface);
        Graphics::bind(&mut surface, &mut state)
            .unwrap()
            .draw_text(font, &[HAN], Point { x: 0, y: 0 }, 0)
            .unwrap();
        for y in 0..h {
            for x in 0..h {
                let a = reference(font, b, x, y);
                assert_eq!(
                    surface.pixels()[(y * h + x) as usize],
                    0xffffffff - a * 0x010101,
                    "height {height}, ({x},{y})"
                );
            }
        }
    }
}

#[test]
fn mixed_text_keeps_clipped_styled_fallback_in_its_cell() {
    let fg = 0x80ffcc44;
    let bg = 0x70213243;
    for mono in [false, true] {
        for height in [11, 16, 19] {
            let font = BitmapFont::with_appearance(height, mono, 7);
            let half = (0x20..0xfffd)
                .find(|&unit| {
                    font.glyph_layout(unit)
                        .unifont_bitmap()
                        .is_some_and(|b| b.width() == 8 && (0..16).any(|r| b.row_mask(r) != 0))
                })
                .unwrap();
            let latin = u16::from(b'A');
            for unit in [half, HAN] {
                let b = font.glyph_layout(unit).unifont_bitmap().unwrap();
                let w = font.char_width(unit);
                let h = font.height();
                let mut surface = Surface::new(w, h, bg).unwrap();
                let mut state = GraphicsState::new(&surface);
                state.set_argb_color(fg);
                state.set_clip(Region {
                    x: 1,
                    y: 1,
                    width: w as i32 - 2,
                    height: h as i32 - 1,
                });
                Graphics::bind_image(&mut surface, &mut state)
                    .unwrap()
                    .draw_text(
                        font,
                        &[latin, unit],
                        Point {
                            x: -(font.char_width(latin) as i32),
                            y: 0,
                        },
                        0,
                    )
                    .unwrap();
                for y in 0..h {
                    for x in 0..w {
                        let a = if x == 0 || x == w - 1 || y == 0 {
                            0
                        } else if y == font.baseline() {
                            128
                        } else {
                            (reference(font, b, x, y) * 128 + 127) / 255
                        };
                        assert_eq!(
                            surface.pixels()[(y * w + x) as usize],
                            source_over((a << 24) | 0xffcc44, bg),
                            "unit {unit:x}, mono {mono}, height {height}, ({x},{y})"
                        );
                    }
                }
            }
        }
    }
}
