// SPDX-License-Identifier: GPL-3.0-only
//! Nokia UI drawing operations over the same logical Graphics context.
//! This is an unpublished Rust backend, with no guest DirectGraphics object.

use super::blit::{intersect_bounds, source_over, source_over_opaque_swar};
use super::{
    validate_layout, Graphics, GraphicsError, ImageAnchor, ImageTransform, Region, RgbLayout,
};
use crate::surface::{pixel_count, Point, Surface, SurfaceError};

pub use super::nokia_bytes::{ByteMaskDest, BytePixelFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NokiaError {
    Graphics(GraphicsError),
    Surface(SurfaceError),
    InvalidManipulation,
    UnsupportedFormat,
}

impl std::fmt::Display for NokiaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Graphics(error) => error.fmt(f),
            Self::Surface(error) => error.fmt(f),
            Self::InvalidManipulation => f.write_str("invalid Nokia flip/rotation flags"),
            Self::UnsupportedFormat => f.write_str("unsupported Nokia integer pixel format"),
        }
    }
}

impl std::error::Error for NokiaError {}

impl From<GraphicsError> for NokiaError {
    fn from(value: GraphicsError) -> Self {
        Self::Graphics(value)
    }
}

impl From<SurfaceError> for NokiaError {
    fn from(value: SurfaceError) -> Self {
        Self::Surface(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntPixelFormat {
    Rgb888,
    Argb8888,
}

impl TryFrom<i32> for IntPixelFormat {
    type Error = NokiaError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            888 => Ok(Self::Rgb888),
            8888 => Ok(Self::Argb8888),
            _ => Err(NokiaError::UnsupportedFormat),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortPixelFormat {
    Rgb444,
    Argb4444,
    Rgb555,
    Argb1555,
    Rgb565,
}

impl TryFrom<i32> for ShortPixelFormat {
    type Error = NokiaError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            444 => Ok(Self::Rgb444),
            4444 => Ok(Self::Argb4444),
            555 => Ok(Self::Rgb555),
            1555 => Ok(Self::Argb1555),
            565 => Ok(Self::Rgb565),
            _ => Err(NokiaError::UnsupportedFormat),
        }
    }
}

impl ShortPixelFormat {
    // ARGB order; an absent alpha field (mask zero) is implicitly opaque.
    fn channels(self) -> [(u32, u32); 4] {
        match self {
            Self::Rgb444 => [(0, 0), (8, 15), (4, 15), (0, 15)],
            Self::Argb4444 => [(12, 15), (8, 15), (4, 15), (0, 15)],
            Self::Rgb555 => [(0, 0), (10, 31), (5, 31), (0, 31)],
            Self::Argb1555 => [(15, 1), (10, 31), (5, 31), (0, 31)],
            Self::Rgb565 => [(0, 0), (11, 31), (5, 63), (0, 31)],
        }
    }

    // Endpoint-preserving nearest scaling is our precision-conversion policy;
    // the API describes channel widths but does not prescribe the rounding.
    fn decode(self, word: u16) -> u32 {
        self.channels().into_iter().fold(0, |argb, (shift, max)| {
            let channel = (((u32::from(word) >> shift) & max) * 255 + max / 2)
                .checked_div(max)
                .unwrap_or(255);
            (argb << 8) | channel
        })
    }

    fn encode(self, argb: u32) -> u16 {
        self.channels()
            .into_iter()
            .zip([24, 16, 8, 0])
            .fold(0, |word, ((shift, max), from)| {
                word | (((((argb >> from) & 255) * max + 127) / 255) << shift) as u16
            })
    }
}

/// Nokia rotates counter-clockwise, then flips vertically, then horizontally.
/// The validated operation is normalized to the existing MIDP image transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manipulation(ImageTransform);

impl Manipulation {
    pub fn image_transform(self) -> ImageTransform {
        self.0
    }
}

impl TryFrom<i32> for Manipulation {
    type Error = NokiaError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        const HORIZONTAL: i32 = 0x2000;
        const VERTICAL: i32 = 0x4000;
        let rotation = value & !(HORIZONTAL | VERTICAL);
        if !matches!(rotation, 0 | 90 | 180 | 270) {
            return Err(NokiaError::InvalidManipulation);
        }
        let quarter = rotation / 90;
        let horizontal = value & HORIZONTAL != 0;
        let vertical = value & VERTICAL != 0;
        let clockwise = match (horizontal, vertical) {
            (false, false) => (4 - quarter) % 4,
            (true, false) => quarter,
            (false, true) => (quarter + 2) % 4,
            (true, true) => (6 - quarter) % 4,
        };
        let transform = match (horizontal != vertical, clockwise) {
            (false, 0) => ImageTransform::None,
            (false, 1) => ImageTransform::Rot90,
            (false, 2) => ImageTransform::Rot180,
            (false, _) => ImageTransform::Rot270,
            (true, 0) => ImageTransform::Mirror,
            (true, 1) => ImageTransform::MirrorRot90,
            (true, 2) => ImageTransform::MirrorRot180,
            (true, _) => ImageTransform::MirrorRot270,
        };
        Ok(Self(transform))
    }
}

impl Graphics<'_> {
    /// Draws the union of three solid edges without changing the current color.
    pub fn draw_nokia_triangle(&mut self, a: Point, b: Point, c: Point, argb: u32) {
        self.raster_triangle([a, b, c], argb, false);
    }

