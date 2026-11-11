// SPDX-License-Identifier: GPL-3.0-only
//! Owned image pixels with an enforced mutable/immutable drawing boundary.
//! Guest object identity and session checkpoint encoding remain separate.

use super::{read_rgb, Graphics, GraphicsError, GraphicsState, Region, RgbLayout};
use crate::surface::{pixel_count, Surface, SurfaceError};

#[derive(Debug, PartialEq, Eq)]
pub struct RasterImage {
    surface: Surface,
    mutable: bool,
}

impl RasterImage {
    /// MIDP mutable image initialization: white and fully opaque.
    pub fn new_mutable(width: u32, height: u32) -> Result<Self, SurfaceError> {
        Self::new_nokia_argb(width, height, 0xffff_ffff)
    }

    /// Nokia DirectUtils.createImage(width, height, ARGBcolor) initialization.
    pub fn new_nokia_argb(width: u32, height: u32, argb: u32) -> Result<Self, SurfaceError> {
        Ok(Self {
            surface: Surface::new(width, height, argb)?,
            mutable: true,
        })
    }

    /// Copies the required prefix of RGB/ARGB data into an immutable image.
    /// Source and destination lifetimes are independent; extra words are ignored.
    pub fn from_rgb(
        width: u32,
        height: u32,
        data: &[u32],
        process_alpha: bool,
    ) -> Result<Self, SurfaceError> {
        let count = pixel_count(width, height)?;
        if data.len() < count {
            return Err(SurfaceError::InvalidPixelCount);
        }
        let mut surface = Surface::new(width, height, 0)?;
        for (pixel, source) in surface.pixels_mut().iter_mut().zip(&data[..count]) {
            *pixel = if process_alpha {
                *source
            } else {
                *source | 0xff00_0000
            };
        }
        Ok(Self {
            surface,
            mutable: false,
        })
    }

    pub fn is_mutable(&self) -> bool {
        self.mutable
    }

    /// Immutable access permits drawing this image as a source without exposing
    /// a way to bypass its destination mutability rule.
    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// The caller retains each GraphicsState for later calls. A new call to the
    /// guest getGraphics factory must create fresh state for this same target.
    pub fn bind_graphics<'a>(
        &'a mut self,
        state: &'a mut GraphicsState,
    ) -> Result<Graphics<'a>, GraphicsError> {
        if !self.mutable {
            return Err(GraphicsError::ImmutableImage);
        }
        Graphics::bind_image(&mut self.surface, state)
    }

    /// An independent immutable pixel snapshot; subsequent source drawing cannot
    /// change it. This does not preserve or clone a guest object identity.
    pub fn immutable_copy(&self) -> Result<Self, SurfaceError> {
        let (width, height) = self.surface.dimensions();
        let mut surface = Surface::new(width, height, 0)?;
        surface.pixels_mut().copy_from_slice(self.surface.pixels());
        Ok(Self {
            surface,
            mutable: false,
        })
    }

    pub fn read_rgb(
        &self,
        data: &mut [u32],
        layout: RgbLayout,
        region: Region,
    ) -> Result<(), GraphicsError> {
        read_rgb(&self.surface, data, layout, region)
    }
}
