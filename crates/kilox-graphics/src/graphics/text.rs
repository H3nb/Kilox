// SPDX-License-Identifier: GPL-3.0-only
//! Bitmap text rendering independent of guest Font identity and saved state.
//! Layout uses MIDP 2.0 Font metrics and Graphics text-anchor contracts. Literal
//! UTF-16 traversal and control/fallback behavior below are project policy,
//! not a guest language-layout contract. Font data retains upstream licensing.

use std::sync::OnceLock;

use super::{source_over, Graphics};
use crate::surface::Point;

mod fira;

pub const MAX_TEXT_UNITS: usize = 1_048_576;
const RECORD_BYTES: usize = 33;
const HEADER_BYTES: usize = 16;
const DATA_BYTES: usize = HEADER_BYTES + 65536 * RECORD_BYTES;
const UNIFONT_ZLIB: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/unifont-17.0.05/bitmap.bin.zlib"
));
static EMPTY_ROWS: [u8; RECORD_BYTES - 1] = [0; RECORD_BYTES - 1];

fn unifont_data() -> &'static [u8] {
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

fn unifont_native_baseline() -> u32 {
    unifont_data()
        .get(10..12)
        .map(|b| u32::from(word(b)))
        .unwrap_or(14)
}

fn unifont_replacement() -> u16 {
    unifont_data().get(12..14).map(word).unwrap_or(0xFFFD)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    InvalidAnchor,
    InvalidRange,
    TextLimitExceeded,
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidAnchor => "invalid text anchor flags",
            Self::InvalidRange => "text range is outside the UTF-16 slice",
            Self::TextLimitExceeded => "text exceeds the backend code-unit limit",
        })
    }
}
impl std::error::Error for TextError {}

/// Embedded vector outline family backing a resolved Fira glyph for HD renderers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineFace {
    SansRegular,
    SansBold,
    SansItalic,
    SansBoldItalic,
    MonoRegular,
    MonoBold,
    MonoItalic,
    MonoBoldItalic,
}

/// Immutable, pinned bitmap data. This is not javax.microedition.lcdui.Font.
/// No host font lookup, glyph cache, shaping engine or saved resource is owned.
#[derive(Clone, Copy)]
pub struct BitmapFont {
    fira: Option<fira::Strike>,
    height: u8,
    baseline: u8,
    ppem: u8,
    monospace: bool,
    style: u8,
}

impl std::fmt::Debug for BitmapFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BitmapFont")
            .field("fira", &self.fira.is_some())
            .field("height", &self.height)
            .field("baseline", &self.baseline)
            .field("ppem", &self.ppem)
            .field("monospace", &self.monospace)
            .field("style", &self.style)
            .finish()
    }
}

impl BitmapFont {
    /// Validates the text and anchor, then locates the line in logical screen coordinates.
    pub fn text_origin(
        self,
        units: &[u16],
        position: Point,
        anchor: i32,
        translation: Point,
    ) -> Result<(i64, i64), TextError> {
        let anchor = TextAnchor::try_from(anchor)?;
        let (dx, dy) = anchor.offsets(self.measure(units)?, self);
        Ok((
            i64::from(position.x) + i64::from(translation.x) - dx,
            i64::from(position.y) + i64::from(translation.y) - dy,
        ))
    }

    pub const fn unifont() -> Self {
        Self {
            fira: None,
            height: 16,
            baseline: 14,
            ppem: 14,
            monospace: false,
            style: 0,
        }
    }

    /// The plain medium system font used by LCDUI at QVGA logical resolution.
    pub fn system() -> Self {
        Self::with_appearance(16, false, 0)
    }

    /// Plain medium system font sized for the active logical screen tier.
    pub fn system_for_screen(screen: (u32, u32)) -> Self {
        Self::with_appearance(Self::height_for_screen(screen, 0), false, 0)
    }

    /// Maps a MIDP `Font.SIZE_*` constant (`8`=SMALL, `0`=MEDIUM, `16`=LARGE) to
    /// a deterministic logical line height suited for the guest screen tier.
    pub const fn height_for_screen(screen: (u32, u32), size_code: u8) -> u8 {
        let short = if screen.0 < screen.1 {
            screen.0
        } else {
            screen.1
        };
        let (small, medium, large) = if short <= 144 {
            (10, 12, 16)
        } else if short <= 200 {
            (12, 14, 18)
        } else if short <= 300 {
            (12, 16, 20)
        } else {
            (16, 20, 24)
        };
        match size_code {
            8 => small,
            16 => large,
            _ => medium,
        }
    }

    /// Select a logical strike (`10, 12, 14, 16, 18, 20, 24`). Unrecognized
    /// heights fall back to the 16 px medium strike.
    pub fn with_appearance(height: u8, monospace: bool, style: u8) -> Self {
        let (index, height, baseline, ppem) = fira::size_spec(height);
        Self {
            fira: fira::Strike::new(index, monospace, style),
            height,
            baseline,
            ppem,
            monospace,
            style,
        }
    }

