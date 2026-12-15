// SPDX-License-Identifier: GPL-3.0-only
//! Reader for the committed `tools/convert_fira.py` 4-bit AA strikes.

use std::sync::OnceLock;

const BITMAP_ZLIB: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/fira-4.202/bitmap.bin.zlib"
));
const MAX_BITMAP_BYTES: usize = 4 * 1024 * 1024;

fn bitmap() -> &'static [u8] {
    static BITMAP: OnceLock<Box<[u8]>> = OnceLock::new();
    BITMAP
        .get_or_init(|| {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(BITMAP_ZLIB, MAX_BITMAP_BYTES)
                .map(Vec::into_boxed_slice)
                .unwrap_or_default()
        })
        .as_ref()
}

pub(super) const MIN_FONT_HEIGHT: u8 = 6;
pub(super) const MAX_FONT_HEIGHT: u8 = 64;

pub(super) const SIZES: [(u8, u8, u8); 7] = [
    (10, 8, 9),
    (12, 9, 10),
    (14, 11, 12),
    (16, 13, 13),
    (18, 14, 15),
    (20, 16, 17),
    (24, 19, 21),
];

pub(super) fn size_spec(requested: u8) -> (usize, u8, u8, u8, u8) {
    let target = requested.clamp(MIN_FONT_HEIGHT, MAX_FONT_HEIGHT);
    let index = SIZES
        .iter()
        .position(|&(h, _, _)| h >= target)
        .unwrap_or(SIZES.len() - 1);
    let (src_height, src_baseline, src_ppem) = SIZES[index];
    if target == src_height {
        return (index, src_height, src_height, src_baseline, src_ppem);
    }
    let sh = u32::from(src_height);
    let dh = u32::from(target);
    let baseline =
        ((u32::from(src_baseline) * dh + sh / 2) / sh).clamp(1, dh.saturating_sub(1).max(1)) as u8;
    let ppem = ((u32::from(src_ppem) * dh + sh / 2) / sh).clamp(1, dh) as u8;
    (index, src_height, target, baseline, ppem)
}

#[derive(Clone, Copy)]
pub(super) struct Strike {
    entries: &'static [[u8; 6]],
    italic_shear: bool,
}

impl Strike {
    pub(super) fn new(size_index: usize, monospace: bool, style: u8) -> Option<Self> {
        let face_index = if monospace {
            4 + usize::from(style & 1 != 0)
        } else {
            usize::from(style & 3)
        };
        let strike_index = face_index * SIZES.len() + size_index;
        let bitmap = bitmap();
        if bitmap.get(..8) != Some(b"KXFIRA01".as_slice()) {
            return None;
        }
        let offset = offset(bitmap.get(8 + strike_index * 4..)?)?;
        let data = bitmap.get(offset..)?;
        let count = usize::from(u16::from_le_bytes(data.first_chunk::<2>().copied()?));
        let (entries, _) = data.get(2..2 + count * 6)?.as_chunks();
        Some(Self {
            entries,
            italic_shear: monospace && (style & 2 != 0),
        })
    }

