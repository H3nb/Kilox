// SPDX-License-Identifier: MPL-2.0
//! Nokia UI `DirectGraphics` byte pixel formats (`TYPE_BYTE_*`), decoded and
//! encoded directly against guest `byte[]` slices with atomic bounds checks.

use super::nokia::{Manipulation, NokiaError};
use super::{Graphics, GraphicsError, Region, RgbLayout};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BytePixelFormat {
    Gray1Vertical,
    Gray1,
    Gray2,
    Gray4,
    Gray8,
    Rgb332,
}

impl TryFrom<i32> for BytePixelFormat {
    type Error = NokiaError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            -1 => Ok(Self::Gray1Vertical),
            1 => Ok(Self::Gray1),
            2 => Ok(Self::Gray2),
            4 => Ok(Self::Gray4),
            8 => Ok(Self::Gray8),
            332 => Ok(Self::Rgb332),
            _ => Err(NokiaError::UnsupportedFormat),
        }
    }
}

/// Optional destination for `DirectGraphics.getPixels(byte[], byte[], ...)`.
pub enum ByteMaskDest<'a> {
    None,
    Separate(&'a mut [i8]),
    /// Guest passed the same `byte[]` object for both `pixels` and `transparencyMask`.
    Aliased,
}

impl Graphics<'_> {
    /// Atomically validates `pixels` and optional `transparency_mask` before
    /// compositing directly onto the target without intermediate allocations.
    pub fn draw_nokia_byte_pixels(
        &mut self,
        pixels: &[i8],
        transparency_mask: Option<&[i8]>,
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: BytePixelFormat,
    ) -> Result<(), NokiaError> {
        if region.width < 0 || region.height < 0 {
            return Err(GraphicsError::InvalidRegion.into());
        }
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        validate_byte_layout(
            pixels.len(),
            transparency_mask.map(<[i8]>::len),
            layout,
            region.width,
            region.height,
            format,
        )?;
        self.blit_nokia_decoded(region, manipulation, |sx, sy| {
            decode_byte_pixel(pixels, transparency_mask, layout, sx, sy, format)
        })
    }

    /// Atomically validates bounds and writes packed byte pixels (and optional
    /// transparency mask) directly into guest arrays.
    pub fn read_nokia_byte_pixels(
        &self,
        pixels: &mut [i8],
        mut mask: ByteMaskDest<'_>,
        layout: RgbLayout,
        region: Region,
        format: BytePixelFormat,
    ) -> Result<(), NokiaError> {
        let (origin_x, origin_y) = self.validate_read_region(region)?;
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        let mask_len = match &mask {
            ByteMaskDest::None => None,
            ByteMaskDest::Separate(buf) => Some(buf.len()),
            ByteMaskDest::Aliased => Some(pixels.len()),
        };
        validate_byte_layout(
            pixels.len(),
            mask_len,
            layout,
            region.width,
            region.height,
            format,
        )?;
        let stride = self.target.dimensions().0 as usize;
        let surface_pixels = self.target.pixels();
        for row in 0..region.height as u32 {
            let src_row = (origin_y + row as usize) * stride + origin_x;
            for col in 0..region.width as u32 {
                let px = surface_pixels[src_row + col as usize];
                encode_byte_pixel(pixels, &mut mask, layout, col, row, px, format);
            }
        }
        Ok(())
    }
}