    pub fn height(self) -> u32 {
        u32::from(self.height)
    }

    pub fn baseline(self) -> u32 {
        if self.fira.is_some() {
            u32::from(self.baseline)
        } else {
            self.scale(unifont_native_baseline())
        }
    }

    /// Effective em-size in logical pixels matching the pre-baked Fira strike.
    pub fn ppem(self) -> u32 {
        u32::from(self.ppem)
    }

    /// Advance of one UTF-16 unit, including the font's inter-character space.
    /// C0/C1 controls, surrogate units and absent glyphs use U+FFFD. Pairs are
    /// not combined; tabs/newlines do not move the pen to another position/line.
    pub fn char_width(self, unit: u16) -> u32 {
        self.glyph(unit).advance(self)
    }

    /// Resolves one code unit for renderers that share the CPU layout.
    pub fn glyph_layout(self, unit: u16) -> GlyphLayout {
        let (unit, glyph) = self.resolve_glyph(unit);
        GlyphLayout {
            font: self,
            unit,
            glyph,
        }
    }

    /// Measures literal code-unit order; no kerning, bidi, composition or shaping.
    pub fn measure(self, units: &[u16]) -> Result<u32, TextError> {
        if units.len() > MAX_TEXT_UNITS {
            return Err(TextError::TextLimitExceeded);
        }
        Ok(units.iter().map(|unit| self.char_width(*unit)).sum())
    }

    /// Empty ranges at the end are valid. Only the selected range is measured
    /// against MAX_TEXT_UNITS; invalid bounds cannot partially measure or draw.
    pub fn measure_range(self, units: &[u16], offset: i32, length: i32) -> Result<u32, TextError> {
        self.measure(selected(units, offset, length)?)
    }

    fn scale(self, native: u32) -> u32 {
        native * self.height() / unifont_native_height()
    }

    fn italic_shift(self, row: u32) -> u32 {
        if self.style & 2 != 0 {
            (self.height() - 1 - row) / 6
        } else {
            0
        }
    }

    fn mono_italic_shear(self, row: u32) -> i64 {
        i64::from((self.height().saturating_sub(1).saturating_sub(row)) / 5)
    }

    fn unifont_advance(self, glyph: UnifontGlyph) -> u32 {
        let width = if self.monospace {
            16
        } else {
            u32::from(glyph.width)
        };
        self.scale(width) + u32::from(self.style & 1 != 0) + self.italic_shift(0)
    }

