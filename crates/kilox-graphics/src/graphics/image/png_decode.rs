// SPDX-License-Identifier: MPL-2.0
use super::RasterImage;
use crate::surface::{Surface, SurfaceAlpha, SurfaceError, MAX_PIXELS};
use png::{BitDepth, ColorType, DecodeOptions, Decoder, DecodingError, Limits, Transformations};
use std::io::{Cursor, ErrorKind};

pub const MAX_ENCODED_PNG_BYTES: usize = 4 * 1024 * 1024;
const MAX_RAW_BYTES: usize = MAX_PIXELS * 8;
const DECODER_WORKSPACE_BYTES: usize = 32 * 1024 * 1024;
const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngDecodeError {
    InvalidData,
    LimitsExceeded,
    AllocationFailed,
    DecoderInvariant,
}

impl std::fmt::Display for PngDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidData => "invalid or unsupported PNG data",
            Self::LimitsExceeded => "PNG input, image or decoder resource limit exceeded",
            Self::AllocationFailed => "could not allocate bounded PNG output",
            Self::DecoderInvariant => "PNG decoder output or API invariant failed",
        })
    }
}
impl std::error::Error for PngDecodeError {}

impl RasterImage {
    /// Checks the PNG signature and IHDR, including its CRC and resource bounds.
    /// This does not establish that the complete encoded image is valid.
    pub fn png_dimensions(data: &[u8]) -> Result<(u32, u32), PngDecodeError> {
        if data.len() > MAX_ENCODED_PNG_BYTES {
            return Err(PngDecodeError::LimitsExceeded);
        }
        let header = data.get(..33).ok_or(PngDecodeError::InvalidData)?;
        if &header[..8] != SIGNATURE
            || word(&header[8..12]) != 13
            || &header[12..16] != b"IHDR"
            || ieee_crc32(&header[12..29]) != word(&header[29..33])
        {
            return Err(PngDecodeError::InvalidData);
        }
        let width = word(&header[16..20]);
        let height = word(&header[20..24]);
        let legal_samples = matches!(
            (header[25], header[24]),
            (0, 1 | 2 | 4 | 8 | 16) | (2 | 4 | 6, 8 | 16) | (3, 1 | 2 | 4 | 8)
        );
        if width == 0
            || height == 0
            || width > i32::MAX as u32
            || height > i32::MAX as u32
            || !legal_samples
            || header[26] != 0
            || header[27] != 0
            || header[28] > 1
        {
            return Err(PngDecodeError::InvalidData);
        }
        if u64::from(width) * u64::from(height) > MAX_PIXELS as u64 {
            return Err(PngDecodeError::LimitsExceeded);
        }
        Ok((width, height))
    }