    pub(super) fn glyph(self, unit: u16) -> Option<Glyph> {
        let index = self
            .entries
            .binary_search_by_key(&unit, |[lo, hi, ..]| u16::from_le_bytes([*lo, *hi]))
            .ok()?;
        let data = bitmap().get(offset(&self.entries.get(index)?[2..])?..)?;
        let [advance, left_raw, top, width, height] = data.first_chunk::<5>().copied()?;
        if width > 64 {
            return None;
        }
        let stride = usize::from(width).div_ceil(2);
        let rows = data.get(5..5 + stride * usize::from(height))?;
        Some(Glyph {
            advance: u32::from(advance),
            left: i64::from(left_raw as i8),
            width: i64::from(width),
            top: usize::from(top),
            height: usize::from(height),
            rows,
            stride,
            italic_shear: self.italic_shear,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub(super) advance: u32,
    pub(super) left: i64,
    pub(super) width: i64,
    top: usize,
    height: usize,
    rows: &'static [u8],
    stride: usize,
    pub(super) italic_shear: bool,
}

impl Glyph {
    pub(super) fn alpha(self, row: usize, col: usize) -> u8 {
        let Some(r) = row.checked_sub(self.top) else {
            return 0;
        };
        if r >= self.height || col >= self.width as usize {
            return 0;
        }
        let Some(&byte) = self.rows.get(r * self.stride + (col >> 1)) else {
            return 0;
        };
        let nibble = if col & 1 == 0 { byte & 0x0f } else { byte >> 4 };
        nibble * 17
    }

    pub(super) fn row_bits(self, row: usize) -> u64 {
        let Some(r) = row.checked_sub(self.top) else {
            return 0;
        };
        if r >= self.height {
            return 0;
        }
        let mut mask = 0u64;
        for col in 0..self.width as usize {
            if self.alpha(row, col) != 0 {
                mask |= 1u64 << col;
            }
        }
        mask
    }

    pub(super) fn scaled_advance(self, src_h: u8, dst_h: u8) -> u32 {
        if src_h == dst_h || self.advance == 0 {
            return self.advance;
        }
        let sh = u32::from(src_h);
        let dh = u32::from(dst_h);
        ((self.advance * dh + sh / 2) / sh).max(1)
    }

    pub(super) fn scaled_bounds(self, src_h: u8, dst_h: u8) -> (i64, i64) {
        if src_h == dst_h || self.width <= 0 {
            return (self.left, self.width);
        }
        let sh = i64::from(src_h);
        let dh = i64::from(dst_h);
        let left = if self.left >= 0 {
            (self.left * dh + sh / 2) / sh
        } else {
            (self.left * dh - sh / 2) / sh
        };
        let width = ((self.width * dh + sh / 2) / sh).max(1);
        (left, width)
    }

    pub(super) fn scaled_alpha(
        self,
        src_h: u8,
        dst_h: u8,
        dst_width: i64,
        row: u32,
        col: i64,
    ) -> u8 {
        if src_h == dst_h {
            return self.alpha(row as usize, col as usize);
        }
        if self.width <= 0 || self.height == 0 || dst_width <= 0 || col < 0 || col >= dst_width {
            return 0;
        }
        let sh = i64::from(src_h);
        let dh = i64::from(dst_h);
        // 8-bit fixed-point center mapping: (p + 0.5) * src / dst - 0.5
        let sy_fp = ((i64::from(row) * 2 + 1) * sh * 128) / dh - 128;
        let sx_fp = ((col * 2 + 1) * self.width * 128) / dst_width - 128;
        let y0 = sy_fp.div_euclid(256);
        let fy = sy_fp.rem_euclid(256) as u32;
        let x0 = sx_fp.div_euclid(256);
        let fx = sx_fp.rem_euclid(256) as u32;
        let a00 = self.sample_signed(y0, x0);
        let a10 = self.sample_signed(y0, x0 + 1);
        let a01 = self.sample_signed(y0 + 1, x0);
        let a11 = self.sample_signed(y0 + 1, x0 + 1);
        let top = a00 * (256 - fx) + a10 * fx;
        let bot = a01 * (256 - fx) + a11 * fx;
        ((top * (256 - fy) + bot * fy + 32_768) >> 16) as u8
    }

    fn sample_signed(self, row: i64, col: i64) -> u32 {
        if row < 0 || col < 0 {
            0
        } else {
            u32::from(self.alpha(row as usize, col as usize))
        }
    }

    pub(super) fn scaled_row_bits(self, src_h: u8, dst_h: u8, row: usize) -> u128 {
        if src_h == dst_h {
            return u128::from(self.row_bits(row));
        }
        let (_, dst_width) = self.scaled_bounds(src_h, dst_h);
        let cols = (dst_width.max(0) as usize).min(128);
        let mut mask = 0u128;
        for col in 0..cols {
            if self.scaled_alpha(src_h, dst_h, dst_width, row as u32, col as i64) != 0 {
                mask |= 1u128 << col;
            }
        }
        mask
    }
}

fn offset(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.first_chunk::<4>().copied()?) as usize)
}
