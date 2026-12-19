// SPDX-License-Identifier: GPL-3.0-only
use std::sync::OnceLock;

use super::fira;
use super::{BitmapFont, OutlineFace, TextError};

pub const MAX_TEXT_UNITS: usize = 1_048_576;
const RECORD_BYTES: usize = 33;
const HEADER_BYTES: usize = 16;
const DATA_BYTES: usize = HEADER_BYTES + 65536 * RECORD_BYTES;
const UNIFONT_ZLIB: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/unifont-17.0.05/bitmap.bin.zlib"
));
static EMPTY_ROWS: [u8; RECORD_BYTES - 1] = [0; RECORD_BYTES - 1];

#[cfg(test)]
std::thread_local! {
    static UNIFONT_ACCESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn unifont_data() -> &'static [u8] {
    #[cfg(test)]
    UNIFONT_ACCESSED.set(true);
    static UNIFONT: OnceLock<Box<[u8]>> = OnceLock::new();
    UNIFONT
        .get_or_init(|| {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(UNIFONT_ZLIB, DATA_BYTES)
                .ok()
                .filter(|bytes| bytes.len() == DATA_BYTES && bytes.starts_with(b"J2MEBF01"))
                .map(Vec::into_boxed_slice)
                .unwrap_or_default()
        })
        .as_ref()
}

fn unifont_native_height() -> u32 {
    unifont_data()
        .get(8..10)
        .map(|b| u32::from(word(b)).max(1))
        .unwrap_or(16)
}

pub(super) fn unifont_native_baseline() -> u32 {
    unifont_data()
        .get(10..12)
        .map(|b| u32::from(word(b)))
        .unwrap_or(14)
}

fn unifont_replacement() -> u16 {
    unifont_data().get(12..14).map(word).unwrap_or(0xFFFD)
}