fn validate_byte_layout(
    pixels_len: usize,
    mask_len: Option<usize>,
    layout: RgbLayout,
    width: i32,
    height: i32,
    format: BytePixelFormat,
) -> Result<(), GraphicsError> {
    let limit = mask_len.map_or(pixels_len, |m| pixels_len.min(m)) as i64;
    if format == BytePixelFormat::Gray1Vertical {
        let bands = (i64::from(height) + 7) >> 3;
        if bands <= 0 {
            return Ok(());
        }
        // `row_start(band)` is linear in `band`, so its extrema occur at the first and last bands.
        for band in [0, bands - 1] {
            let row_start = i64::from(layout.offset)
                .checked_add(
                    band.checked_mul(i64::from(layout.scanlength))
                        .ok_or(GraphicsError::ArrayBounds)?,
                )
                .ok_or(GraphicsError::ArrayBounds)?;
            let row_end = row_start
                .checked_add(i64::from(width) - 1)
                .ok_or(GraphicsError::ArrayBounds)?;
            if row_start < 0 || row_end >= limit {
                return Err(GraphicsError::ArrayBounds);
            }
        }
        return Ok(());
    }
    let shift = match format {
        BytePixelFormat::Gray1 => 3,
        BytePixelFormat::Gray2 => 2,
        BytePixelFormat::Gray4 => 1,
        BytePixelFormat::Gray8 | BytePixelFormat::Rgb332 | BytePixelFormat::Gray1Vertical => 0,
    };
    let rows = i64::from(height);
    if rows <= 0 {
        return Ok(());
    }
    // `first_pos(row)` is linear in `row`, so checking row 0 and row `height - 1`
    // covers the exact minimum and maximum accessed byte indices in O(1).
    for row in [0, rows - 1] {
        let first_pos = i64::from(layout.offset)
            .checked_add(
                row.checked_mul(i64::from(layout.scanlength))
                    .ok_or(GraphicsError::ArrayBounds)?,
            )
            .ok_or(GraphicsError::ArrayBounds)?;
        let last_pos = first_pos
            .checked_add(i64::from(width) - 1)
            .ok_or(GraphicsError::ArrayBounds)?;
        if first_pos < 0 || last_pos < 0 {
            return Err(GraphicsError::ArrayBounds);
        }
        let first_byte = first_pos >> shift;
        let last_byte = last_pos >> shift;
        if first_byte < 0 || last_byte >= limit {
            return Err(GraphicsError::ArrayBounds);
        }
    }
    Ok(())
}

