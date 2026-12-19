// SPDX-License-Identifier: GPL-3.0-only
//! Logical Unifont coverage for CPU drawing. The binary row API remains
//! available to callers that need masks rather than composited pixels.

use super::{source_over, BitmapFont, UnifontGlyph};

impl BitmapFont {
    pub(super) fn draw_unifont_row(
        self,
        glyph: UnifontGlyph,
        row: u32,
        first: usize,
        dst: &mut [u32],
        color: u32,
        underline: bool,
    ) {
        let height = self.height();
        if underline || height.is_multiple_of(glyph.height()) {
            let mask = if underline {
                u128::MAX
            } else {
                self.unifont_row_mask(glyph, row)
            };
            for (i, pixel) in dst.iter_mut().enumerate() {
                if mask & (1u128 << (first + i)) != 0 {
                    *pixel = source_over(color, *pixel);
                }
            }
            return;
        }

        // Express both 8x16 and 16x16 sources on a common 16-unit grid.
        // Round the half-width cell down just as the logical advance does.
        let (width, step) = if glyph.width() == 8 {
            (height / 2, height & !1)
        } else {
            (height, height)
        };
        let inset = if self.monospace {
            (height - width) / 2
        } else {
            0
        };
        let left = (inset + self.italic_shift(row)) as usize;
        let bold = u32::from(self.style & 1 != 0);
        // At most 64 ink columns plus a one-pixel bold extension. Each
        // destination pixel spans 16 × 16 grid units.
        let mut coverage = [0u16; super::fira::MAX_FONT_HEIGHT as usize + 1];
        let top = row * 16;
        let bottom = top + 16;
        for y in top / height..bottom.div_ceil(height) {
            let dy = bottom.min((y + 1) * height) - top.max(y * height);
            let mut bits = u32::from(glyph.row_mask(y)) & ((1 << glyph.width()) - 1);
            let mut end = 0;
            while bits != 0 {
                let x = bits.trailing_zeros();
                let stop = x + (bits >> x).trailing_ones();
                bits &= u32::MAX << stop;
                // Adjacent bold strokes share area. Count the union only once.
                let start = (x * step).max(end);
                end = stop * step + bold * 16;
                for col in start / 16..end.div_ceil(16) {
                    let dx = end.min((col + 1) * 16) - start.max(col * 16);
                    coverage[col as usize] += (dx * dy) as u16;
                }
            }
        }

        let area = 256;
        let start = first.max(left);
        let stop = (first + dst.len()).min(left + (width + bold) as usize);
        for col in start..stop {
            let ink = u32::from(coverage[col - left]);
            if ink == 0 {
                continue;
            }
            let mut a = (ink * 255 + area / 2) / area;
            if (10..=12).contains(&height) {
                // Smoothstep strengthens stroke cores without darkening gaps.
                a = (a * a * (765 - 2 * a) + 32512) / 65025;
            }
            let alpha = (a * (color >> 24) + 127) / 255;
            let pixel = &mut dst[col - first];
            *pixel = source_over((color & 0x00ff_ffff) | (alpha << 24), *pixel);
        }
    }
}

#[cfg(test)]
#[path = "unifont_tests.rs"]
mod tests;
