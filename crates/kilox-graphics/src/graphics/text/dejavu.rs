// SPDX-License-Identifier: GPL-3.0-only
//! Reader for the committed `tools/convert_dejavu.py` strikes.

const BITMAP: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/dejavu-sans-condensed-2.37/bitmap.bin"
));

#[derive(Clone, Copy)]
pub(super) struct Strike {
    entries: &'static [[u8; 6]],
}

impl Strike {
    pub(super) fn new(size_index: usize, style: u8) -> Option<Self> {
        let index = usize::from(style & 3) * 3 + size_index;
        let offset = offset(BITMAP.get(8 + index * 4..)?)?;
        let data = BITMAP.get(offset..)?;
        let count = usize::from(u16::from_le_bytes(data.first_chunk::<2>().copied()?));
        let (entries, _) = data.get(2..2 + count * 6)?.as_chunks();
        Some(Self { entries })
    }

    pub(super) fn glyph(self, unit: u16) -> Option<Glyph> {
        let index = self
            .entries
            .binary_search_by_key(&unit, |[lo, hi, ..]| u16::from_le_bytes([*lo, *hi]))
            .ok()?;
        let data = BITMAP.get(offset(&self.entries.get(index)?[2..])?..)?;
        let [advance, left, top, width, height] = data.first_chunk::<5>().copied()?;
        if width > 64 || u16::from(left) + u16::from(width) > u16::from(advance) {
            return None;
        }
        let stride = usize::from(width).div_ceil(8);
        Some(Glyph {
            advance: u32::from(advance),
            left: i64::from(left),
            top: usize::from(top),
            width: i64::from(width),
            rows: data.get(5..5 + stride * usize::from(height))?,
            stride,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub(super) advance: u32,
    pub(super) left: i64,
    pub(super) width: i64,
    top: usize,
    rows: &'static [u8],
    stride: usize,
}

impl Glyph {
    pub(super) fn row_bits(self, row: usize) -> u64 {
        let Some(start) = row.checked_sub(self.top).map(|row| row * self.stride) else {
            return 0;
        };
        let Some(bytes) = self.rows.get(start..start + self.stride) else {
            return 0;
        };
        let mut bits = [0; 8];
        bits[..self.stride].copy_from_slice(bytes);
        u64::from_le_bytes(bits)
    }
}

fn offset(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.first_chunk::<4>().copied()?) as usize)
}