fn decode_byte_pixel(
    pixels: &[i8],
    mask: Option<&[i8]>,
    layout: RgbLayout,
    col: u32,
    row: u32,
    format: BytePixelFormat,
) -> u32 {
    match format {
        BytePixelFormat::Gray8 | BytePixelFormat::Rgb332 => {
            let idx = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let b = pixels[idx] as u8 as u32;
            let rgb = if format == BytePixelFormat::Gray8 {
                (b << 16) | (b << 8) | b
            } else {
                let r = (((b >> 5) & 7) * 255 + 3) / 7;
                let g = (((b >> 2) & 7) * 255 + 3) / 7;
                let bl = ((b & 3) * 255 + 1) / 3;
                (r << 16) | (g << 8) | bl
            };
            let a = mask.map_or(0xff, |m| m[idx] as u8 as u32);
            (a << 24) | rgb
        }
        BytePixelFormat::Gray1 => {
            let bit_pos = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let byte_idx = bit_pos >> 3;
            let bit_mask = 1u8 << (7 - (bit_pos & 7));
            let rgb = if (pixels[byte_idx] as u8 & bit_mask) != 0 {
                0x0000_0000
            } else {
                0x00ff_ffff
            };
            let a = if mask.is_none_or(|m| (m[byte_idx] as u8 & bit_mask) != 0) {
                0xff
            } else {
                0x00
            };
            (a << 24) | rgb
        }
        BytePixelFormat::Gray1Vertical => {
            let band = i64::from(row >> 3);
            let bit_mask = 1u8 << (row & 7);
            let byte_idx = (i64::from(layout.offset)
                + band * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let rgb = if (pixels[byte_idx] as u8 & bit_mask) != 0 {
                0x0000_0000
            } else {
                0x00ff_ffff
            };
            let a = if mask.is_none_or(|m| (m[byte_idx] as u8 & bit_mask) != 0) {
                0xff
            } else {
                0x00
            };
            (a << 24) | rgb
        }
        BytePixelFormat::Gray2 => {
            let pix_pos = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let byte_idx = pix_pos >> 2;
            let shift = 6 - ((pix_pos & 3) << 1);
            let v = ((pixels[byte_idx] as u8) >> shift) & 3;
            let gray = u32::from(v) * 85;
            let rgb = (gray << 16) | (gray << 8) | gray;
            let a = mask.map_or(0xff, |m| u32::from(((m[byte_idx] as u8) >> shift) & 3) * 85);
            (a << 24) | rgb
        }
        BytePixelFormat::Gray4 => {
            let pix_pos = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let byte_idx = pix_pos >> 1;
            let shift = if (pix_pos & 1) == 0 { 4 } else { 0 };
            let v = ((pixels[byte_idx] as u8) >> shift) & 0x0f;
            let gray = u32::from(v) * 17;
            let rgb = (gray << 16) | (gray << 8) | gray;
            let a = mask.map_or(0xff, |m| {
                u32::from(((m[byte_idx] as u8) >> shift) & 0x0f) * 17
            });
            (a << 24) | rgb
        }
    }
}

fn encode_byte_pixel(
    pixels: &mut [i8],
    mask: &mut ByteMaskDest<'_>,
    layout: RgbLayout,
    col: u32,
    row: u32,
    px: u32,
    format: BytePixelFormat,
) {
    let r = (px >> 16) & 0xff;
    let g = (px >> 8) & 0xff;
    let bl = px & 0xff;
    let alpha = (px >> 24) & 0xff;
    let gray = (r + g + bl) / 3;

    let write_masked = |buf: &mut [i8], idx: usize, clear: u8, val: u8| {
        buf[idx] = ((buf[idx] as u8 & clear) | val) as i8;
    };

    match format {
        BytePixelFormat::Gray8 | BytePixelFormat::Rgb332 => {
            let idx = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let val = if format == BytePixelFormat::Gray8 {
                gray as u8
            } else {
                let r3 = (r * 7 + 127) / 255;
                let g3 = (g * 7 + 127) / 255;
                let b2 = (bl * 3 + 127) / 255;
                ((r3 << 5) | (g3 << 2) | b2) as u8
            };
            pixels[idx] = val as i8;
            match mask {
                ByteMaskDest::None => {}
                ByteMaskDest::Separate(m) => m[idx] = alpha as i8,
                ByteMaskDest::Aliased => pixels[idx] = alpha as i8,
            }
        }
        BytePixelFormat::Gray1 | BytePixelFormat::Gray1Vertical => {
            let (byte_idx, bit_mask) = if format == BytePixelFormat::Gray1 {
                let bit_pos = (i64::from(layout.offset)
                    + i64::from(row) * i64::from(layout.scanlength)
                    + i64::from(col)) as usize;
                (bit_pos >> 3, 1u8 << (7 - (bit_pos & 7)))
            } else {
                let band = i64::from(row >> 3);
                let byte_idx = (i64::from(layout.offset)
                    + band * i64::from(layout.scanlength)
                    + i64::from(col)) as usize;
                (byte_idx, 1u8 << (row & 7))
            };
            let px_val = if gray < 128 { bit_mask } else { 0 };
            write_masked(pixels, byte_idx, !bit_mask, px_val);
            let m_val = if alpha >= 128 { bit_mask } else { 0 };
            match mask {
                ByteMaskDest::None => {}
                ByteMaskDest::Separate(m) => write_masked(m, byte_idx, !bit_mask, m_val),
                ByteMaskDest::Aliased => write_masked(pixels, byte_idx, !bit_mask, m_val),
            }
        }
        BytePixelFormat::Gray2 => {
            let pix_pos = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let byte_idx = pix_pos >> 2;
            let shift = 6 - ((pix_pos & 3) << 1);
            let clear = !(3u8 << shift);
            let v = ((gray * 3 + 127) / 255) as u8;
            write_masked(pixels, byte_idx, clear, v << shift);
            let a = ((alpha * 3 + 127) / 255) as u8;
            match mask {
                ByteMaskDest::None => {}
                ByteMaskDest::Separate(m) => write_masked(m, byte_idx, clear, a << shift),
                ByteMaskDest::Aliased => write_masked(pixels, byte_idx, clear, a << shift),
            }
        }
        BytePixelFormat::Gray4 => {
            let pix_pos = (i64::from(layout.offset)
                + i64::from(row) * i64::from(layout.scanlength)
                + i64::from(col)) as usize;
            let byte_idx = pix_pos >> 1;
            let shift = if (pix_pos & 1) == 0 { 4 } else { 0 };
            let clear = !(0x0fu8 << shift);
            let v = ((gray * 15 + 127) / 255) as u8;
            write_masked(pixels, byte_idx, clear, v << shift);
            let a = ((alpha * 15 + 127) / 255) as u8;
            match mask {
                ByteMaskDest::None => {}
                ByteMaskDest::Separate(m) => write_masked(m, byte_idx, clear, a << shift),
                ByteMaskDest::Aliased => write_masked(pixels, byte_idx, clear, a << shift),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_byte_layout_rejects_huge_height_in_constant_time() {
        let layout = RgbLayout {
            offset: 0,
            scanlength: 1,
        };
        assert_eq!(
            validate_byte_layout(1, None, layout, 1, i32::MAX, BytePixelFormat::Gray8),
            Err(GraphicsError::ArrayBounds)
        );
        assert_eq!(
            validate_byte_layout(1, None, layout, 1, i32::MAX, BytePixelFormat::Gray1Vertical),
            Err(GraphicsError::ArrayBounds)
        );
    }
}
