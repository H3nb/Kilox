// SPDX-License-Identifier: MPL-2.0

use kilox_host::MAX_PIXELS;

/// Uncompressed indexed BMP texture. Rows are read in guest texture order (top to bottom).
pub struct Bitmap<'a> {
    width: usize,
    height: usize,
    stride: usize,
    bottom_up: bool,
    palette: &'a [i8],
    pixels: &'a [i8],
}

impl<'a> Bitmap<'a> {
    pub fn parse(data: &'a [i8]) -> Option<Self> {
        if data.first_chunk::<2>()? != &[b'B' as i8, b'M' as i8]
            || word::<2>(data, 26)? != [1, 0]
            || word::<2>(data, 28)? != [8, 0]
            || word::<4>(data, 30)? != [0; 4]
        {
            return None;
        }
        let header = u32::from_le_bytes(word(data, 14)?) as usize;
        if header < 40 {
            return None;
        }
        let width = usize::try_from(i32::from_le_bytes(word(data, 18)?)).ok()?;
        let signed_height = i32::from_le_bytes(word(data, 22)?);
        let height = signed_height.unsigned_abs() as usize;
        let count = width.checked_mul(height)?;
        if count == 0 || count > MAX_PIXELS {
            return None;
        }
        let stride = (width.checked_add(3)?) & !3;
        let offset = u32::from_le_bytes(word(data, 10)?) as usize;
        let palette_start = 14usize.checked_add(header)?;
        let colors = u32::from_le_bytes(word(data, 46)?) as usize;
        let colors = if colors == 0 { 256 } else { colors };
        let palette_end = palette_start.checked_add(colors.checked_mul(4)?)?;
        if colors > 256 {
            return None;
        }
        let pixel_len = stride.checked_mul(height)?;
        let offset = if offset >= palette_end {
            offset
        } else if header == 40
            && offset == palette_start
            && colors == 256
            && data.len() == palette_end.checked_add(pixel_len)?
        {
            // Some MIDlets encode the palette offset in bfOffBits. For a full, contiguous
            // palette followed by exactly one pixel plane, the pixel offset is unambiguous.
            palette_end
        } else {
            return None;
        };
        let palette = data.get(palette_start..palette_end)?;
        let pixels = data.get(offset..offset.checked_add(pixel_len)?)?;
        if colors != 256
            && pixels
                .chunks_exact(stride)
                .any(|row| row[..width].iter().any(|&i| usize::from(i as u8) >= colors))
        {
            return None;
        }
        Some(Self {
            width,
            height,
            stride,
            bottom_up: signed_height > 0,
            palette,
            pixels,
        })
    }