fn word(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

#[derive(Clone, Copy)]
/// The original Unifont bitmap, before logical sizing and style transforms.
pub struct UnifontGlyph {
    width: u8,
    rows: &'static [u8],
}

impl UnifontGlyph {
    pub fn width(self) -> u32 {
        u32::from(self.width)
    }

    pub fn height(self) -> u32 {
        (self.rows.len() / 2) as u32
    }

    /// Returns the native row with its leftmost pixel in the low bit.
    pub fn row_mask(self, row: u32) -> u16 {
        if row >= self.height() {
            return 0;
        }
        self.row_bits(row as usize).reverse_bits()
    }

    pub(super) fn lookup(unit: u16, replacement: u16) -> Self {
        let data = unifont_data();
        let mut offset = HEADER_BYTES + usize::from(unit) * RECORD_BYTES;
        if data.get(offset).copied().unwrap_or(0) == 0 {
            offset = HEADER_BYTES + usize::from(replacement) * RECORD_BYTES;
        }
        match (
            data.get(offset),
            data.get(offset + 1..offset + RECORD_BYTES),
        ) {
            (Some(&width), Some(rows)) => Self { width, rows },
            _ => Self {
                width: 8,
                rows: &EMPTY_ROWS,
            },
        }
    }

    fn row_bits(self, row: usize) -> u16 {
        word(&self.rows[row * 2..])
    }
}

#[derive(Clone, Copy)]
pub(super) enum Glyph {
    Unifont(UnifontGlyph),
    Fira(fira::Glyph),
}

impl Glyph {
    pub(super) fn advance(self, font: BitmapFont) -> u32 {
        match self {
            Self::Unifont(glyph) => font.unifont_advance(glyph),
            Self::Fira(glyph) => glyph.scaled_advance(font.fira_height, font.height),
        }
    }
}

/// The resolved source and logical advance of one glyph. Row masks omit
/// underlines and use a low bit for the glyph cell's leftmost pixel.
#[derive(Clone, Copy)]
pub struct GlyphLayout {
    pub(super) font: BitmapFont,
    pub(super) unit: u16,
    pub(super) glyph: Glyph,
}

impl GlyphLayout {
    pub fn code_unit(self) -> u16 {
        self.unit
    }

    pub fn advance(self) -> u32 {
        self.glyph.advance(self.font)
    }

    /// Returns the embedded Fira outline face if this glyph resolves to Fira,
    /// or `None` when it falls back to the Unifont bitmap.
    pub fn outline_face(self) -> Option<OutlineFace> {
        match self.glyph {
            Glyph::Fira(_) => Some(self.font.outline_face()),
            Glyph::Unifont(_) => None,
        }
    }

    /// Returns the native bitmap when this glyph resolves to Unifont.
    pub fn unifont_bitmap(self) -> Option<UnifontGlyph> {
        match self.glyph {
            Glyph::Unifont(glyph) => Some(glyph),
            Glyph::Fira(_) => None,
        }
    }

    pub fn row_mask(self, row: u32) -> u64 {
        self.row_mask_wide(row) as u64
    }

    pub fn row_mask_wide(self, row: u32) -> u128 {
        if row >= self.font.height() {
            return 0;
        }
        match self.glyph {
            Glyph::Unifont(glyph) => self.font.unifont_row_mask(glyph, row),
            Glyph::Fira(glyph) => {
                let bits =
                    glyph.scaled_row_bits(self.font.fira_height, self.font.height, row as usize);
                let (left, _) = self.font.fira_bounds(glyph);
                let shear = if glyph.italic_shear {
                    self.font.mono_italic_shear(row)
                } else {
                    0
                };
                let shift = left + shear;
                if shift >= 0 {
                    bits.checked_shl(shift as u32).unwrap_or(0)
                } else {
                    bits.checked_shr((-shift) as u32).unwrap_or(0)
                }
            }
        }
    }
}

impl BitmapFont {
    /// Returns true when Nokia `STYLE_LIGHT` (64) is set without `STYLE_BOLD` (1).
    pub const fn is_light(self) -> bool {
        (self.style & 64 != 0) && (self.style & 1 == 0)
    }

    /// Scales straight-ARGB alpha for `STYLE_LIGHT` so CPU and HD renderers match.
    pub const fn apply_light_alpha(self, argb: u32) -> u32 {
        if !self.is_light() {
            return argb;
        }
        let alpha = argb >> 24;
        if alpha == 0 {
            return argb;
        }
        let light = (alpha * 176 + 127) / 255;
        let light = if light == 0 { 1 } else { light };
        (argb & 0x00ff_ffff) | (light << 24)
    }

    pub(super) fn fira_bounds(self, glyph: fira::Glyph) -> (i64, i64) {
        glyph.scaled_bounds(self.fira_height, self.height)
    }

    pub(super) fn fira_alpha(self, glyph: fira::Glyph, dst_width: i64, row: u32, col: i64) -> u8 {
        glyph.scaled_alpha(self.fira_height, self.height, dst_width, row, col)
    }

    pub(super) fn scale(self, native: u32) -> u32 {
        native * self.height() / unifont_native_height()
    }

    pub(super) fn italic_shift(self, row: u32) -> u32 {
        if self.style & 2 != 0 {
            (self.height().saturating_sub(1).saturating_sub(row)) / 6
        } else {
            0
        }
    }

    pub(super) fn mono_italic_shear(self, row: u32) -> i64 {
        i64::from((self.height().saturating_sub(1).saturating_sub(row)) / 5)
    }

    fn unifont_advance(self, glyph: UnifontGlyph) -> u32 {
        let width = if self.monospace {
            16
        } else {
            u32::from(glyph.width)
        };
        self.scale(width).max(1) + u32::from(self.style & 1 != 0) + self.italic_shift(0)
    }

    pub(super) fn unifont_row_mask(self, glyph: UnifontGlyph, row: u32) -> u128 {
        let native_height = unifont_native_height();
        let r0 = row * native_height / self.height();
        let native = glyph.row_bits(r0 as usize);
        if self.height() == native_height && self.style & 3 == 0 && !self.monospace {
            return u128::from(native.reverse_bits());
        }
        let width = self.scale(u32::from(glyph.width)).min(128);
        let inset = if self.monospace {
            self.scale(16).saturating_sub(width) / 2
        } else {
            0
        };
        let src_w = u32::from(glyph.width).min(16);
        let r1 = ((row + 1) * native_height / self.height()).min(native_height);
        let skipped_row = (r1 > r0 + 1).then(|| glyph.row_bits((r0 + 1) as usize));
        let next_row = (r1 > r0 + 1 && r1 < native_height).then(|| glyph.row_bits(r1 as usize));
        let mut mask = 0u128;
        for x in 0..width {
            let c0 = x * native_height / self.height();
            let c1 = (x + 1) * native_height / self.height();
            let mut hit = (native & (0x8000 >> c0)) != 0;
            // Preserve isolated 1-px strokes skipped during integer downscaling
            // (for example 't', 'f', '=', 'w' when scaling 16px Unifont to 12px).
            if !hit && c1 > c0 + 1 {
                let sc = c0 + 1;
                let left_lit = (native & (0x8000 >> c0)) != 0;
                let right_lit = c1 < src_w && (native & (0x8000 >> c1)) != 0;
                if sc < src_w && (native & (0x8000 >> sc)) != 0 && !left_lit && !right_lit {
                    hit = true;
                }
            }
            if !hit {
                if let Some(srow) = skipped_row {
                    for sc in c0..c1.min(src_w) {
                        if (srow & (0x8000 >> sc)) == 0 {
                            continue;
                        }
                        let above = (native & (0x8000 >> sc)) != 0;
                        let below = next_row.is_some_and(|bits| (bits & (0x8000 >> sc)) != 0);
                        if !above
                            && !below
                            && (sc == c0
                                || ((srow & (0x8000 >> c0)) == 0
                                    && (c1 >= src_w || (srow & (0x8000 >> c1)) == 0)))
                        {
                            hit = true;
                            break;
                        }
                    }
                }
            }
            if hit {
                mask |= 1u128 << x;
            }
        }
        if self.style & 1 != 0 {
            mask |= mask << 1;
        }
        let shift = inset + self.italic_shift(row);
        if shift < 128 {
            mask << shift
        } else {
            0
        }
    }

    pub(super) fn glyph(self, unit: u16) -> Glyph {
        self.resolve_glyph(unit).1
    }

    pub(super) fn resolve_glyph(self, unit: u16) -> (u16, Glyph) {
        let unit = match unit {
            0..=0x1f | 0x7f..=0x9f | 0xd800..=0xdfff => 0xfffd,
            _ => unit,
        };
        if let Some(glyph) = self.fira.and_then(|strike| strike.glyph(unit)) {
            return (unit, Glyph::Fira(glyph));
        }

        // Only a Fira miss needs the compressed Unifont table.
        let data = unifont_data();
        let replacement = unifont_replacement();
        let offset = HEADER_BYTES + usize::from(unit) * RECORD_BYTES;
        let unit = if data.get(offset).copied().unwrap_or(0) == 0 {
            if let Some(glyph) = self.fira.and_then(|strike| strike.glyph(replacement)) {
                return (replacement, Glyph::Fira(glyph));
            }
            replacement
        } else {
            unit
        };
        (
            unit,
            Glyph::Unifont(UnifontGlyph::lookup(unit, replacement)),
        )
    }

    fn outline_face(self) -> OutlineFace {
        match (self.monospace, self.style & 3) {
            (false, 0) => OutlineFace::SansRegular,
            (false, 1) => OutlineFace::SansBold,
            (false, 2) => OutlineFace::SansItalic,
            (false, _) => OutlineFace::SansBoldItalic,
            (true, 0) => OutlineFace::MonoRegular,
            (true, 1) => OutlineFace::MonoBold,
            (true, 2) => OutlineFace::MonoItalic,
            (true, _) => OutlineFace::MonoBoldItalic,
        }
    }
}

pub(super) fn selected(units: &[u16], offset: i32, length: i32) -> Result<&[u16], TextError> {
    let start = usize::try_from(offset).map_err(|_| TextError::InvalidRange)?;
    let count = usize::try_from(length).map_err(|_| TextError::InvalidRange)?;
    let end = start.checked_add(count).ok_or(TextError::InvalidRange)?;
    units.get(start..end).ok_or(TextError::InvalidRange)
}

#[test]
fn fira_measurement_and_masks_defer_unifont_until_a_miss() {
    // Track this thread's requests even if a parallel test warmed the global cache.
    UNIFONT_ACCESSED.set(false);
    for mono in [false, true] {
        let font = BitmapFont::with_appearance(12, mono, 0);
        let a = u16::from(b'A');
        let glyph = font.glyph_layout(a);
        assert!(glyph.outline_face().is_some());
        assert_eq!(font.measure(&[a]), Ok(glyph.advance()));
        assert!((0..font.height()).any(|row| glyph.row_mask_wide(row) != 0));
    }
    assert!(!UNIFONT_ACCESSED.get());

    let font = BitmapFont::with_appearance(12, false, 0);
    let han = font.glyph_layout(0x6f22);
    assert!(UNIFONT_ACCESSED.get());
    assert_eq!(han.code_unit(), 0x6f22);
    assert!(han.outline_face().is_none());
    assert!((0..font.height()).any(|row| han.row_mask_wide(row) != 0));
    for font in [font, BitmapFont::unifont()] {
        let replacement = font.glyph_layout(0xfffd);
        for unit in [9, 0x80, 0xd800, 0xffff] {
            let glyph = font.glyph_layout(unit);
            assert_eq!(glyph.code_unit(), 0xfffd);
            assert_eq!(glyph.advance(), replacement.advance());
            for row in 0..font.height() {
                assert_eq!(glyph.row_mask_wide(row), replacement.row_mask_wide(row));
            }
        }
    }
}
