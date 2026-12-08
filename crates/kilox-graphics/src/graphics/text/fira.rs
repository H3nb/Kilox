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

pub(super) const SIZES: [(u8, u8, u8); 7] = [
    (10, 8, 9),
    (12, 9, 10),
    (14, 11, 12),
    (16, 13, 13),
    (18, 14, 15),
    (20, 16, 17),
    (24, 19, 21),
];

pub(super) fn size_spec(height: u8) -> (usize, u8, u8, u8) {
    let index = match height {
        10 => 0,
        12 => 1,
        14 => 2,
        18 => 4,
        20 => 5,
        24 => 6,
        _ => 3,
    };
    let (height, baseline, ppem) = SIZES[index];
    (index, height, baseline, ppem)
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
}

fn offset(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.first_chunk::<4>().copied()?) as usize)
}
