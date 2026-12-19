// SPDX-License-Identifier: GPL-3.0-only

use kilox_graphics::graphics::text::{GlyphLayout, UnifontGlyph};

use super::atlas::{Key, MAX_PAGE};

pub(super) fn rasterize(
    pixels: &mut [u8],
    key: Key,
    layout: GlyphLayout,
    bitmap: UnifontGlyph,
    scale: u32,
) {
    let width = layout.advance() * scale;
    if scale == 1 {
        for (row, output) in pixels.chunks_exact_mut(width as usize).enumerate() {
            let mask = layout.row_mask_wide(row as u32);
            for (x, pixel) in output.iter_mut().enumerate() {
                *pixel = if x < 128 && mask & (1u128 << x) != 0 {
                    255
                } else {
                    0
                };
            }
        }
        return;
    }

    let logical_height = u32::from(key.logical_height);
    let src_width = bitmap.width();
    let src_height = bitmap.height();
    let ink_width = src_width * logical_height / src_height;
    let inset = if key.mono {
        (logical_height - ink_width) / 2
    } else {
        0
    };
    let bold = if key.style & 1 != 0 { scale } else { 0 };
    let dst_width = ink_width * scale;
    let dst_height = key.height;
    let aligned = dst_width.is_multiple_of(src_width) && dst_height.is_multiple_of(src_height);
    let mut coverage = [0u16; MAX_PAGE as usize];
    for (row, output) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let row = row as u32;
        let shear = if key.style & 2 != 0 {
            (logical_height - 1 - row / scale) / 6
        } else {
            0
        };
        let left = ((inset + shear) * scale) as usize;
        let span = (dst_width + bold) as usize;
        let output = &mut output[left..left + span];
        if aligned {
            let step = dst_width / src_width;
            let mask = bitmap.row_mask(row * src_height / dst_height);
            for col in 0..src_width {
                if mask & (1 << col) != 0 {
                    output[(col * step) as usize..((col + 1) * step + bold) as usize].fill(255);
                }
            }
        } else {
            // In this integer grid a destination pixel is src_width × src_height
            // units, and a native pixel is dst_width × dst_height units.
            let top = row * src_height;
            let bottom = top + src_height;
            let coverage = &mut coverage[..span];
            coverage.fill(0);
            for native_y in top / dst_height..bottom.div_ceil(dst_height) {
                let dy = bottom.min((native_y + 1) * dst_height) - top.max(native_y * dst_height);
                accumulate_row(
                    coverage,
                    bitmap.row_mask(native_y),
                    src_width,
                    dst_width,
                    bold,
                    dy,
                );
            }
            let area = src_width * src_height;
            for (pixel, &covered) in output.iter_mut().zip(coverage.iter()) {
                *pixel = ((u32::from(covered) * 255 + area / 2) / area) as u8;
            }
        }
    }
}

fn accumulate_row(
    coverage: &mut [u16],
    mask: u16,
    src_width: u32,
    dst_width: u32,
    bold: u32,
    dy: u32,
) {
    let mut end = 0;
    for col in 0..src_width {
        if mask & (1 << col) == 0 {
            continue;
        }
        // Count the union of dilated spans once, including adjacent source pixels.
        let start = (col * dst_width).max(end);
        end = (col + 1) * dst_width + bold * src_width;
        for x in start / src_width..end.div_ceil(src_width) {
            let dx = end.min((x + 1) * src_width) - start.max(x * src_width);
            coverage[x as usize] += (dx * dy) as u16;
        }
    }
}

#[test]
fn fractional_bold_coverage_counts_overlapping_spans_once() {
    let mut coverage = [0; 6];
    // Two adjacent source pixels cover [0, 4.5) before the one-pixel dilation.
    accumulate_row(&mut coverage, 0b11, 16, 36, 1, 4);
    assert_eq!(coverage, [64, 64, 64, 64, 64, 32]);
}
