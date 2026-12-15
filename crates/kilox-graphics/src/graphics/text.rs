// SPDX-License-Identifier: GPL-3.0-only
//! Bitmap text rendering independent of guest Font identity and saved state.
//! Layout uses MIDP 2.0 Font metrics and Graphics text-anchor contracts. Literal
//! UTF-16 traversal and control/fallback behavior below are project policy,
//! not a guest language-layout contract. Font data retains upstream licensing.

use super::{source_over, Graphics};
use crate::surface::Point;

mod fira;
mod metrics;

#[cfg(test)]
use metrics::UnifontGlyph;
use metrics::{selected, unifont_native_baseline, Glyph};
pub use metrics::{GlyphLayout, MAX_TEXT_UNITS};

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

/// Minimum and maximum logical pixel heights supported by [`BitmapFont`].
pub const MIN_FONT_HEIGHT: u8 = fira::MIN_FONT_HEIGHT;
pub const MAX_FONT_HEIGHT: u8 = fira::MAX_FONT_HEIGHT;

/// Immutable, pinned bitmap data. This is not javax.microedition.lcdui.Font.
/// No host font lookup, glyph cache, shaping engine or saved resource is owned.
#[derive(Clone, Copy)]
pub struct BitmapFont {
    fira: Option<fira::Strike>,
    fira_height: u8,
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
            .field("fira_height", &self.fira_height)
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
            fira_height: 16,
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

    /// Select a logical strike for any pixel height in `6..=64` (clamped).
    /// Pre-baked Fira heights (`10, 12, 14, 16, 18, 20, 24`) render bit-exact;
    /// other heights scale the nearest larger (or largest) strike deterministically.
    pub fn with_appearance(height: u8, monospace: bool, style: u8) -> Self {
        let (index, fira_height, height, baseline, ppem) = fira::size_spec(height);
        Self {
            fira: fira::Strike::new(index, monospace, style),
            fira_height,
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
                .clamp(1, self.height().saturating_sub(1).max(1))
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
        let color = font.apply_light_alpha(self.state.color);
        let base_alpha = (color >> 24) as u8;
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
        let rgb = color & 0x00ff_ffff;
        let pixels = self.target.pixels_mut_preserving_opacity();
        let underline = (font.style & 4 != 0).then(|| y + i64::from(font.baseline()));
        let margin = i64::from(font.height()).max(16);
        for unit in units {
            // Allow glyphs with negative left bearings just past the right clip edge to draw.
            if x >= right + margin {
                break;
            }
            let glyph = font.glyph(*unit);
            let advance = i64::from(glyph.advance(font));
            let end = x + advance;
            match glyph {
                Glyph::Fira(glyph) => {
                    let (glyph_left, glyph_width) = font.fira_bounds(glyph);
                    let max_shear = if glyph.italic_shear {
                        font.mono_italic_shear(0)
                    } else {
                        0
                    };
                    let ink_start = x + glyph_left;
                    let ink_end = ink_start + glyph_width + max_shear;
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
                            let row_start = x + glyph_left + shear;
                            let row_end = row_start + glyph_width;
                            let is_underline = underline == Some(row);
                            let row_base = row as usize * stride;
                            for column in first..last {
                                let coverage = if is_underline && (x..end).contains(&column) {
                                    255
                                } else if (row_start..row_end).contains(&column) {
                                    font.fira_alpha(glyph, glyph_width, rel_row, column - row_start)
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
                            let mask = font.unifont_row_mask(glyph, (row - y) as u32);
                            let is_underline = underline == Some(row);
                            let row_base = row as usize * stride;
                            for column in first..last {
                                let col = (column - x) as u32;
                                if is_underline || (col < 128 && (mask & (1u128 << col) != 0)) {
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
        let t_rows: Vec<u128> = (0..12)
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