    /// Decodes a PNG datastream through IEND into a bounded immutable image with straight ARGB.
    /// Unsupported ancillary contents and their CRCs are ignored; retained
    /// critical/tRNS chunks and the zlib checksum are validated. Codec workspace
    /// limits are best effort, not a process-RSS or universal OOM guarantee.
    pub fn from_png(data: &[u8]) -> Result<Self, PngDecodeError> {
        let dimensions = Self::png_dimensions(data)?;
        let encoded = png_image_chunks(data)?;
        let mut options = DecodeOptions::default();
        options.set_ignore_checksums(false);
        options.set_skip_ancillary_crc_failures(false);
        options.set_ignore_text_chunk(true);
        options.set_ignore_iccp_chunk(true);
        let mut decoder = Decoder::new_with_options(Cursor::new(encoded.as_slice()), options);
        decoder.set_limits(Limits {
            bytes: DECODER_WORKSPACE_BYTES,
        });
        // Keep 16-bit samples until tRNS matching and alpha category conversion.
        decoder.set_transformations(Transformations::EXPAND);
        let mut reader = decoder.read_info().map_err(decoder_error)?;
        let size = reader
            .output_buffer_size()
            .ok_or(PngDecodeError::LimitsExceeded)?;
        if size > MAX_RAW_BYTES {
            return Err(PngDecodeError::LimitsExceeded);
        }
        let mut raw = Vec::new();
        raw.try_reserve_exact(size)
            .map_err(|_| PngDecodeError::AllocationFailed)?;
        raw.resize(size, 0);
        let frame = reader.next_frame(&mut raw).map_err(decoder_error)?;
        reader.finish().map_err(decoder_error)?;
        drop(reader);
        drop(encoded);
        let sample_bytes = match frame.bit_depth {
            BitDepth::Eight => 1,
            BitDepth::Sixteen => 2,
            _ => return Err(PngDecodeError::DecoderInvariant),
        };
        let channels = frame.color_type.samples();
        let count = dimensions.0 as usize * dimensions.1 as usize;
        let stride = channels * sample_bytes;
        if (frame.width, frame.height) != dimensions
            || size != count * stride
            || frame.buffer_size() != size
            || frame.color_type == ColorType::Indexed
        {
            return Err(PngDecodeError::DecoderInvariant);
        }
        let mut surface = Surface::new(dimensions.0, dimensions.1, 0).map_err(surface_error)?;
        let mut has_zero = false;
        let mut has_partial = false;
        for (source, pixel) in raw.chunks_exact(stride).zip(surface.pixels_mut()) {
            let sample = |index| {
                if sample_bytes == 1 {
                    u16::from(source[index])
                } else {
                    u16::from_be_bytes([source[index * 2], source[index * 2 + 1]])
                }
            };
            let channel = |value: u16| {
                if sample_bytes == 1 {
                    u32::from(value)
                } else {
                    (u32::from(value) * 255 + 32767) / 65535
                }
            };
            let alpha = |value| {
                if sample_bytes == 2 && value != 0 && value != 65535 {
                    channel(value).clamp(1, 254)
                } else {
                    channel(value)
                }
            };
            let (red, green, blue, opacity) = match frame.color_type {
                ColorType::Grayscale => (
                    channel(sample(0)),
                    channel(sample(0)),
                    channel(sample(0)),
                    255,
                ),
                ColorType::Rgb => (
                    channel(sample(0)),
                    channel(sample(1)),
                    channel(sample(2)),
                    255,
                ),
                ColorType::GrayscaleAlpha => (
                    channel(sample(0)),
                    channel(sample(0)),
                    channel(sample(0)),
                    alpha(sample(1)),
                ),
                ColorType::Rgba => (
                    channel(sample(0)),
                    channel(sample(1)),
                    channel(sample(2)),
                    alpha(sample(3)),
                ),
                ColorType::Indexed => return Err(PngDecodeError::DecoderInvariant),
            };
            if opacity == 0 {
                has_zero = true;
            } else if opacity < 255 {
                has_partial = true;
            }
            *pixel = opacity << 24 | red << 16 | green << 8 | blue;
        }
        surface.set_alpha_class(if has_partial {
            SurfaceAlpha::Translucent
        } else if has_zero {
            SurfaceAlpha::BinaryAlpha
        } else {
            SurfaceAlpha::Opaque
        });
        Ok(Self::from_surface(surface, false))
    }
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn decoder_error(error: DecodingError) -> PngDecodeError {
    match error {
        DecodingError::Format(_) => PngDecodeError::InvalidData,
        DecodingError::IoError(error) if error.kind() == ErrorKind::UnexpectedEof => {
            PngDecodeError::InvalidData
        }
        DecodingError::LimitsExceeded => PngDecodeError::LimitsExceeded,
        DecodingError::IoError(_) | DecodingError::Parameter(_) => PngDecodeError::DecoderInvariant,
    }
}

fn surface_error(error: SurfaceError) -> PngDecodeError {
    match error {
        SurfaceError::AllocationFailed => PngDecodeError::AllocationFailed,
        SurfaceError::InvalidDimensions | SurfaceError::InvalidPixelCount | _ => {
            PngDecodeError::DecoderInvariant
        }
    }
}

fn png_image_chunks(data: &[u8]) -> Result<Vec<u8>, PngDecodeError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(SIGNATURE.len())
        .map_err(|_| PngDecodeError::AllocationFailed)?;
    output.extend_from_slice(SIGNATURE);
    let mut offset = 8usize;
    let mut seen_plte = false;
    let mut seen_trns = false;
    let mut seen_idat = false;
    let mut ended_idat = false;
    while offset < data.len() {
        let header = data
            .get(offset..offset + 8)
            .ok_or(PngDecodeError::InvalidData)?;
        let length = word(&header[..4]) as usize;
        let end = offset
            .checked_add(12)
            .and_then(|n| n.checked_add(length))
            .filter(|end| *end <= data.len())
            .ok_or(PngDecodeError::InvalidData)?;
        let kind = &header[4..8];
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Err(PngDecodeError::InvalidData);
        }
        let keep = match kind {
            b"IHDR" if offset == 8 => true,
            b"PLTE" if !seen_plte && !seen_idat => {
                seen_plte = true;
                true
            }
            b"tRNS" if !seen_trns && !seen_idat => {
                seen_trns = true;
                true
            }
            b"IDAT" if !ended_idat => {
                seen_idat = true;
                true
            }
            b"IEND" if seen_idat && length == 0 => true,
            b"IHDR" | b"PLTE" | b"tRNS" | b"IDAT" | b"IEND" => {
                return Err(PngDecodeError::InvalidData)
            }
            _ if kind[0].is_ascii_lowercase() => false,
            _ => return Err(PngDecodeError::InvalidData),
        };
        if seen_idat && kind != b"IDAT" {
            ended_idat = true;
        }
        if keep {
            output
                .try_reserve(end - offset)
                .map_err(|_| PngDecodeError::AllocationFailed)?;
            output.extend_from_slice(&data[offset..end]);
        }
        if kind == b"IEND" {
            return Ok(output);
        }
        offset = end;
    }
    Err(PngDecodeError::InvalidData)
}

/// Standard IEEE 802.3 CRC-32 (PNG chunk checksum) without pulling archive crates.
fn ieee_crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}