    /// Fills with the explicit Nokia ARGB color, preserving drawing state.
    pub fn fill_nokia_triangle(&mut self, a: Point, b: Point, c: Point, argb: u32) {
        self.raster_triangle([a, b, c], argb, true);
    }

    pub fn draw_nokia_image(
        &mut self,
        image: &Surface,
        destination: Point,
        anchor: ImageAnchor,
        manipulation: Manipulation,
    ) -> Result<(), GraphicsError> {
        let (width, height) = image.dimensions();
        self.draw_region(
            image,
            Region {
                x: 0,
                y: 0,
                width: width as i32,
                height: height as i32,
            },
            manipulation.0,
            destination,
            anchor,
        )
    }

    /// Validates the whole source layout before writing any pixel.
    /// Failure never changes the destination or drawing state.
    pub fn draw_nokia_pixels(
        &mut self,
        data: &[u32],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: IntPixelFormat,
        transparency: bool,
    ) -> Result<(), NokiaError> {
        self.draw_nokia_pixels_with(data, layout, region, manipulation, |pixel| {
            decode_int_pixel(pixel, format, transparency)
        })
    }

    /// Zero-copy Java `int[]` overload of [`Self::draw_nokia_pixels`].
    pub fn draw_nokia_int_pixels(
        &mut self,
        data: &[i32],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: IntPixelFormat,
        transparency: bool,
    ) -> Result<(), NokiaError> {
        self.draw_nokia_pixels_with(data, layout, region, manipulation, |pixel| {
            decode_int_pixel(pixel as u32, format, transparency)
        })
    }

    /// Draws unsigned short bit patterns; Java short sign extension must not
    /// change these bits. RGB formats ignore their unused high bits.
    pub fn draw_nokia_short_pixels(
        &mut self,
        data: &[u16],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: ShortPixelFormat,
        transparency: bool,
    ) -> Result<(), NokiaError> {
        self.draw_nokia_pixels_with(data, layout, region, manipulation, |pixel| {
            decode_short_pixel(pixel, format, transparency)
        })
    }

    /// Zero-copy Java `short[]` overload of [`Self::draw_nokia_short_pixels`].
    pub fn draw_nokia_i16_pixels(
        &mut self,
        data: &[i16],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: ShortPixelFormat,
        transparency: bool,
    ) -> Result<(), NokiaError> {
        self.draw_nokia_pixels_with(data, layout, region, manipulation, |pixel| {
            decode_short_pixel(pixel as u16, format, transparency)
        })
    }

    fn draw_nokia_pixels_with<T: Copy>(
        &mut self,
        data: &[T],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        decode: impl Fn(T) -> u32,
    ) -> Result<(), NokiaError> {
        if region.width < 0 || region.height < 0 {
            return Err(GraphicsError::InvalidRegion.into());
        }
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        validate_layout(data.len(), layout, region.width, region.height)?;
        self.blit_nokia_decoded(region, manipulation, |sx, sy| {
            let from = (i64::from(layout.offset)
                + i64::from(sy) * i64::from(layout.scanlength)
                + i64::from(sx)) as usize;
            decode(data[from])
        })
    }