    fn unifont_row_mask(self, glyph: UnifontGlyph, row: u32) -> u32 {
        let native_height = unifont_native_height();
        let r0 = row * native_height / self.height();
        let native = glyph.row_bits(r0 as usize);
        if self.height() == native_height && self.style == 0 && !self.monospace {
            return u32::from(native) << 16;
        }
        let width = self.scale(u32::from(glyph.width));
        let inset = if self.monospace {
            (self.scale(16) - width) / 2
        } else {
            0
        };
        let src_w = u32::from(glyph.width).min(16);
        let r1 = ((row + 1) * native_height / self.height()).min(native_height);
        let skipped_row = (r1 > r0 + 1).then(|| glyph.row_bits((r0 + 1) as usize));
        let next_row = (r1 > r0 + 1 && r1 < native_height).then(|| glyph.row_bits(r1 as usize));
        let mut mask = 0u32;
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
                if (native & (0x8000 >> sc)) != 0 && !left_lit && !right_lit {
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
                mask |= 0x8000_0000 >> x;
            }
        }
        if self.style & 1 != 0 {
            mask |= mask >> 1;
        }
        mask >> (inset + self.italic_shift(row))
    }

    fn glyph(self, unit: u16) -> Glyph {
        self.resolve_glyph(unit).1
    }

    fn resolve_glyph(self, unit: u16) -> (u16, Glyph) {
        let data = unifont_data();
        let replacement = unifont_replacement();
        let unit =
            if unit <= 0x1f || (0x7f..=0x9f).contains(&unit) || (0xd800..=0xdfff).contains(&unit) {
                replacement
            } else {
                unit
            };
        if let Some(strike) = self.fira {
            if let Some(glyph) = strike.glyph(unit) {
                return (unit, Glyph::Fira(glyph));
            }
            let offset = HEADER_BYTES + usize::from(unit) * RECORD_BYTES;
            if data.get(offset).copied().unwrap_or(0) == 0 {
                if let Some(glyph) = strike.glyph(replacement) {
                    return (replacement, Glyph::Fira(glyph));
                }
            }
        }
        let offset = HEADER_BYTES + usize::from(unit) * RECORD_BYTES;
        let unit = if data.get(offset).copied().unwrap_or(0) == 0 {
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

/// The resolved source and logical advance of one glyph. Row masks omit
/// underlines and use a low bit for the glyph cell's leftmost pixel.
#[derive(Clone, Copy)]
pub struct GlyphLayout {
    font: BitmapFont,
    unit: u16,
    glyph: Glyph,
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

    pub fn row_mask(self, row: u32) -> u64 {
        if row >= self.font.height() {
            return 0;
        }
        match self.glyph {
            Glyph::Unifont(glyph) => {
                u64::from(self.font.unifont_row_mask(glyph, row).reverse_bits())
            }
            Glyph::Fira(glyph) => {
                let bits = glyph.row_bits(row as usize);
                let shear = if glyph.italic_shear {
                    self.font.mono_italic_shear(row)
                } else {
                    0
                };
                let shift = glyph.left + shear;
                if shift >= 0 {
                    bits.checked_shl(shift as u32).unwrap_or(0)
                } else {
                    bits.checked_shr((-shift) as u32).unwrap_or(0)
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Unifont(UnifontGlyph),
    Fira(fira::Glyph),
}

impl Glyph {
    fn advance(self, font: BitmapFont) -> u32 {
        match self {
            Self::Unifont(glyph) => font.unifont_advance(glyph),
            Self::Fira(glyph) => glyph.advance,
        }
    }
}

#[derive(Clone, Copy)]
struct UnifontGlyph {
    width: u8,
    rows: &'static [u8],
}

impl UnifontGlyph {
    fn lookup(unit: u16, replacement: u16) -> Self {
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

fn word(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

fn selected(units: &[u16], offset: i32, length: i32) -> Result<&[u16], TextError> {
    let start = usize::try_from(offset).map_err(|_| TextError::InvalidRange)?;
    let count = usize::try_from(length).map_err(|_| TextError::InvalidRange)?;
    let end = start.checked_add(count).ok_or(TextError::InvalidRange)?;
    units.get(start..end).ok_or(TextError::InvalidRange)
}

struct TextAnchor(i32);

impl TryFrom<i32> for TextAnchor {
    type Error = TextError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        let value = if value == 0 { 4 | 16 } else { value };
        if value & !(1 | 4 | 8 | 16 | 32 | 64) != 0
            || !matches!(value & (1 | 4 | 8), 1 | 4 | 8)
            || !matches!(value & (16 | 32 | 64), 16 | 32 | 64)
        {
            return Err(TextError::InvalidAnchor);
        }
        Ok(Self(value))
    }
}

impl TextAnchor {
    fn offsets(&self, width: u32, font: BitmapFont) -> (i64, i64) {
        let x = match self.0 & (1 | 4 | 8) {
            1 => width / 2,
            8 => width,
            _ => 0,
        };
        let y = match self.0 & (16 | 32 | 64) {
            32 => font.height(),
            64 => font.baseline(),
            _ => 0,
        };
        (i64::from(x), i64::from(y))
    }
}

impl Graphics<'_> {
    /// Draws with the explicit font and current color, translation and clip.
    /// Text anchors use LEFT/HCENTER/RIGHT and TOP/BASELINE/BOTTOM; zero means
    /// TOP|LEFT. VCENTER is invalid. All validation precedes destination writes.
    /// No font is installed in GraphicsState and no runtime buffer is allocated.
    pub fn draw_text(
        &mut self,
        font: BitmapFont,
        units: &[u16],
        position: Point,
        anchor: i32,
    ) -> Result<(), TextError> {
        let (mut x, y) = font.text_origin(units, position, anchor, self.state.translation)?;
        let clip = self.state.clip;
        let base_alpha = self.state.alpha();
        if units.is_empty() || clip.width == 0 || clip.height == 0 || base_alpha == 0 {
            return Ok(());
        }
        let top = y.max(i64::from(clip.origin.y));
        let bottom =
            (y + i64::from(font.height())).min(i64::from(clip.origin.y) + i64::from(clip.height));
        if top >= bottom {
            return Ok(());
        }
        let left = i64::from(clip.origin.x);
        let right = left + i64::from(clip.width);
        let stride = self.target.dimensions().0 as usize;
        let color = self.state.color;
        let rgb = color & 0x00ff_ffff;
        let pixels = self.target.pixels_mut_preserving_opacity();
        let underline = (font.style & 4 != 0).then(|| y + i64::from(font.baseline()));
        for unit in units {
            // Allow glyphs with negative left bearings just past the right clip edge to draw.
            if x >= right + 16 {
                break;
            }
            let glyph = font.glyph(*unit);
            let advance = i64::from(glyph.advance(font));
            let end = x + advance;
            match glyph {
                Glyph::Fira(glyph) => {
                    let max_shear = if glyph.italic_shear {
                        font.mono_italic_shear(0)
                    } else {
                        0
                    };
                    let ink_start = x + glyph.left;
                    let ink_end = ink_start + glyph.width + max_shear;
                    let (start, stop) = if underline.is_some() {
                        (ink_start.min(x), ink_end.max(end))
                    } else {
                        (ink_start, ink_end)
                    };
                    let first = start.max(left);
                    let last = stop.min(right);
                    if first < last {
                        for row in top..bottom {
                            let rel_row = (row - y) as u32;
                            let shear = if glyph.italic_shear {
                                font.mono_italic_shear(rel_row)
                            } else {
                                0
                            };
                            let row_start = x + glyph.left + shear;
                            let row_end = row_start + glyph.width;
                            let is_underline = underline == Some(row);
                            let row_base = row as usize * stride;
                            for column in first..last {
                                let coverage = if is_underline && (x..end).contains(&column) {
                                    255
                                } else if (row_start..row_end).contains(&column) {
                                    glyph.alpha(rel_row as usize, (column - row_start) as usize)
                                } else {
                                    0
                                };
                                if coverage != 0 {
                                    let alpha =
                                        (u32::from(coverage) * u32::from(base_alpha) + 127) / 255;
                                    if alpha != 0 {
                                        let index = row_base + column as usize;
                                        pixels[index] =
                                            source_over(rgb | (alpha << 24), pixels[index]);
                                    }
                                }
                            }
                        }
                    }
                }
                Glyph::Unifont(glyph) => {
                    let first = x.max(left);
                    let last = end.min(right);
                    if first < last {
                        for row in top..bottom {
                            let mask = u64::from(
                                font.unifont_row_mask(glyph, (row - y) as u32)
                                    .reverse_bits(),
                            );
                            let is_underline = underline == Some(row);
                            let row_base = row as usize * stride;
                            for column in first..last {
                                if is_underline || (mask & (1u64 << (column - x)) != 0) {
                                    let index = row_base + column as usize;
                                    pixels[index] = source_over(color, pixels[index]);
                                }
                            }
                        }
                    }
                }
            }
            x = end;
        }
        Ok(())
    }

    pub fn draw_text_range(
        &mut self,
        font: BitmapFont,
        units: &[u16],
        offset: i32,
        length: i32,
        position: Point,
        anchor: i32,
    ) -> Result<(), TextError> {
        self.draw_text(font, selected(units, offset, length)?, position, anchor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_tier_heights_match_historical_handset_ladder() {
        for (screen, expected) in [
            ((128, 128), (10, 12, 16)),
            ((128, 160), (10, 12, 16)),
            ((176, 208), (12, 14, 18)),
            ((176, 220), (12, 14, 18)),
            ((240, 320), (12, 16, 20)),
            ((320, 240), (12, 16, 20)),
            ((360, 640), (16, 20, 24)),
        ] {
            assert_eq!(
                (
                    BitmapFont::height_for_screen(screen, 8),
                    BitmapFont::height_for_screen(screen, 0),
                    BitmapFont::height_for_screen(screen, 16),
                ),
                expected,
                "unexpected size ladder for screen {screen:?}"
            );
        }
    }

    #[test]
    fn downscaled_12px_font_preserves_thin_strokes_in_t_equals_and_w() {
        let small = BitmapFont {
            height: 12,
            ..BitmapFont::unifont()
        };

        // 't' must keep its vertical stem and crossbar across multiple rows/cols.
        let t_glyph = UnifontGlyph::lookup(u16::from(b't'), 0xfffd);
        let t_rows: Vec<u32> = (0..12)
            .map(|r| small.unifont_row_mask(t_glyph, r))
            .collect();
        let lit_rows = t_rows.iter().filter(|&&m| m != 0).count();
        assert!(
            lit_rows >= 7,
            "expected intact 't' stem, got {lit_rows} lit rows"
        );
        assert!(
            t_rows.iter().any(|m| m.count_ones() >= 4),
            "expected intact 't' crossbar"
        );

        // '=' must keep both horizontal bars (both fall on dropped 16->12 rows under naive scaling).
        let eq_glyph = UnifontGlyph::lookup(u16::from(b'='), 0xfffd);
        let eq_lit_rows = (0..12)
            .filter(|&r| small.unifont_row_mask(eq_glyph, r) != 0)
            .count();
        assert_eq!(
            eq_lit_rows, 2,
            "expected both '=' bars to survive 12px downscaling"
        );

        // 'w' must preserve all three upward strokes inside its body (rows 6..=9).
        let w_glyph = UnifontGlyph::lookup(u16::from(b'w'), 0xfffd);
        assert!(small.unifont_row_mask(w_glyph, 6).count_ones() >= 3);
    }
}
