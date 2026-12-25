// SPDX-License-Identifier: MPL-2.0
//! Unified bounded decoding for PNG, JPEG, and GIF images into straight ARGB.

use super::{PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES};
use crate::surface::{Surface, SurfaceAlpha, SurfaceError, MAX_PIXELS};
use std::io::{Cursor, Read};

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const JPEG_MAGIC: &[u8; 2] = &[0xff, 0xd8];
const GIF87A_MAGIC: &[u8; 6] = b"GIF87a";
const GIF89A_MAGIC: &[u8; 6] = b"GIF89a";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EncodedFormat {
    Png,
    Jpeg,
    Gif,
}

fn detect_format(data: &[u8]) -> Option<EncodedFormat> {
    if data.starts_with(PNG_MAGIC) {
        Some(EncodedFormat::Png)
    } else if data.starts_with(JPEG_MAGIC) {
        Some(EncodedFormat::Jpeg)
    } else if data.starts_with(GIF87A_MAGIC) || data.starts_with(GIF89A_MAGIC) {
        Some(EncodedFormat::Gif)
    } else {
        None
    }
}

fn validate_dimensions(width: u32, height: u32) -> Result<(u32, u32), PngDecodeError> {
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(PngDecodeError::InvalidData);
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS as u64 {
        return Err(PngDecodeError::LimitsExceeded);
    }
    Ok((width, height))
}

fn surface_error(error: SurfaceError) -> PngDecodeError {
    match error {
        SurfaceError::AllocationFailed => PngDecodeError::AllocationFailed,
        SurfaceError::InvalidDimensions | SurfaceError::InvalidPixelCount | _ => {
            PngDecodeError::DecoderInvariant
        }
    }
}

fn jpeg_dimensions(data: &[u8]) -> Result<(u32, u32), PngDecodeError> {
    if data.len() > MAX_ENCODED_PNG_BYTES {
        return Err(PngDecodeError::LimitsExceeded);
    }
    RasterImage::jpeg_dimensions_from_reader(Cursor::new(data))
}

fn read_jpeg_dimensions(
    decoder: &mut jpeg_decoder::Decoder<impl Read>,
) -> Result<(u32, u32), PngDecodeError> {
    decoder
        .read_info()
        .map_err(|_| PngDecodeError::InvalidData)?;
    let info = decoder.info().ok_or(PngDecodeError::InvalidData)?;
    validate_dimensions(u32::from(info.width), u32::from(info.height))
}

fn decode_jpeg(reader: impl Read) -> Result<RasterImage, PngDecodeError> {
    let mut decoder = jpeg_decoder::Decoder::new(reader);
    let (width, height) = read_jpeg_dimensions(&mut decoder)?;
    let raw = decoder.decode().map_err(|_| PngDecodeError::InvalidData)?;
    let info = decoder.info().ok_or(PngDecodeError::DecoderInvariant)?;
    if (u32::from(info.width), u32::from(info.height)) != (width, height) {
        return Err(PngDecodeError::DecoderInvariant);
    }
    let count = width as usize * height as usize;
    let mut surface = Surface::new(width, height, 0).map_err(surface_error)?;
    let dst = surface.pixels_mut();
    match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            if raw.len() != count {
                return Err(PngDecodeError::DecoderInvariant);
            }
            for (&g, px) in raw.iter().zip(dst.iter_mut()) {
                let g = u32::from(g);
                *px = 0xff00_0000 | (g << 16) | (g << 8) | g;
            }
        }
        jpeg_decoder::PixelFormat::L16 => {
            if raw.len() != count * 2 {
                return Err(PngDecodeError::DecoderInvariant);
            }
            for (chunk, px) in raw.as_chunks::<2>().0.iter().zip(dst.iter_mut()) {
                let g = u32::from(chunk[0]);
                *px = 0xff00_0000 | (g << 16) | (g << 8) | g;
            }
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            if raw.len() != count * 3 {
                return Err(PngDecodeError::DecoderInvariant);
            }
            for (chunk, px) in raw.as_chunks::<3>().0.iter().zip(dst.iter_mut()) {
                *px = 0xff00_0000
                    | (u32::from(chunk[0]) << 16)
                    | (u32::from(chunk[1]) << 8)
                    | u32::from(chunk[2]);
            }
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            if raw.len() != count * 4 {
                return Err(PngDecodeError::DecoderInvariant);
            }
            for (chunk, px) in raw.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
                // Adobe APP14 CMYK bytes are inverted (255 = 0% ink).
                let c = u32::from(chunk[0]);
                let m = u32::from(chunk[1]);
                let y = u32::from(chunk[2]);
                let k = u32::from(chunk[3]);
                let r = (c * k + 127) / 255;
                let g = (m * k + 127) / 255;
                let b = (y * k + 127) / 255;
                *px = 0xff00_0000 | (r << 16) | (g << 8) | b;
            }
        }
    }
    surface.set_alpha_class(SurfaceAlpha::Opaque);
    Ok(RasterImage::from_surface(surface, false))
}