    pub(super) fn blit_nokia_decoded(
        &mut self,
        region: Region,
        manipulation: Manipulation,
        sample: impl Fn(u32, u32) -> u32,
    ) -> Result<(), NokiaError> {
        let src_w = region.width as u32;
        let src_h = region.height as u32;
        pixel_count(src_w, src_h)?;
        let transform = manipulation.0;
        let dst_size = transform.dimensions(src_w, src_h);
        let origin = (
            i64::from(region.x) + i64::from(self.state.translation.x),
            i64::from(region.y) + i64::from(self.state.translation.y),
        );
        let area = intersect_bounds(origin, dst_size, self.state.clip);
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }
        let tx0 = (i64::from(area.origin.x) - origin.0) as u32;
        let ty0 = (i64::from(area.origin.y) - origin.1) as u32;
        let target_opaque = self.target.is_known_opaque();
        let stride = self.target.dimensions().0 as usize;
        let dst = self.target.pixels_mut_preserving_opacity();
        for dy in 0..area.height {
            let row_start =
                (area.origin.y as usize + dy as usize) * stride + area.origin.x as usize;
            let dst_row = &mut dst[row_start..row_start + area.width as usize];
            let ty = ty0 + dy;
            for (dx, slot) in dst_row.iter_mut().enumerate() {
                let (sx, sy) = transform.source_pixel(tx0 + dx as u32, ty, src_w, src_h);
                let src = sample(sx, sy);
                let alpha = src >> 24;
                if alpha == 255 {
                    *slot = src;
                } else if alpha != 0 {
                    *slot = if target_opaque {
                        source_over_opaque_swar(src, *slot, alpha)
                    } else {
                        source_over(src, *slot)
                    };
                }
            }
        }
        Ok(())
    }

    /// Reads the translated target, ignoring the clip. Nokia's array layout
    /// permits overlapping rows; later rows overwrite earlier output elements.
    pub fn read_nokia_pixels(
        &self,
        data: &mut [u32],
        layout: RgbLayout,
        region: Region,
        format: IntPixelFormat,
    ) -> Result<(), NokiaError> {
        self.read_nokia_pixels_with(data, layout, region, |pixel| {
            encode_int_pixel(pixel, format)
        })
    }

    /// Zero-copy Java `int[]` overload of [`Self::read_nokia_pixels`].
    pub fn read_nokia_int_pixels(
        &self,
        data: &mut [i32],
        layout: RgbLayout,
        region: Region,
        format: IntPixelFormat,
    ) -> Result<(), NokiaError> {
        self.read_nokia_pixels_with(data, layout, region, |pixel| {
            encode_int_pixel(pixel, format) as i32
        })
    }

    /// Quantizes logical pixels to short bit patterns, preserving the output
    /// array on validation failure. Translation applies; clipping does not.
    pub fn read_nokia_short_pixels(
        &self,
        data: &mut [u16],
        layout: RgbLayout,
        region: Region,
        format: ShortPixelFormat,
    ) -> Result<(), NokiaError> {
        self.read_nokia_pixels_with(data, layout, region, |pixel| format.encode(pixel))
    }

    /// Zero-copy Java `short[]` overload of [`Self::read_nokia_short_pixels`].
    pub fn read_nokia_i16_pixels(
        &self,
        data: &mut [i16],
        layout: RgbLayout,
        region: Region,
        format: ShortPixelFormat,
    ) -> Result<(), NokiaError> {
        self.read_nokia_pixels_with(data, layout, region, |pixel| format.encode(pixel) as i16)
    }

    pub(super) fn validate_read_region(
        &self,
        region: Region,
    ) -> Result<(usize, usize), NokiaError> {
        let x = i64::from(region.x) + i64::from(self.state.translation.x);
        let y = i64::from(region.y) + i64::from(self.state.translation.y);
        let (width, height) = self.target.dimensions();
        if region.x < 0
            || region.y < 0
            || region.width < 0
            || region.height < 0
            || x < 0
            || y < 0
            || x + i64::from(region.width) > i64::from(width)
            || y + i64::from(region.height) > i64::from(height)
        {
            return Err(GraphicsError::InvalidRegion.into());
        }
        Ok((x as usize, y as usize))
    }

    fn read_nokia_pixels_with<T>(
        &self,
        data: &mut [T],
        layout: RgbLayout,
        region: Region,
        encode: impl Fn(u32) -> T,
    ) -> Result<(), NokiaError> {
        let (x, y) = self.validate_read_region(region)?;
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        validate_layout(data.len(), layout, region.width, region.height)?;
        let width = self.target.dimensions().0 as usize;
        for row in 0..region.height {
            let from = (y + row as usize) * width + x;
            let to =
                (i64::from(layout.offset) + i64::from(row) * i64::from(layout.scanlength)) as usize;
            for column in 0..region.width as usize {
                let pixel = self.target.pixels()[from + column];
                data[to + column] = encode(pixel);
            }
        }
        Ok(())
    }
}

fn decode_int_pixel(pixel: u32, format: IntPixelFormat, transparency: bool) -> u32 {
    if transparency && format == IntPixelFormat::Argb8888 {
        pixel
    } else {
        pixel | 0xff00_0000
    }
}

fn encode_int_pixel(pixel: u32, format: IntPixelFormat) -> u32 {
    match format {
        IntPixelFormat::Argb8888 => pixel,
        IntPixelFormat::Rgb888 => pixel & 0x00ff_ffff,
    }
}

fn decode_short_pixel(pixel: u16, format: ShortPixelFormat, transparency: bool) -> u32 {
    let argb = format.decode(pixel);
    if transparency {
        argb
    } else {
        argb | 0xff00_0000
    }
}
