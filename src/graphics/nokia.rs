// SPDX-License-Identifier: GPL-3.0-only
//! Nokia UI 1.1 drawing operations over the same logical Graphics context.
//! This is an unpublished Rust backend, with no guest DirectGraphics object.

use super::{
    validate_layout, Graphics, GraphicsError, ImageAnchor, ImageTransform, Region, RgbLayout,
};
use crate::surface::{Point, Surface, SurfaceError};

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

/// Nokia rotates counter-clockwise, then flips vertically, then horizontally.
/// The validated operation is normalized to the existing MIDP image transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manipulation(ImageTransform);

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

    /// Validates the whole source layout before allocating a bounded temporary
    /// image. Failure never changes the destination or drawing state.
    pub fn draw_nokia_pixels(
        &mut self,
        data: &[u32],
        layout: RgbLayout,
        region: Region,
        manipulation: Manipulation,
        format: IntPixelFormat,
        transparency: bool,
    ) -> Result<(), NokiaError> {
        if region.width < 0 || region.height < 0 {
            return Err(GraphicsError::InvalidRegion.into());
        }
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        validate_layout(data.len(), layout, region.width, region.height)?;
        let mut source = Surface::new(region.width as u32, region.height as u32, 0)?;
        for y in 0..region.height {
            let from =
                (i64::from(layout.offset) + i64::from(y) * i64::from(layout.scanlength)) as usize;
            let to = y as usize * region.width as usize;
            for x in 0..region.width as usize {
                let pixel = data[from + x];
                source.pixels_mut()[to + x] = if transparency && format == IntPixelFormat::Argb8888
                {
                    pixel
                } else {
                    pixel | 0xff00_0000
                };
            }
        }
        self.draw_nokia_image(
            &source,
            Point {
                x: region.x,
                y: region.y,
            },
            ImageAnchor::TOP_LEFT,
            manipulation,
        )?;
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
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        validate_layout(data.len(), layout, region.width, region.height)?;
        for row in 0..region.height {
            let from = (y as usize + row as usize) * width as usize + x as usize;
            let to =
                (i64::from(layout.offset) + i64::from(row) * i64::from(layout.scanlength)) as usize;
            for column in 0..region.width as usize {
                let pixel = self.target.pixels()[from + column];
                data[to + column] = match format {
                    IntPixelFormat::Argb8888 => pixel,
                    IntPixelFormat::Rgb888 => pixel & 0x00ff_ffff,
                };
            }
        }
        Ok(())
    }
}