fn gif_dimensions(data: &[u8]) -> Result<(u32, u32), PngDecodeError> {
    if data.len() > MAX_ENCODED_PNG_BYTES {
        return Err(PngDecodeError::LimitsExceeded);
    }
    let header = data.get(..10).ok_or(PngDecodeError::InvalidData)?;
    let width = u32::from(u16::from_le_bytes([header[6], header[7]]));
    let height = u32::from(u16::from_le_bytes([header[8], header[9]]));
    validate_dimensions(width, height)
}

fn from_gif(data: &[u8]) -> Result<RasterImage, PngDecodeError> {
    let (width, height) = gif_dimensions(data)?;
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    if let Some(limit) = std::num::NonZeroU64::new(32 * 1024 * 1024) {
        options.set_memory_limit(gif::MemoryLimit::Bytes(limit));
    }
    let mut decoder = options
        .read_info(Cursor::new(data))
        .map_err(|_| PngDecodeError::InvalidData)?;
    let frame = decoder
        .read_next_frame()
        .map_err(|_| PngDecodeError::InvalidData)?
        .ok_or(PngDecodeError::InvalidData)?;
    let mut surface = Surface::new(width, height, 0x0000_0000).map_err(surface_error)?;
    let canvas_w = width as usize;
    let canvas_h = height as usize;
    let frame_w = usize::from(frame.width);
    let frame_h = usize::from(frame.height);
    let left = usize::from(frame.left);
    let top = usize::from(frame.top);
    let expected = frame_w
        .checked_mul(frame_h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(PngDecodeError::InvalidData)?;
    if frame.buffer.len() < expected {
        return Err(PngDecodeError::InvalidData);
    }
    let dst = surface.pixels_mut();
    let mut has_zero = !(left == 0 && top == 0 && frame_w >= canvas_w && frame_h >= canvas_h);
    let mut has_partial = false;
    for fy in 0..frame_h {
        let dy = top + fy;
        if dy >= canvas_h {
            break;
        }
        let dst_row = &mut dst[dy * canvas_w..(dy + 1) * canvas_w];
        let src_row = &frame.buffer[fy * frame_w * 4..(fy + 1) * frame_w * 4];
        for (fx, rgba) in src_row.as_chunks::<4>().0.iter().enumerate() {
            let dx = left + fx;
            if dx >= canvas_w {
                break;
            }
            if rgba[3] == 0 {
                has_zero = true;
            } else if rgba[3] < 255 {
                has_partial = true;
            }
            dst_row[dx] = (u32::from(rgba[3]) << 24)
                | (u32::from(rgba[0]) << 16)
                | (u32::from(rgba[1]) << 8)
                | u32::from(rgba[2]);
        }
    }
    surface.set_alpha_class(if has_partial {
        SurfaceAlpha::Translucent
    } else if has_zero {
        SurfaceAlpha::BinaryAlpha
    } else {
        SurfaceAlpha::Opaque
    });
    Ok(RasterImage::from_surface(surface, false))
}

impl RasterImage {
    /// Read dimensions without allocating pixels. The caller bounds the encoded input.
    pub fn jpeg_dimensions_from_reader(reader: impl Read) -> Result<(u32, u32), PngDecodeError> {
        read_jpeg_dimensions(&mut jpeg_decoder::Decoder::new(reader))
    }

    /// Decode JPEG pixels from a reader bounded by the caller.
    pub fn from_jpeg_reader(reader: impl Read) -> Result<Self, PngDecodeError> {
        decode_jpeg(reader)
    }

    /// Checks dimensions and resource limits for PNG, JPEG, or GIF images.
    pub fn encoded_dimensions(data: &[u8]) -> Result<(u32, u32), PngDecodeError> {
        match detect_format(data) {
            Some(EncodedFormat::Png) => Self::png_dimensions(data),
            Some(EncodedFormat::Jpeg) => jpeg_dimensions(data),
            Some(EncodedFormat::Gif) => gif_dimensions(data),
            None => Err(PngDecodeError::InvalidData),
        }
    }

    /// Decodes a PNG, JPEG, or GIF image into a bounded immutable straight-ARGB image.
    pub fn from_encoded(data: &[u8]) -> Result<Self, PngDecodeError> {
        match detect_format(data) {
            Some(EncodedFormat::Png) => Self::from_png(data),
            Some(EncodedFormat::Jpeg) => {
                if data.len() > MAX_ENCODED_PNG_BYTES {
                    return Err(PngDecodeError::LimitsExceeded);
                }
                Self::from_jpeg_reader(Cursor::new(data))
            }
            Some(EncodedFormat::Gif) => from_gif(data),
            None => Err(PngDecodeError::InvalidData),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_gif89a_with_transparency_and_rejects_invalid_headers() {
        let mut gif_bytes = Vec::new();
        {
            let palette = [0xff, 0x00, 0x00, 0x00, 0xff, 0x00];
            let mut encoder = gif::Encoder::new(&mut gif_bytes, 2, 1, &palette).unwrap();
            let mut frame = gif::Frame::from_indexed_pixels(2, 1, vec![0, 1], Some(1));
            frame.dispose = gif::DisposalMethod::Keep;
            encoder.write_frame(&frame).unwrap();
        }
        assert_eq!(RasterImage::encoded_dimensions(&gif_bytes), Ok((2, 1)));
        let img = RasterImage::from_encoded(&gif_bytes).expect("decode GIF");
        assert!(!img.is_mutable());
        assert_eq!(img.surface().dimensions(), (2, 1));
        assert_eq!(img.surface().alpha_class(), SurfaceAlpha::BinaryAlpha);
        assert_eq!(img.surface().pixels(), &[0xffff_0000, 0x0000_ff00]);
        assert_eq!(
            RasterImage::encoded_dimensions(b"not an image"),
            Err(PngDecodeError::InvalidData)
        );
    }

    #[test]
    fn decodes_minimal_baseline_grayscale_jpeg() {
        // Minimal valid 1x1 baseline grayscale JPEG (JFIF, 1 component, DC=0 -> mid-gray 128).
        let jpeg_bytes: &[u8] = &[
            0xff, 0xd8, // SOI
            0xff, 0xdb, 0x00, 0x43, 0x00, // DQT table 0 (all 1s)
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
            1, 1, 1, 1, 1, 1, //
            0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11,
            0x00, // SOF0 1x1
            0xff, 0xc4, 0x00, 0x14, 0x00, // DHT DC table 0: code 0 -> symbol 0
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, //
            0xff, 0xc4, 0x00, 0x14, 0x10, // DHT AC table 0: code 0 -> EOB (0x00)
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, //
            0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00, // SOS
            0x00, // Entropy-coded data: DC=0 (bit 0), AC=EOB (bit 0), pad
            0xff, 0xd9, // EOI
        ];
        assert_eq!(RasterImage::encoded_dimensions(jpeg_bytes), Ok((1, 1)));
        let img = RasterImage::from_encoded(jpeg_bytes).expect("decode JPEG");
        assert!(!img.is_mutable());
        assert_eq!(img.surface().dimensions(), (1, 1));
        assert_eq!(img.surface().alpha_class(), SurfaceAlpha::Opaque);
        assert_eq!(img.surface().pixels(), &[0xff80_8080]);
    }
}
