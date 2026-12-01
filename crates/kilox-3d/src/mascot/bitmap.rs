// SPDX-License-Identifier: GPL-3.0-only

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