    /// Fast O(1) header-only dimension reader for already-validated BMP textures.
    pub fn header_dimensions(data: &'a [i8]) -> Option<(u32, u32)> {
        if data.first_chunk::<2>()? != &[b'B' as i8, b'M' as i8]
            || word::<2>(data, 26)? != [1, 0]
            || word::<2>(data, 28)? != [8, 0]
            || word::<4>(data, 30)? != [0; 4]
        {
            return None;
        }
        let header = u32::from_le_bytes(word(data, 14)?) as usize;
        if header < 40 {
            return None;
        }
        let width = usize::try_from(i32::from_le_bytes(word(data, 18)?)).ok()?;
        let height = i32::from_le_bytes(word(data, 22)?).unsigned_abs() as usize;
        let count = width.checked_mul(height)?;
        if count == 0 || count > MAX_PIXELS {
            return None;
        }
        Some((width as u32, height as u32))
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    pub fn rgba(&self, color_key: bool) -> Vec<u8> {
        let colors = self.palette.as_chunks::<4>().0;
        let mut rgba = Vec::with_capacity(self.width * self.height * 4);
        for y in 0..self.height {
            let row = if self.bottom_up {
                self.height - 1 - y
            } else {
                y
            };
            let start = row * self.stride;
            for &index in &self.pixels[start..start + self.width] {
                let index = index as u8;
                if index == 0 {
                    rgba.extend([0, 0, 0, if color_key { 0 } else { 255 }]);
                } else {
                    let [b, g, r, _] = colors[usize::from(index)].map(|v| v as u8);
                    rgba.extend([r, g, b, 255]);
                }
            }
        }
        rgba
    }
}

fn word<const N: usize>(data: &[i8], offset: usize) -> Option<[u8; N]> {
    let bytes: &[i8; N] = data.get(offset..offset + N)?.try_into().ok()?;
    Some(bytes.map(|byte| byte as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_bmp(
        width: i32,
        height: i32,
        bpp: u16,
        compression: u32,
        palette: &[[u8; 4]],
        pixels: &[u8],
    ) -> Vec<i8> {
        let header_size = 40u32;
        let offset = 14 + header_size as usize + palette.len() * 4;
        let total_size = offset + pixels.len();
        let mut buf = vec![0u8; total_size];
        buf[0] = b'B';
        buf[1] = b'M';
        buf[2..6].copy_from_slice(&(total_size as u32).to_le_bytes());
        buf[10..14].copy_from_slice(&(offset as u32).to_le_bytes());
        buf[14..18].copy_from_slice(&header_size.to_le_bytes());
        buf[18..22].copy_from_slice(&width.to_le_bytes());
        buf[22..26].copy_from_slice(&height.to_le_bytes());
        buf[26..28].copy_from_slice(&1u16.to_le_bytes());
        buf[28..30].copy_from_slice(&bpp.to_le_bytes());
        buf[30..34].copy_from_slice(&compression.to_le_bytes());
        buf[46..50].copy_from_slice(&(palette.len() as u32).to_le_bytes());
        for (i, &[b, g, r, a]) in palette.iter().enumerate() {
            let at = 54 + i * 4;
            buf[at..at + 4].copy_from_slice(&[b, g, r, a]);
        }
        buf[offset..].copy_from_slice(pixels);
        buf.into_iter().map(|b| b as i8).collect()
    }

    #[test]
    fn index_zero_is_forced_black_for_both_opaque_and_keyed_modes() {
        // Palette[0] is non-black magenta; palette[1] is black (0,0,0); palette[2] is red.
        let palette = [
            [255, 0, 255, 0], // BGRX magenta at index 0
            [0, 0, 0, 0],     // BGRX black at index 1
            [0, 0, 255, 0],   // BGRX red at index 2
        ];
        // 3x2 bottom-up BMP: stride = 4 (1 padding byte per row).
        // Bottom file row (y=1): [0, 1, 2, pad], top file row (y=0): [2, 0, 1, pad].
        let pixels = [0, 1, 2, 99, 2, 0, 1, 99];
        let bmp_bu = make_bmp(3, 2, 8, 0, &palette, &pixels);
        let parsed = Bitmap::parse(&bmp_bu).expect("valid 3x2 bottom-up BMP");
        assert_eq!(parsed.dimensions(), (3, 2));

        let opaque = parsed.rgba(false);
        // Row 0 (top): index 2 (red), index 0 (forced black, alpha 255), index 1 (black, alpha 255)
        assert_eq!(&opaque[..12], &[255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
        // Row 1 (bottom): index 0 (forced black, alpha 255), index 1 (black, alpha 255), index 2 (red)
        assert_eq!(&opaque[12..], &[0, 0, 0, 255, 0, 0, 0, 255, 255, 0, 0, 255]);

        let keyed = parsed.rgba(true);
        // Index 0 -> alpha 0; index 1 (also black RGB!) -> stays alpha 255!
        assert_eq!(&keyed[..12], &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 255]);
        assert_eq!(&keyed[12..], &[0, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 255]);

        // Top-down BMP (negative height) flips row order.
        let bmp_td = make_bmp(3, -2, 8, 0, &palette, &pixels);
        let parsed_td = Bitmap::parse(&bmp_td).expect("valid 3x2 top-down BMP");
        let td_keyed = parsed_td.rgba(true);
        assert_eq!(&td_keyed[..12], &[0, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn accepts_256x256_and_rejects_24bit_rle_or_truncated() {
        let palette = [[0u8; 4]; 256];
        let pixels = vec![1u8; 256 * 256];
        let valid_256 = make_bmp(256, 256, 8, 0, &palette, &pixels);
        assert_eq!(
            Bitmap::parse(&valid_256).map(|b| b.dimensions()),
            Some((256, 256))
        );

        // 24-bit rejected
        let bmp_24 = make_bmp(2, 2, 24, 0, &[], &[0u8; 16]);
        assert!(Bitmap::parse(&bmp_24).is_none());

        // RLE8 (compression = 1) rejected
        let bmp_rle = make_bmp(2, 2, 8, 1, &palette[..4], &[0u8; 8]);
        assert!(Bitmap::parse(&bmp_rle).is_none());

        // Truncated rejected
        assert!(Bitmap::parse(&valid_256[..valid_256.len() - 1]).is_none());
    }
}
